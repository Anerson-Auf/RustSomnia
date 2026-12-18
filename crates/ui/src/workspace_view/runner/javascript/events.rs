use super::*;
use serde_json::Value;

#[derive(Clone, Default)]
pub(in crate::workspace_view) struct Context {
    id: Uuid,
    variables: HashMap<String, String>,
    state: Option<Value>,
    services: Option<SharedServices>,
    url: Option<Url>,
    limit: Duration,
}

pub struct KafkaScripts(Context);

impl Default for KafkaScripts {
    fn default() -> Self {
        Self(Context::new(None, None, Duration::ZERO))
    }
}

impl KafkaScripts {
    pub async fn validate(sources: &[String]) -> Result<(), &'static str> {
        if sandbox::installed()?.is_none() {
            return Err("Install the Postman sandbox to run Kafka scripts");
        }
        Context::validate(sources).await
    }

    pub async fn invoke(
        &mut self,
        event: &str,
        source: &str,
        request: &Value,
        response: Value,
        message: Value,
    ) -> Result<Option<Value>, &'static str> {
        self.0
            .dispatch("Kafka", event, source, request, response, message)
            .await
    }
}

#[derive(Deserialize)]
struct Output {
    changes: HashMap<String, Option<String>>,
    state: Value,
    skip: bool,
    connection: Value,
}

impl Context {
    pub(in crate::workspace_view) fn new(
        services: Option<SharedServices>,
        url: Option<&str>,
        limit: Duration,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            services: services.map(|s| s.temporary_http()),
            url: url.and_then(|s| Url::parse(s.trim()).ok()),
            limit,
            ..Default::default()
        }
    }

    pub(in crate::workspace_view) async fn validate(
        sources: &[String],
    ) -> Result<(), &'static str> {
        if sources.iter().map(String::len).sum::<usize>() > 128 * 1024 {
            return Err("JavaScript exceeds 128 KiB per step");
        }
        if sandbox::installed()?.is_none() {
            return Err("Install the Postman sandbox to run MCP scripts");
        }
        worker::invoke::<Value>(&json!({"validate":sources}), None)
            .await
            .map_err(|_| "Invalid JavaScript or unavailable worker")?;
        Ok(())
    }

    pub(in crate::workspace_view) async fn run(
        &mut self,
        event: &str,
        source: &str,
        request: &Value,
        response: Value,
    ) -> Result<Value, &'static str> {
        self.dispatch("MCP", event, source, request, response, Value::Null)
            .await?
            .ok_or("MCP connection skipped")
    }

    async fn dispatch(
        &mut self,
        protocol: &str,
        event: &str,
        source: &str,
        request: &Value,
        response: Value,
        message: Value,
    ) -> Result<Option<Value>, &'static str> {
        if source.trim().is_empty() {
            return Ok(Some(request.clone()));
        }
        if source.len() > 128 * 1024 {
            return Err("JavaScript exceeds 128 KiB per step");
        }
        let plan = Plan {
            workspace: self.id,
            timeout: self.limit,
            ..Default::default()
        };
        let origin = self.url.as_ref().map(|u| u.origin().ascii_serialization());
        let host = origin
            .as_deref()
            .zip(self.services.as_ref())
            .map(|(fixed, services)| requests::Host {
                services,
                plan: &plan,
                index: 0,
                env: &plan.env,
                fixed,
                nested: true,
                calls: Default::default(),
            });
        let cookies = self
            .services
            .as_ref()
            .zip(self.url.as_ref())
            .and_then(|(services, url)| {
                services
                    .script_cookies(
                        &url.origin().ascii_serialization(),
                        "snapshot",
                        &json!([url.as_str()]),
                    )
                    .ok()
            });
        let input = json!({
            "source":source,
            "request":{"url":self.url.as_ref().map(Url::as_str).unwrap_or("https://stdio.invalid/"),"method":"GET","headers":[]},
            "info":{"eventName":event,"requestId":self.id,"requestName":protocol,"path":[protocol],"iteration":0,"iterationCount":1},
            "variables":self.variables,"state":self.state,"managed":cookies.is_some(),"cookies":cookies.unwrap_or_else(||json!([])),"collection":{},"overrides":[],"packages":{},
            "host":self.url.as_ref().and_then(Url::host_str),
            (protocol.to_ascii_lowercase()):{"request":request,"response":response,"message":message}
        });
        let output: Output = worker::invoke(&input, host).await.map_err(|_| {
            if protocol == "MCP" {
                "MCP script failed"
            } else {
                "Kafka script failed"
            }
        })?;
        if output.skip {
            return Ok(None);
        }
        let mut variables = self.variables.clone();
        for (k, v) in output.changes {
            if let Some(v) = v {
                variables.insert(k, v);
            } else {
                variables.remove(&k);
            }
        }
        if variables.len() > 1024
            || variables
                .iter()
                .map(|(k, v)| k.len() + v.len())
                .sum::<usize>()
                > 256 * 1024
        {
            return Err(if protocol == "MCP" {
                "MCP script state exceeds its limit"
            } else {
                "Kafka script state exceeds its limit"
            });
        }
        self.variables = variables;
        self.state = Some(output.state);
        Ok(Some(output.connection))
    }
}
