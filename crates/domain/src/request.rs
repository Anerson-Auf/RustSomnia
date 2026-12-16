use uuid::Uuid;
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

#[derive(Debug, Clone)]
pub struct Headers {
    pub entries: Vec<Header>,
}

#[derive(Debug, Clone)]
pub struct Header {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct QueryParam {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub enum Body {
    Raw(String),
    Json(String),
    Form(Vec<FormField>),
    Multipart(Vec<MultipartField>),
    Binary(std::path::PathBuf),
}

#[derive(Debug, Clone)]
pub struct FormField {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct MultipartField {
    pub name: String,
    pub value: MultipartValue,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub enum MultipartValue {
    Text(String),
    File(std::path::PathBuf),
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKeyLocation {
    Header,
    Query,
}
