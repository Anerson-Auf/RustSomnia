use reqwest::RequestBuilder;

pub enum ApiKeyLocation {
    Header,
    Query,
}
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

pub trait AuthExt {
    fn apply_auth(self, auth: Option<Auth>) -> Self;
}
impl AuthExt for RequestBuilder {
    fn apply_auth(self, auth: Option<Auth>) -> Self {
        match auth {
            None => self,
            Some(Auth::Basic { username, password }) => self.basic_auth(username, Some(password)),
            Some(Auth::Bearer { token }) => self.bearer_auth(token),
            Some(Auth::ApiKey {
                key,
                value,
                location,
            }) => match location {
                ApiKeyLocation::Header => self.header(key, value),
                ApiKeyLocation::Query => self.query(&[(key, value)]),
            },
        }
    }
}
