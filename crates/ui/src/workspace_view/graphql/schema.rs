use graphql_parser::query as ast;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default)]
pub(super) struct Schema {
    roots: [String; 3],
    types: HashMap<String, BTreeMap<String, Info>>,
}
#[derive(Default)]
struct Info {
    label: String,
    output: String,
    args: BTreeMap<String, (String, bool)>,
}
fn ident(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && !s.as_bytes()[0].is_ascii_digit()
            && s.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
    })
}
fn ty(v: &Value) -> String {
    match v["kind"].as_str() {
        Some("NON_NULL") => format!("{}!", ty(&v["ofType"])),
        Some("LIST") => format!("[{}]", ty(&v["ofType"])),
        _ => ident(&v["name"]).unwrap_or("?").to_owned(),
    }
}
fn bare(t: &str) -> &str {
    t.trim_matches(['[', ']', '!'])
}
impl Schema {
    pub(super) fn load(value: &Value) -> Self {
        let schema = &value["data"]["__schema"];
        let keys = ["queryType", "mutationType", "subscriptionType"];
        let roots = keys.map(|k| ident(&schema[k]["name"]).unwrap_or(k).to_owned());
        let mut types = HashMap::new();
        for (name, t) in schema["types"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| Some((ident(&t["name"])?, t)))
            .chain(
                keys.iter()
                    .enumerate()
                    .map(|(i, k)| (roots[i].as_str(), &schema[*k])),
            )
        {
            let Some(fields) = t["fields"].as_array() else {
                continue;
            };
            let mut list = BTreeMap::new();
            for f in fields {
                let Some(key) = ident(&f["name"]) else {
                    continue;
                };
                let output = ty(&f["type"]);
                let mut args = BTreeMap::new();
                for a in f["args"].as_array().into_iter().flatten() {
                    if let Some(arg) = ident(&a["name"]) {
                        let input = ty(&a["type"]);
                        let required = input.ends_with('!') && a["defaultValue"].is_null();
                        args.insert(arg.to_owned(), (input, required));
                    }
                }
                let params = args
                    .iter()
                    .map(|(k, (t, _))| format!("{k}: {t}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let desc = f["description"]
                    .as_str()
                    .unwrap_or("")
                    .split_whitespace()
                    .take(50)
                    .collect::<Vec<_>>()
                    .join(" ");
                let label = format!(
                    "{key}({params}) → {output}\n{}",
                    desc.chars().take(320).collect::<String>()
                );
                list.insert(
                    key.to_owned(),
                    Info {
                        label,
                        output,
                        args,
                    },
                );
            }
            types.insert(name.to_owned(), list);
        }
        Self { roots, types }
    }

    pub(super) fn hints(&self, term: &str, limit: usize) -> BTreeMap<&str, &str> {
        let mut result = BTreeMap::new();
        let (prefix, partial) = term.rsplit_once('.').unwrap_or(("", term));
        for root in &self.roots {
            let mut fields = self.types.get(root);
            for name in prefix.split('.').filter(|s| !s.is_empty()) {
                fields = fields
                    .and_then(|m| m.get(name))
                    .and_then(|f| self.types.get(bare(&f.output)));
            }
            if let Some(fields) = fields {
                for (name, f) in fields
                    .range(partial.to_owned()..)
                    .take_while(|(k, _)| k.starts_with(partial))
                    .take(limit)
                {
                    result.entry(name.as_str()).or_insert(f.label.as_str());
                }
            }
        }
        while result.len() > limit {
            result.pop_last();
        }
        result
    }
}

fn fits(v: &Value, t: &ast::Type<String>) -> bool {
    use ast::Type::*;
    match t {
        NonNullType(inner) => !v.is_null() && fits(v, inner),
        _ if v.is_null() => true,
        ListType(inner) => v
            .as_array()
            .map_or_else(|| fits(v, inner), |a| a.iter().all(|v| fits(v, inner))),
        NamedType(n) => match n.as_str() {
            "Int" => v.as_i64().is_some_and(|n| i32::try_from(n).is_ok()),
            "Float" => v.is_number(),
            "Boolean" => v.is_boolean(),
            "String" => v.is_string(),
            "ID" => v.is_string() || v.is_i64() || v.is_u64(),
            _ => true,
        },
    }
}
fn compatible(var: &str, expected: &str, default: bool) -> bool {
    if expected.contains('?') {
        return true;
    }
    let actual = var.strip_suffix('!').unwrap_or(var);
    let required = expected.strip_suffix('!').unwrap_or(expected);
    if expected.ends_with('!') && !var.ends_with('!') && !default {
        return false;
    }
    match (
        actual.strip_prefix('[').and_then(|s| s.strip_suffix(']')),
        required.strip_prefix('[').and_then(|s| s.strip_suffix(']')),
    ) {
        (Some(a), Some(b)) => compatible(a, b, false),
        _ => actual == required,
    }
}
fn condition(c: &ast::TypeCondition<String>) -> String {
    let ast::TypeCondition::On(name) = c;
    name.clone()
}
fn selections(
    schema: &Schema,
    parent: &str,
    set: &ast::SelectionSet<String>,
    defs: &[ast::VariableDefinition<String>],
) -> Result<(), String> {
    let Some(fields) = schema.types.get(parent) else {
        return Ok(());
    };
    for item in &set.items {
        match item {
            ast::Selection::Field(f) => {
                if f.name.starts_with("__") {
                    continue;
                }
                let name = &f.name;
                let info = fields
                    .get(name)
                    .ok_or_else(|| format!("Unknown field {parent}.{name}"))?;
                for (arg, (expected, required)) in &info.args {
                    let value = f.arguments.iter().find(|(k, _)| k == arg).map(|(_, v)| v);
                    if *required && matches!(value, None | Some(ast::Value::Null)) {
                        return Err(format!("{parent}.{name} requires {arg}: {expected}"));
                    }
                    if let Some(ast::Value::Variable(key)) = value {
                        let var = defs
                            .iter()
                            .find(|v| v.name == *key)
                            .ok_or_else(|| format!("Undefined variable ${key}"))?;
                        let default = !*required
                            || var
                                .default_value
                                .as_ref()
                                .is_some_and(|v| !matches!(v, ast::Value::Null));
                        if !compatible(&var.var_type.to_string(), expected, default) {
                            return Err(format!("${key} must match {expected}"));
                        }
                    }
                }
                let output = bare(&info.output);
                if schema.types.contains_key(output) && f.selection_set.items.is_empty() {
                    return Err(format!("Select fields of {output}"));
                }
                if !f.selection_set.items.is_empty()
                    && matches!(output, "String" | "Int" | "ID" | "Float" | "Boolean")
                {
                    return Err(format!("{name} has no child fields"));
                }
                selections(schema, output, &f.selection_set, defs)?;
            }
            ast::Selection::InlineFragment(f) => {
                let ty = f.type_condition.as_ref().map(condition);
                selections(
                    schema,
                    ty.as_deref().unwrap_or(parent),
                    &f.selection_set,
                    defs,
                )?
            }
            ast::Selection::FragmentSpread(_) => {}
        }
    }
    Ok(())
}

pub(super) fn validate(
    text: &str,
    vars: &Value,
    selected: Option<&str>,
    schema: Option<&Schema>,
) -> Result<(), String> {
    use ast::{Definition, OperationDefinition::*};
    if text.trim().is_empty() {
        return Err("Enter a GraphQL query".into());
    }
    if text.contains("{{") {
        return Ok(());
    }
    if text.len() > 512 * 1024 {
        return Err("GraphQL query exceeds 512 KiB".into());
    }
    let parsed = ast::parse_query::<String>(text).map_err(|_| "Invalid GraphQL syntax")?;
    let mut count = 0;
    for def in &parsed.definitions {
        let Definition::Operation(op) = def else {
            continue;
        };
        let (kind, name, defs, set) = match op {
            SelectionSet(set) => (0, None, &[][..], set),
            Query(q) => (
                0,
                q.name.as_deref(),
                q.variable_definitions.as_slice(),
                &q.selection_set,
            ),
            Mutation(q) => (
                1,
                q.name.as_deref(),
                q.variable_definitions.as_slice(),
                &q.selection_set,
            ),
            Subscription(q) => (
                2,
                q.name.as_deref(),
                q.variable_definitions.as_slice(),
                &q.selection_set,
            ),
        };
        if selected.is_some() && selected != name {
            continue;
        }
        count += 1;
        let mut seen = HashSet::new();
        for v in defs {
            if !seen.insert(&v.name) {
                return Err("Duplicate variable".into());
            }
            if vars.get(&v.name).is_none() && v.default_value.is_some() {
                continue;
            }
            if !fits(&vars[&v.name], &v.var_type) {
                return Err(format!("Expected ${} of type {}", v.name, v.var_type));
            }
        }
        if let Some(schema) = schema {
            selections(schema, &schema.roots[kind], set, defs)?;
            if parsed
                .definitions
                .iter()
                .filter(|v| matches!(v, Definition::Operation(_)))
                .count()
                == 1
            {
                for def in &parsed.definitions {
                    if let Definition::Fragment(f) = def {
                        selections(
                            schema,
                            &condition(&f.type_condition),
                            &f.selection_set,
                            defs,
                        )?;
                    }
                }
            }
        }
    }
    if count != 1 {
        return Err("Choose a single GraphQL operation".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn schema() -> Schema {
        Schema::load(
            &json!({"data":{"__schema":{"queryType":{"name":"Root"},"types":[
                {"name":"Root","fields":[{"name":"user","args":[{"name":"id","type":{"kind":"NON_NULL","ofType":{"name":"ID"}}}],"type":{"name":"User"}}]},
                {"name":"User","fields":[{"name":"name","description":"Display name","type":{"name":"String"}}]}
            ]}}}),
        )
    }
    #[test]
    fn nested_results_include_descriptions_and_types() {
        let s = schema();
        assert!(s.hints("us", 4)["user"].contains("id: ID!"));
        assert!(s.hints("user.na", 4)["name"].contains("Display name"));
        assert!(s.hints("bogus.na", 4).is_empty());
    }
    #[test]
    fn missing_arguments_and_invalid_variables_fail_locally() {
        let s = schema();
        let run = |q: &str, v: Value| validate(q, &v, None, Some(&s));
        assert!(run("{user{name}}", json!({})).unwrap_err().contains("id"));
        let q = "query Test($id: ID!) { user(id: $id) { name } }";
        assert!(run(q, json!({"id":true})).is_err());
        assert!(run(q, json!({"id":5})).is_ok());
        assert!(run(&q.replace("ID!", "Int!"), json!({"id":5})).is_err());
        assert!(run(&q.replace("name", "price"), json!({"id":5})).is_err());
        assert!(run("query {", json!({})).is_err());
        assert!(run("query($x:[Int!]!){__typename}", json!({"x":[1,null]})).is_err());
    }
}
