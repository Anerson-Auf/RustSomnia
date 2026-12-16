use insomnia_domain::{Auth, Body, Environment, Request};

use crate::contracts::{PreparedHeader, PreparedQueryParam, PreparedRequest};

#[derive(Debug, thiserror::Error)]
pub enum PreparationError {
    #[error("Environment variable not found: {0}")]
    MissingVariable(String),

    #[error("Environment variable is disabled: {0}")]
    DisabledVariable(String),

    #[error("Malformed environment expression")]
    MalformedExpression,
}

pub struct RequestPreparation;

impl RequestPreparation {
    pub fn prepare(
        request: &Request,
        environment: Option<&Environment>,
    ) -> Result<PreparedRequest, PreparationError> {
        let generated = std::cell::OnceCell::new();
        let resolve = |value: &str| {
            if !value.contains("{{$") && !value.contains("{{ $") {
                return resolve_variables(value, environment);
            }
            let env = generated.get_or_init(|| {
                let mut env = environment
                    .cloned()
                    .unwrap_or_else(|| Environment::new("Generated"));
                for (key, value) in [
                    ("$uuid", uuid::Uuid::new_v4().to_string()),
                    (
                        "$timestamp",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs()
                            .to_string(),
                    ),
                    ("$random", uuid::Uuid::new_v4().simple().to_string()),
                ] {
                    env.variables.insert(
                        key.into(),
                        insomnia_domain::EnvironmentValue {
                            value,
                            enabled: true,
                            secret: false,
                        },
                    );
                }
                env
            });
            resolve_variables(value, Some(env))
        };

        let url = resolve(&request.url)?;

        let headers = request
            .headers
            .entries
            .iter()
            .filter(|header| header.enabled)
            .map(|header| {
                Ok(PreparedHeader {
                    name: resolve(&header.name)?,
                    value: resolve(&header.value)?,
                })
            })
            .collect::<Result<Vec<_>, PreparationError>>()?;

        let query = request
            .query
            .iter()
            .filter(|param| param.enabled)
            .map(|param| {
                Ok(PreparedQueryParam {
                    name: resolve(&param.name)?,
                    value: resolve(&param.value)?,
                })
            })
            .collect::<Result<Vec<_>, PreparationError>>()?;

        let body = request
            .body
            .as_ref()
            .map(|body| prepare_body(body, &resolve))
            .transpose()?;

        let auth = request
            .auth
            .as_ref()
            .map(|auth| prepare_auth(auth, &resolve))
            .transpose()?;

        Ok(PreparedRequest {
            method: request.method.clone(),
            url,
            headers,
            query,
            body,
            auth,
        })
    }
}

fn resolve_variables(
    input: &str,
    environment: Option<&Environment>,
) -> Result<String, PreparationError> {
    let mut result = String::new();
    let mut remaining = input;

    while let Some(start) = remaining.find("{{") {
        result.push_str(&remaining[..start]);

        let expression = &remaining[start + 2..];

        let Some(end) = expression.find("}}") else {
            return Err(PreparationError::MalformedExpression);
        };

        let variable_name = expression[..end].trim();

        let environment = environment
            .ok_or_else(|| PreparationError::MissingVariable(variable_name.to_string()))?;

        let variable = environment
            .variables
            .get(variable_name)
            .ok_or_else(|| PreparationError::MissingVariable(variable_name.to_string()))?;

        if !variable.enabled {
            return Err(PreparationError::DisabledVariable(
                variable_name.to_string(),
            ));
        }

        result.push_str(&variable.value);

        remaining = &expression[end + 2..];
    }

    result.push_str(remaining);

    Ok(result)
}

fn prepare_body(
    body: &Body,
    resolve: &impl Fn(&str) -> Result<String, PreparationError>,
) -> Result<Body, PreparationError> {
    Ok(match body {
        Body::Raw(value) => Body::Raw(resolve(value)?),

        Body::Json(value) => Body::Json(resolve(value)?),

        Body::Form(fields) => Body::Form(
            fields
                .iter()
                .filter(|field| field.enabled)
                .map(|field| {
                    Ok(insomnia_domain::FormField {
                        name: resolve(&field.name)?,
                        value: resolve(&field.value)?,
                        enabled: true,
                    })
                })
                .collect::<Result<Vec<_>, PreparationError>>()?,
        ),

        Body::Multipart(fields) => Body::Multipart(
            fields
                .iter()
                .filter(|field| field.enabled)
                .map(|field| {
                    let value = match &field.value {
                        insomnia_domain::MultipartValue::Text(value) => {
                            insomnia_domain::MultipartValue::Text(resolve(value)?)
                        }

                        insomnia_domain::MultipartValue::File(path) => {
                            insomnia_domain::MultipartValue::File(path.clone())
                        }
                    };

                    Ok(insomnia_domain::MultipartField {
                        name: resolve(&field.name)?,
                        value,
                        enabled: true,
                    })
                })
                .collect::<Result<Vec<_>, PreparationError>>()?,
        ),

        Body::Binary(path) => Body::Binary(path.clone()),
    })
}

