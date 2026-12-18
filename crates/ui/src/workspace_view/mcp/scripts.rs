use super::*;
use insomnia_mcp::Connection;
use runner::javascript::events::Context as ScriptContext;
use serde_json::{Value, json};
use std::time::Instant;
#[cfg(test)]
mod tests;

const NAMES: [&str; 4] = [
    "Before connect",
    "After connect",
    "After response",
    "After disconnect",
];

pub(super) struct Editors {
    pub active: Option<usize>,
    pub enabled: bool,
    fields: [Code; 4],
}

impl Editors {
    pub fn new(old: Option<&Self>, w: &mut Window, cx: &mut Cx) -> Self {
        Self {
            active: None,
            enabled: false,
            fields: std::array::from_fn(|i| {
                old.map(|s| s.fields[i].clone())
                    .unwrap_or_else(|| code(String::new(), false, w, cx))
            }),
        }
    }

    pub fn sources(&self, cx: &App) -> [String; 4] {
        self.fields
            .each_ref()
            .map(|f| f.read(cx).value().to_string())
    }

    pub fn view(
        &self,
        index: usize,
        linked: bool,
        busy: bool,
        status: String,
        cx: &Cx,
    ) -> gpui::Div {
        let tabs = row()
            .flex_shrink_0()
            .gap_1()
            .children(NAMES.iter().enumerate().map(|(i, name)| {
                btn(("mcp-hook", i), tr(name), name)
                    .selected(index == i)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(m) = &mut v.mcp {
                            m.scripts.active = Some(i);
                            cx.notify()
                        }
                    }))
            }));
        let warning = tr(
            "Use trusted scripts only. Scripts can read session data and send HTTP requests to this server. Closing this dialog clears the scripts.",
        );
        let enable = btn("mcp-enable-js", tr("Enable scripts"), "Enable scripts")
            .selected(self.enabled)
            .disabled(linked || busy)
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(m) = &mut v.mcp {
                    m.scripts.enabled = !m.scripts.enabled;
                    cx.notify()
                }
            }));
        let editor = Editor::new(&self.fields[index])
            .readonly(busy || linked && (index < 2 || !self.enabled))
            .aria_label(tr(NAMES[index]))
            .h(relative(1.));
        column()
            .flex_1()
            .h_full()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .flex_shrink_0()
                    .child(enable)
                    .child(div().text_xs().truncate().child(status)),
            )
            .child(div().text_xs().child(warning))
            .child(tabs)
            .child(column().flex_1().overflow_hidden().child(editor))
    }
}

pub(super) enum Phase {
    Connect,
    Refresh,
    Call(String, String),
    Disconnect,
}

#[derive(Clone)]
pub(super) struct Hooks {
    context: ScriptContext,
    pub sources: [String; 4],
    request: Value,
}

impl Tools {
    pub(super) fn capture_hooks(
        &self,
        phase: &Phase,
        services: SharedServices,
        limit: Duration,
        cx: &App,
    ) -> Option<Hooks> {
        if !matches!(phase, Phase::Connect) {
            let mut hooks = self.hooks.clone()?;
            hooks.sources = self.scripts.sources(cx);
            return Some(hooks);
        }
        if !self.scripts.enabled {
            return None;
        }
        let mut request = if self.local {
            json!({"transport":"stdio","command":read(&self.executable,cx),
                "args":serde_json::from_str::<Value>(&read(&self.parameters,cx)).ok()?,"env":{}})
        } else {
            json!({"transport":"sse","url":read(&self.address,cx),"headers":[]})
        };
        request["settings"] = json!({"version":insomnia_mcp::VERSION,"strictSSL":true,"requestTimeout":limit.as_millis(),"sessionTimeout":0});
        Some(Hooks {
            context: ScriptContext::new(Some(services), request["url"].as_str(), limit),
            sources: self.scripts.sources(cx),
            request,
        })
    }
}

