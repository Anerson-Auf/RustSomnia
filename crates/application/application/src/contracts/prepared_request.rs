use insomnia_domain::{Auth, Body, SomniaMethod};

#[derive(Debug, Clone)]
pub struct PreparedRequest {
    pub method: SomniaMethod,
    pub url: String,
    pub headers: Vec<PreparedHeader>,
    pub query: Vec<PreparedQueryParam>,
    pub body: Option<Body>,
    pub auth: Option<Auth>,
}

#[derive(Debug, Clone)]
pub struct PreparedHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct PreparedQueryParam {
    pub name: String,
    pub value: String,
}
