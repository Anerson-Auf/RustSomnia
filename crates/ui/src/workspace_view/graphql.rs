use super::*;
use layout::{btn, column, row};
use serde_json::{Map, Value};

mod schema;
use schema::Schema;
const INTROSPECTION: &str = "query RustSomniaSchema { __schema { queryType { name } mutationType { name } subscriptionType { name } types { name fields(includeDeprecated: true) { name description args { name defaultValue type { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } } } } type { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } } } } } } }";

pub(super) fn schema_body() -> Body {
    Body::Json(serde_json::json!({"query":INTROSPECTION}).to_string())
}

#[derive(Default)]
struct Document {
    query: String,
    variables: String,
    extra: Map<String, Value>,
}
impl Document {
    fn parse(text: &str) -> Result<Self, &'static str> {
        if text.trim().is_empty() {
            return Ok(Self {
                query: "query {\n  __typename\n}".into(),
                variables: "{}".into(),
                ..Default::default()
            });
        }
        let error = "Use an empty body or a GraphQL JSON object";
        let mut extra = serde_json::from_str::<Map<String, Value>>(text).map_err(|_| error)?;
        let Some(Value::String(query)) = extra.remove("query") else {
            return Err(error);
        };
        let variables = match extra.remove("variables") {
            None | Some(Value::Null) => "{}".into(),
            Some(v @ Value::Object(_)) => serde_json::to_string_pretty(&v).unwrap(),
            _ => return Err("Variables must be a JSON object"),
        };
        Ok(Self {
            query,
            variables,
            extra,
        })
    }
}
fn encode(query: &str, variables: &str, extra: &Map<String, Value>) -> String {
    let mut fields = extra.clone();
    fields.insert("query".into(), Value::String(query.into()));
    let mut text = serde_json::to_string(&fields).unwrap();
    text.pop();
    text.push_str(",\"variables\":");
    text.push_str(if variables.trim().is_empty() {
        "{}"
    } else {
        variables
    });
    text.push('}');
    text
}

impl InsomniaAppView {
    pub(super) fn graph_scope(&self, t: &Tab, cx: &App) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher, RandomState};
        static KEYS: std::sync::LazyLock<RandomState> = std::sync::LazyLock::new(RandomState::new);
        let mut h = KEYS.build_hasher();
        self.profile_key(t.id).hash(&mut h);
        (self.auth_policy(t.id) as u8).hash(&mut h);
        t.folder.hash(&mut h);
        (t.auth as u8).hash(&mut h);
        for f in [
            &t.url,
            &t.token,
            &t.user,
            &t.password,
            &t.api_key,
            &t.api_value,
        ] {
            read(f, cx).hash(&mut h);
        }
        for pairs in [&t.params, &t.headers] {
            pairs.len().hash(&mut h);
            for p in pairs.iter().filter(|p| p.enabled) {
                read(&p.key, cx).hash(&mut h);
                read(&p.value, cx).hash(&mut h);
            }
        }
        let mut ids = Vec::new();
        if let Some(id) = t.folder {
            automation::chain(&self.ws().collections, id, &mut ids);
        }
        for id in ids.into_iter().chain([t.id]) {
            let key = self.profile_key(id);
            let options = self.desktop.profiles.get(&key);
            let source = self.desktop.shared_logins.get(&key);
            let shared = source.and_then(|id| self.desktop.profiles.get(&self.profile_key(*id)));
            if let Ok(bytes) =
                serde_json::to_vec(&(self.desktop.defaults.get(&id), options, source, shared))
            {
                h.write(&bytes)
            }
        }
        if let Some(env) = self.environment() {
            for (k, v) in &env.variables {
                (k, v.enabled, &v.value).hash(&mut h);
            }
        }
        h.finish()
    }
}

