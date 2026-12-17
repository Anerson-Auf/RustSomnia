use super::*;
use insomnia_application::{
    request_preparation::RequestPreparation, request_validation::RequestValidator,
};
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub(super) struct Host<'a> {
    pub services: &'a SharedServices,
    pub plan: &'a Plan,
    pub index: usize,
    pub env: &'a Option<Environment>,
    pub fixed: &'a str,
    pub nested: bool,
    pub calls: Arc<AtomicUsize>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Call {
    Cookies {
        method: String,
        args: Value,
    },
    Send {
        request: Value,
    },
    Run {
        id: String,
        variables: HashMap<String, Value>,
        state: Value,
    },
}

const BLOCKED: &str = "Script request is outside the approved run";
const FAILED: &str = "Script request failed";

impl Host<'_> {
    pub(super) fn call<'a>(
        &'a self,
        line: &'a [u8],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, &'static str>> + Send + 'a>>
    {
        Box::pin(async move {
            let op: Call = serde_json::from_slice(line).map_err(|_| BLOCKED)?;
            if !matches!(op, Call::Cookies { .. })
                && self.calls.fetch_add(1, Ordering::Relaxed) >= 10
            {
                return Err(BLOCKED);
            }
            let mut env = self.env.clone();
            let mut child = Run {
                services: Some(self.services.clone()),
                nested: true,
                calls: self.calls.clone(),
                ..Default::default()
            };
            let (mut req, position) = match op {
                Call::Cookies { method, args } => {
                    let value = self.services.script_cookies(self.fixed, &method, &args)?;
                    return Ok(json!({"value":value}));
                }
                Call::Send { request } => {
                    let req =
                        migration::postman::request(&json!({"request":request}), &Value::Null)
                            .ok_or(BLOCKED)?;
                    (req, None)
                }
                Call::Run {
                    id,
                    variables,
                    state,
                } => {
                    if self.nested {
                        return Err(BLOCKED);
                    }
                    let index = Next::Request(id).resolve(self.plan, self.index)?;
                    let item = &self.plan.targets[self.plan.order[index]];
                    if item.rpc.is_some() {
                        return Err(BLOCKED);
                    }
                    let e = env.get_or_insert_with(|| Environment::new("Runner"));
                    for (name, value) in variables {
                        if name == "base_url"
                            || name.starts_with("row.")
                            || name.starts_with('$')
                            || name.starts_with("hook_")
                        {
                            continue;
                        }
                        let value = match value {
                            Value::String(s) => s,
                            _ => value.to_string(),
                        };
                        if value.len() > 16 * 1024 || value.contains("{{") || value.contains('\0') {
                            return Err(BLOCKED);
                        }
                        e.variables.insert(
                            name,
                            EnvironmentValue {
                                value,
                                enabled: true,
                                secret: true,
                            },
                        );
                    }
                    child.state = Some(state);
                    (item.request.clone(), Some(index))
                }
            };
            let item = position.map(|i| (i, &self.plan.targets[self.plan.order[i]]));
            if let Some((index, t)) = item {
                child
                    .phase(
                        &t.step.javascript.before,
                        index,
                        self.plan,
                        &mut req,
                        &mut env,
                        None,
                    )
                    .await?;
                if child.skip {
                    return Ok(json!({"response":null,"mutations":child.mutations}));
                }
            }
            if origin(&req, env.as_ref())? != self.fixed
                || !self.plan.profile.writes
                    && !matches!(
                        req.method,
                        SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
                    )
            {
                return Err(BLOCKED);
            }
            // Validate the final URI and header names after variable binding.
            let prepared = RequestPreparation::prepare(&req, env.as_ref()).map_err(|_| BLOCKED)?;
            RequestValidator::validate(&prepared).map_err(|_| BLOCKED)?;
            let url = Url::parse(&prepared.url).map_err(|_| BLOCKED)?;
            if url.origin().ascii_serialization() != self.fixed
                || !url.username().is_empty()
                || url.password().is_some()
                || prepared.headers.iter().any(|h| forbidden(&h.name))
            {
                return Err(BLOCKED);
            }
            let started = Instant::now();
            let response = tokio::time::timeout(
                self.plan.timeout,
                self.services.execute_request(
                    self.plan.workspace,
                    req.clone(),
                    env.clone(),
                    item.and_then(|(_, t)| t.options.clone()),
                    crate::bridge::ResponseCapture::Preview(512 * 1024),
                ),
            )
            .await
            .map_err(|_| FAILED)?
            .map_err(|_| FAILED)?;
            let elapsed = started.elapsed().as_millis() as u64;
            if response.full_body.is_some() || response.body_size != response.body.len() as u64 {
                return Err(FAILED);
            }
            if let Some((index, t)) = item {
                child
                    .phase(
                        &t.step.javascript.after,
                        index,
                        self.plan,
                        &mut req,
                        &mut env,
                        Some((&response, elapsed)),
                    )
                    .await?;
            }
            let headers = response
                .headers
                .iter()
                .map(|h| json!({"key":h.name,"value":h.value}))
                .collect::<Vec<_>>();
            let mut data = json!({"code":response.status,"responseTime":elapsed,"responseSize":response.body_size,
                "header":headers});
            attach_body(&mut data, &response.body)?;
            Ok(json!({"response":data,"mutations":child.mutations,"state":child.state}))
        })
    }
}
