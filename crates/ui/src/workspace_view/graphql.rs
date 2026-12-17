use super::*;
use layout::{btn, column, row};
use serde_json::{Map, Value};

const INTROSPECTION: &str = "query RustSomniaSchema { __schema { queryType { fields { name } } mutationType { fields { name } } } }";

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

fn suggestions(data: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for kind in ["queryType", "mutationType"] {
        if let Some(fields) = data["data"]["__schema"][kind]["fields"].as_array() {
            for field in fields {
                let Some(name) = field["name"].as_str() else {
                    continue;
                };
                if !name.is_empty()
                    && name.len() <= 128
                    && !name.as_bytes()[0].is_ascii_digit()
                    && name.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
                {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.sort_unstable();
    names.dedup();
    names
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
    names: Vec<String>,
    show_vars: bool,
    loaded: Option<(String, Option<Uuid>)>,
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
        let filter = field("", tr("Find a root field"), false, w, cx);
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
            names: Vec::new(),
            show_vars: false,
            loaded: None,
        }
    }

    pub(super) fn validate(&self, cx: &App) -> Result<(), &'static str> {
        let vars = self.vars.read(cx).value().to_string();
        if self.query.read(cx).value().to_string().trim().is_empty() {
            return Err("Enter a GraphQL query");
        }
        if !vars.trim().is_empty()
            && !serde_json::from_str::<Value>(&vars).is_ok_and(|v| v.is_object())
        {
            return Err("Variables must be a JSON object");
        }
        Ok(())
    }
    pub(super) fn body(&self, cx: &App) -> String {
        encode(
            &self.query.read(cx).value().to_string(),
            &self.vars.read(cx).value().to_string(),
            &self.extra,
        )
    }
    pub(super) fn load(&mut self, context: (String, Option<Uuid>), data: Option<&Value>) {
        self.names = data.map(suggestions).unwrap_or_default();
        self.loaded = Some(context);
    }
    pub(super) fn view(&self, t: &Tab, env: Option<Uuid>, cx: &Cx) -> gpui::Div {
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
        if !self.show_vars
            && self
                .loaded
                .as_ref()
                .is_some_and(|(address, scope)| *scope == env && *address == read(&t.url, cx))
        {
            let term = read(&self.filter, cx);
            let start = self.names.partition_point(|s| s.as_str() < term.as_str());
            let mut found = row().gap_1().flex_shrink_0().overflow_hidden().child(
                div().w(px(150.)).child(
                    Input::new(&self.filter)
                        .small()
                        .aria_label(tr("Find a root field")),
                ),
            );
            if self.names.is_empty() {
                found = found.child(tr("No schema fields found"));
            }
            for (i, name) in self.names[start..]
                .iter()
                .take_while(|n| n.starts_with(&term))
                .take(4)
                .enumerate()
            {
                let field = name.clone();
                found = found.child(
                    btn(("gql-field", i), field.clone(), "Insert field").on_click(cx.listener(
                        move |v, _, w, cx| {
                            if let Some(g) = v.tab(id).and_then(|t| t.graphql.as_ref()) {
                                g.query.update(cx, |editor, cx| {
                                    editor.focus(w, cx);
                                    editor.replace(field.clone(), w, cx)
                                });
                            }
                        },
                    )),
                );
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
        if let Err(e) = graph.validate(cx) {
            return self.note(tr(e), true, cx);
        }
        let body = graph.body(cx);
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
        let response = serde_json::json!({"data":{"__schema":{"queryType":{"fields":[{"name":"user"},{"name":"1bad"},{"name":"orders"},{"name":"} mutation {"}]},"mutationType":{"fields":[{"name":"user"},{"name":"create"}]}}}});
        assert_eq!(suggestions(&response), ["create", "orders", "user"]);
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