const INVALID: &str = "Invalid MCP script connection";
impl Hooks {
    async fn before(&mut self) -> Result<Option<Connection>, &'static str> {
        let target = self.request["url"]
            .as_str()
            .map(Connection::new)
            .transpose()?;
        ScriptContext::validate(&self.sources).await?;
        let next = self
            .context
            .run(
                "beforeConnect",
                &self.sources[0],
                &self.request,
                Value::Null,
            )
            .await?;
        // Never reinterpret a launch after the user approved its exact argument list.
        let Some(target) = target else {
            if next != self.request {
                return Err(INVALID);
            }
            return Ok(None);
        };
        let url = next["url"].as_str().ok_or(INVALID)?;
        let headers = next["headers"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .map(|entry| {
                Ok((
                    entry["key"].as_str().ok_or(INVALID)?.to_string(),
                    entry["value"].as_str().ok_or(INVALID)?.to_string(),
                ))
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        let connection = target.configure(url, &headers)?;
        self.request["url"] = next["url"].clone();
        self.request["headers"] = next["headers"].clone();
        if self.request != next {
            return Err(INVALID);
        }
        Ok(Some(connection))
    }

    async fn after(
        &mut self,
        phase: Phase,
        answer: &Result<Data, &'static str>,
        started: Instant,
        limit: Duration,
    ) -> Result<(), &'static str> {
        let (index, event, request) = match phase {
            Phase::Connect => (1, "afterConnect", self.request.clone()),
            Phase::Call(name, args) => (2, "afterResponse", call_request(&name, &args)?),
            Phase::Disconnect => return self.disconnect().await,
            Phase::Refresh => return Ok(()),
        };
        if self.sources[index].trim().is_empty() {
            return Ok(());
        }
        let mut response = match answer {
            Ok(Data::Connected(session)) => tokio::time::timeout(limit, session.script_catalog())
                .await
                .map_err(|_| "MCP timeout")??,
            Ok(Data::Reply(text)) => {
                json!({"result":serde_json::from_str::<Value>(text).map_err(|_|"Invalid MCP response")?})
            }
            Err(message) => {
                let kind = match *message {
                    "MCP timeout" => "timeout",
                    "MCP server returned a JSON-RPC error" | "Invalid MCP response" => "protocol",
                    "Invalid OAuth credential"
                    | "Sign in again"
                    | "OAuth login belongs to another origin" => "auth",
                    _ => "transport",
                };
                json!({"error":{"kind":kind,"message":message,"code":null}})
            }
            _ => return Ok(()),
        };
        response["responseTime"] = json!(started.elapsed().as_millis());
        self.context
            .run(event, &self.sources[index], &request, response)
            .await?;
        Ok(())
    }

    pub async fn disconnect(&mut self) -> Result<(), &'static str> {
        self.context
            .run(
                "afterDisconnect",
                &self.sources[3],
                &self.request,
                Value::Null,
            )
            .await?;
        Ok(())
    }
}

fn call_request(name: &str, args: &str) -> Result<Value, &'static str> {
    if let Some(uri) = name.strip_prefix("Resource ") {
        return Ok(json!({"method":"resources/read","params":{"uri":uri}}));
    }
    let (method, name) = name
        .strip_prefix("Prompt ")
        .map_or(("tools/call", name), |n| ("prompts/get", n));
    if args.len() > 256 * 1024 {
        return Err("Input exceeds 256 KiB");
    }
    let arguments: Value = serde_json::from_str(args).map_err(|_| "Invalid MCP arguments")?;
    Ok(json!({"method":method,"params":{"name":name,"arguments":arguments}}))
}

pub(super) async fn execute<F: Future<Output = Result<Data, &'static str>>>(
    mut hooks: Option<Hooks>,
    phase: Phase,
    limit: Duration,
    task: impl FnOnce(Option<Connection>) -> F,
) -> (
    Result<Data, &'static str>,
    Option<Hooks>,
    Option<&'static str>,
) {
    let target = if let Some(h) = &mut hooks
        && matches!(phase, Phase::Connect)
    {
        match h.before().await {
            Err(e) => return (Err(e), None, None),
            Ok(target) => target,
        }
    } else {
        None
    };
    let started = Instant::now();
    let answer = tokio::time::timeout(limit, task(target))
        .await
        .unwrap_or(Err("MCP timeout"));
    let mut error = None;
    let release =
        matches!(phase, Phase::Disconnect) || (matches!(phase, Phase::Connect) && answer.is_err());
    if let Some(h) = &mut hooks {
        error = h.after(phase, &answer, started, limit).await.err();
        if let Some(e) = error
            && let Ok(Data::Connected(session)) = &answer
        {
            session.close().await;
            let _ = h.disconnect().await;
            return (Err(e), None, None);
        }
    }
    if release {
        hooks = None
    }
    (answer, hooks, error)
}
