use uuid::Uuid;

use crate::Request;

#[derive(Debug, Clone)]
pub struct Collection {
    pub id: Uuid,
    pub name: String,
    pub requests: Vec<Request>,
    pub collections: Vec<Collection>,
}

impl Collection {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            requests: Vec::new(),
            collections: Vec::new(),
        }
    }
}
