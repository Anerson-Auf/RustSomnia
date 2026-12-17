use uuid::Uuid;
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SomniaMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
    WebSocket,
    Sse,
}

impl SomniaMethod {
    pub fn is_stream(&self) -> bool {
        matches!(self, Self::WebSocket | Self::Sse)
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct Request {
    pub id: Uuid,
    pub name: String,
    pub method: SomniaMethod,
    pub url: String,
    pub headers: Headers,
    pub query: Vec<QueryParam>,
    pub body: Option<Body>,
    pub auth: Option<Auth>,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: "Untitled".into(),
            url: String::new(),
            method: SomniaMethod::Get,
            headers: Headers { entries: vec![] },
            query: vec![],
            auth: None,
            body: None,
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct Headers {
    pub entries: Vec<Header>,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct Header {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct QueryParam {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub enum Body {
    Raw(String),
    Json(String),
    Form(Vec<FormField>),
    Multipart(Vec<MultipartField>),
    Binary(std::path::PathBuf),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct FormField {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub struct MultipartField {
    pub name: String,
    pub value: MultipartValue,
    pub enabled: bool,
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub enum MultipartValue {
    Text(String),
    File(std::path::PathBuf),
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone)]
pub enum Auth {
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    ApiKey {
        key: String,
        value: String,
        location: ApiKeyLocation,
    },
}

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeyLocation {
    Header,
    Query,
}
