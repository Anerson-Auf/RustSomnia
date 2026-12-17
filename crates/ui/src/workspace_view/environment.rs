use super::*;

fn combine(base: &Environment, selected: &Environment) -> Environment {
    let mut resolved = selected.clone();
    for (name, value) in &base.variables {
        if value.enabled
            && !value.secret
            && !name.starts_with('$')
            && !resolved.variables.contains_key(name)
        {
            resolved.variables.insert(name.clone(), value.clone());
        }
    }
    resolved
}

impl InsomniaAppView {
    fn selected_environment(&self) -> Option<&Environment> {
        let id = self.ws().active_environment?;
        self.ws().environments.iter().find(|e| e.id == id)
    }
    pub(super) fn base(&self) -> Option<&Environment> {
        let ws = self.ws();
        let id = self.desktop.base_environments.get(&ws.id)?;
        ws.environments.iter().find(|e| e.id == *id)
    }
    pub(super) fn environment(&self) -> Option<&Environment> {
        let selected = self.selected_environment()?;
        let Some(base) = self.base().filter(|b| b.id != selected.id) else {
            return Some(selected);
        };
        Some(self.inherited.get_or_init(|| combine(base, selected)))
    }
    pub(super) fn variable_source(&self, name: &str) -> &str {
        if name.starts_with('$') {
            return tr("Generated at send");
        }
        self.selected_environment()
            .filter(|e| e.variables.contains_key(name))
            .or_else(|| self.base())
            .map_or("", |e| e.name.as_str())
    }
    pub(super) fn choose_base(&mut self, id: Option<Uuid>, cx: &mut Cx) {
        let key = self.ws().id;
        if let Some(id) = id {
            if !self.ws().environments.iter().any(|e| e.id == id) {
                return;
            }
            self.desktop.base_environments.insert(key, id);
        } else {
            self.desktop.base_environments.remove(&key);
        }
        self.inherited.take();
        self.repeat = None;
        self.revision += 1;
        self.note(tr("Base environment updated"), false, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value(s: &str, enabled: bool, secret: bool) -> EnvironmentValue {
        EnvironmentValue {
            value: s.into(),
            enabled,
            secret,
        }
    }
    #[test]
    fn overrides_include_disabled_values_and_exclude_base_secrets() {
        let mut base = Environment::new("base");
        for key in ["path", "host", "token", "off", "blocked", "$uuid"] {
            base.variables
                .insert(key.into(), value("base", key != "off", key == "token"));
        }
        let mut active = Environment::new("dev");
        active
            .variables
            .insert("host".into(), value("dev", true, false));
        active
            .variables
            .insert("blocked".into(), value("unused", false, false));
        let resolved = combine(&base, &active);
        assert_eq!(resolved.id, active.id);
        assert_eq!(resolved.name, "dev");
        assert!(!resolved.variables["blocked"].enabled);
        for key in ["token", "off", "$uuid"] {
            assert!(!resolved.variables.contains_key(key));
        }
        let mut r = transfer::blank();
        r.url = "https://{{host}}.test/{{path}}".into();
        let request = insomnia_application::request_preparation::RequestPreparation::prepare(
            &r,
            Some(&resolved),
        )
        .unwrap();
        assert_eq!(request.url, "https://dev.test/base");
        assert_eq!(active.variables.len(), 2);
        assert_eq!(base.variables["host"].value, "base");
    }
}