fn prepare_auth(
    auth: &Auth,
    resolve: &impl Fn(&str) -> Result<String, PreparationError>,
) -> Result<Auth, PreparationError> {
    Ok(match auth {
        Auth::Basic { username, password } => Auth::Basic {
            username: resolve(username)?,
            password: resolve(password)?,
        },

        Auth::Bearer { token } => Auth::Bearer {
            token: resolve(token)?,
        },

        Auth::ApiKey {
            key,
            value,
            location,
        } => Auth::ApiKey {
            key: resolve(key)?,
            value: resolve(value)?,
            location: *location,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use insomnia_domain::{EnvironmentValue, SomniaMethod};

    #[test]
    fn resolves_environment_variables() {
        let mut environment = Environment::new("Development");

        environment.variables.insert(
            "base_url".into(),
            EnvironmentValue {
                value: "https://api.example.com".into(),
                enabled: true,
                secret: false,
            },
        );

        let result = resolve_variables("{{base_url}}/users", Some(&environment));

        assert_eq!(result.unwrap(), "https://api.example.com/users");
    }

    #[test]
    fn returns_error_for_missing_variable() {
        let environment = Environment::new("Development");

        let result = resolve_variables("{{unknown}}", Some(&environment));

        assert!(matches!(result, Err(PreparationError::MissingVariable(_))));
    }

    #[test]
    fn returns_error_for_disabled_variable() {
        let mut environment = Environment::new("Development");

        environment.variables.insert(
            "token".into(),
            EnvironmentValue {
                value: "secret-token".into(),
                enabled: false,
                secret: true,
            },
        );

        let result = resolve_variables("{{token}}", Some(&environment));

        assert!(matches!(result, Err(PreparationError::DisabledVariable(_))));
    }

    #[test]
    fn returns_error_for_malformed_expression() {
        let result = resolve_variables("{{base_url", None);

        assert!(matches!(result, Err(PreparationError::MalformedExpression)));
    }

    #[test]
    fn filters_disabled_headers_and_query() {
        use insomnia_domain::{Header, Headers, QueryParam};

        let request = Request {
            id: uuid::Uuid::new_v4(),
            name: "Test".into(),
            method: SomniaMethod::Get,
            url: "https://example.com".into(),
            headers: Headers {
                entries: vec![
                    Header {
                        name: "Authorization".into(),
                        value: "Bearer token".into(),
                        enabled: false,
                    },
                    Header {
                        name: "Accept".into(),
                        value: "application/json".into(),
                        enabled: true,
                    },
                ],
            },
            query: vec![
                QueryParam {
                    name: "hidden".into(),
                    value: "1".into(),
                    enabled: false,
                },
                QueryParam {
                    name: "page".into(),
                    value: "2".into(),
                    enabled: true,
                },
            ],
            body: None,
            auth: None,
        };

        let prepared = RequestPreparation::prepare(&request, None).unwrap();

        assert_eq!(prepared.headers.len(), 1);
        assert_eq!(prepared.headers[0].name, "Accept");

        assert_eq!(prepared.query.len(), 1);
        assert_eq!(prepared.query[0].name, "page");
    }

    #[test]
    fn resolves_multiple_variables_in_one_string() {
        let mut environment = Environment::new("Development");

        environment.variables.insert(
            "host".into(),
            EnvironmentValue {
                value: "api.example.com".into(),
                enabled: true,
                secret: false,
            },
        );

        environment.variables.insert(
            "version".into(),
            EnvironmentValue {
                value: "v1".into(),
                enabled: true,
                secret: false,
            },
        );

        let result = resolve_variables("https://{{host}}/{{version}}/users", Some(&environment));

        assert_eq!(result.unwrap(), "https://api.example.com/v1/users");
    }
}