pub(super) fn errors(data: &Value) -> Option<String> {
    let errors = data.get("errors")?.as_array()?;
    let first = errors.first()?;
    let message = first["message"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(180)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    Some(format!("GraphQL ({})  {message}", errors.len()))
}

pub(super) struct Graph {
    query: Code,
    vars: Code,
    extra: Map<String, Value>,
    filter: Field,
    schema: Schema,
    show_vars: bool,
    loaded: Option<u64>,
}

impl Graph {
    fn new(id: Uuid, doc: Document, w: &mut Window, cx: &mut Cx) -> Self {
        let query = code(doc.query, false, w, cx);
        let vars = code(doc.variables, true, w, cx);
        for f in [&query, &vars] {
            cx.subscribe(f, move |v, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    v.changed(id, cx)
                }
            })
            .detach();
        }
        let filter = field("", tr("Field or path, e.g. user.na"), false, w, cx);
        cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        Self {
            query,
            vars,
            extra: doc.extra,
            filter,
            schema: Schema::default(),
            show_vars: false,
            loaded: None,
        }
    }

    pub(super) fn validate(&self, scope: u64, cx: &App) -> Result<(), String> {
        let vars = self.vars.read(cx).value().to_string();
        let data = if vars.trim().is_empty() {
            serde_json::json!({})
        } else {
            serde_json::from_str::<Value>(&vars)
                .ok()
                .filter(Value::is_object)
                .ok_or("Variables must be a JSON object")?
        };
        schema::validate(
            &self.query.read(cx).value().to_string(),
            &data,
            self.extra.get("operationName").and_then(Value::as_str),
            (self.loaded == Some(scope)).then_some(&self.schema),
        )
    }
    pub(super) fn body(&self, cx: &App) -> String {
        encode(
            &self.query.read(cx).value().to_string(),
            &self.vars.read(cx).value().to_string(),
            &self.extra,
        )
    }
    pub(super) fn load(&mut self, context: u64, data: Option<&Value>) {
        self.schema = data
            .filter(|d| errors(d).is_none())
            .map(Schema::load)
            .unwrap_or_default();
        self.loaded = Some(context);
    }
    pub(super) fn view(&self, t: &Tab, scope: u64, cx: &Cx) -> gpui::Div {
        let id = t.id;
        let mut top = row().flex_shrink_0().flex_wrap().gap_1();
        for (key, label, vars) in [
            ("gql-query", "Operation", false),
            ("gql-vars", "Variables", true),
        ] {
            top = top.child(
                btn(key, tr(label), label)
                    .selected(vars == self.show_vars)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(g) = v.tab(id).and_then(|t| t.graphql.as_mut()) {
                            g.show_vars = vars;
                            cx.notify();
                        }
                    })),
            );
        }
        top = top
            .child(div().flex_1())
            .child(
                btn("gql-schema", tr("Load schema"), "Load schema").on_click(cx.listener(
                    move |v, _, w, cx| {
                        if v.active == Some(id) {
                            v.send_kind(true, w, cx)
                        }
                    },
                )),
            )
            .child(
                btn("gql-json", "JSON", "Show JSON body")
                    .on_click(cx.listener(move |v, _, w, cx| v.leave_graph(id, w, cx))),
            );
        let mut view = column().gap_2().flex_1().child(top);
        if !self.show_vars && self.loaded == Some(scope) {
            let term = read(&self.filter, cx);
            let matches = self.schema.hints(&term, 4);
            let mut found = row().gap_1().flex_shrink_0().overflow_hidden().child(
                div().w(px(150.)).child(
                    Input::new(&self.filter)
                        .small()
                        .aria_label(tr("Field or path, e.g. user.na")),
                ),
            );
            if matches.is_empty() {
                found = found.child(tr("No schema fields found"));
            }
            for (i, (name, tip)) in matches.into_iter().enumerate() {
                let field = name.to_owned();
                found = found.child(btn(("gql-field", i), field.clone(), tip).on_click(
                    cx.listener(move |v, _, w, cx| {
                        if let Some(g) = v.tab(id).and_then(|t| t.graphql.as_ref()) {
                            g.query.update(cx, |editor, cx| {
                                editor.focus(w, cx);
                                editor.replace(field.clone(), w, cx)
                            });
                        }
                    }),
                ));
            }
            view = view.child(found);
        }
        view.child(
            column().flex_1().child(
                Editor::new(if self.show_vars {
                    &self.vars
                } else {
                    &self.query
                })
                .aria_label(if self.show_vars {
                    "GraphQL variables"
                } else {
                    "GraphQL query"
                })
                .h(relative(1.)),
            ),
        )
    }
}

impl InsomniaAppView {
    pub(super) fn edit_graph(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.tab(id) else { return };
        if t.method.is_stream() || t.running.is_some() {
            return;
        }
        let text = t.body.read(cx).value().to_string();
        let doc = match Document::parse(&text) {
            Ok(v) => v,
            Err(e) => return self.note(tr(e), true, cx),
        };
        t.method = SomniaMethod::Post;
        t.format = Format::Json;
        t.graphql = Some(Graph::new(id, doc, w, cx));
        self.changed(id, cx);
    }
    fn leave_graph(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.tab(id) else { return };
        let Some(graph) = t.graphql.as_ref() else {
            return;
        };
        let body = graph.body(cx);
        if !serde_json::from_str::<Value>(&body).is_ok_and(|v| v["variables"].is_object()) {
            return self.note(tr("Variables must be a JSON object"), true, cx);
        }
        t.graphql = None;
        t.body.update(cx, |editor, cx| {
            editor.set_highlighter("json", cx);
            editor.select_all(w, cx);
            editor.replace(body, w, cx)
        });
        self.changed(id, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graphql_round_trip_keeps_variables_and_operation_metadata() {
        let src = r#"{"query":"query Order($id: ID!) { order(id: $id) { name } }","variables":{"id":"a\"b"},"operationName":"Order","extensions":{"client":1}}"#;
        let doc = Document::parse(src).unwrap();
        let body = encode(&doc.query, &doc.variables, &doc.extra);
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            serde_json::from_str::<Value>(src).unwrap()
        );
        assert!(Document::parse(r#"{"order":"private"}"#).is_err());
        assert!(Document::parse(r#"{"query":"{}","variables":[]}"#).is_err());
    }
    #[test]
    fn schema_fields_are_deduplicated_and_never_insert_arbitrary_syntax() {
        graphql_parser::parse_query::<String>(INTROSPECTION).unwrap();
        let response = serde_json::json!({"data":{"__schema":{"queryType":{"fields":[{"name":"user"},{"name":"1bad"},{"name":"orders"},{"name":"} mutation {"}]},"mutationType":{"fields":[{"name":"user"},{"name":"create"}]}}}});
        assert_eq!(
            Schema::load(&response)
                .hints("", 4)
                .into_keys()
                .collect::<Vec<_>>(),
            ["create", "orders", "user"]
        );
        assert!(errors(&response).is_none());
    }
    #[test]
    fn partial_data_does_not_hide_graphql_errors() {
        let response = serde_json::json!({"data":{"order":null},"errors":[{"message":"Missing\norder"},{"message":"denied"}]});
        assert_eq!(
            errors(&response).as_deref(),
            Some("GraphQL (2)  Missing order")
        );
        assert!(errors(&serde_json::json!({"errors":[]})).is_none());
    }
}
