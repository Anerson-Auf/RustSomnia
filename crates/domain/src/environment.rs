use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Environment {
    pub id: Uuid,
    pub name: String,
    pub variables: HashMap<String, EnvironmentValue>,
}

#[derive(Debug, Clone)]
pub struct EnvironmentValue {
    pub value: String,
    pub enabled: bool,
    pub secret: bool,
}

impl Environment {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            variables: HashMap::new(),
        }
    }
}
