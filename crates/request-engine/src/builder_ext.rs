use reqwest::{RequestBuilder, header::HeaderMap};

use crate::{Body, MultipartValue};

pub trait RequestBuilderExt: Sized {
    fn apply_query(self, query: Option<&[(String, String)]>) -> Self;
    fn apply_headers(self, headers: Option<HeaderMap>) -> Self;
    async fn apply_body(self, body: Option<Body>) -> eyre::Result<Self>;
    fn apply_timeout(self, timeout: Option<std::time::Duration>) -> Self;
}

impl RequestBuilderExt for RequestBuilder {
    fn apply_headers(self, headers: Option<HeaderMap>) -> Self {
        match headers {
            Some(headers) => self.headers(headers),
            None => self,
        }
    }
    async fn apply_body(self, body: Option<Body>) -> eyre::Result<Self> {
        let Some(body) = body else {
            return Ok(self);
        };

        let req = match body {
            Body::Binary(bytes) => self.body(bytes),
            Body::File(file) => self.body(file),
            Body::Form(form) => self.form(&form),
            Body::Json(json) => self.json(&json),
            Body::Multipart(parts) => {
                let mut form = reqwest::multipart::Form::new();

                for field in parts {
                    form = match field.value {
                        MultipartValue::Text(value) => form.text(field.name, value),
                        MultipartValue::File(path) => form.file(field.name, path).await?,
                    };
                }

                self.multipart(form)
            }
            Body::Raw(string) => self.body(string),
        };

        Ok(req)
    }
    fn apply_query(self, query: Option<&[(String, String)]>) -> Self {
        match query {
            Some(query) => self.query(query),
            None => self,
        }
    }
    fn apply_timeout(self, timeout: Option<std::time::Duration>) -> Self {
        match timeout {
            Some(timeout) => self.timeout(timeout),
            None => self,
        }
    }
}
