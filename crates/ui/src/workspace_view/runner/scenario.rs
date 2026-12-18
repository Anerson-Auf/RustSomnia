use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub(super) mod actions;
mod rules;
pub(super) use rules::Rules;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Step {
    #[serde(skip_serializing_if = "javascript::Scripts::empty")]
    pub javascript: javascript::Scripts,
    pub status: Option<u16>,
    pub max_ms: Option<u64>,
    pub header: String,
    pub pointer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json_limit_kib: Option<u16>,
    pub expected: String,
    pub capture: String,
    #[serde(skip_serializing_if = "Rules::empty")]
    pub rules: Rules,
}

fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl Step {
    pub(super) fn outputs(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.capture.as_str())
            .filter(|s| !s.is_empty())
            .chain(self.rules.captures.keys().map(String::as_str))
            .chain(self.rules.actions.outputs())
    }
    pub(super) fn chained(&self) -> bool {
        self.outputs().next().is_some()
    }
    pub(super) fn capture_bytes(&self, preview: usize) -> usize {
        if self.pointer.is_empty()
            && self.rules.no_json()
            && self.javascript.after.trim().is_empty()
        {
            preview
        } else {
            preview.max(self.json_limit())
        }
    }

    fn json_limit(&self) -> usize {
        usize::from(self.json_limit_kib.unwrap_or(512).min(512)) * 1024
    }

    // Both the desktop and JUnit expose only numeric measurements and fixed messages.
    pub(super) fn failure_detail(
        &self,
        rec: &engine::Record,
        translate: fn(&str) -> &str,
    ) -> Option<String> {
        if rec.skipped() {
            return None;
        }
        let issue = rec.issue?;
        Some(match (issue, self.status, rec.status, self.max_ms) {
            ("Step status mismatch", Some(want), Some(got), _) => format!(
                "{} HTTP {want}, {} HTTP {got}",
                translate("Expected"),
                translate("received")
            ),
            ("Step too slow", _, _, Some(limit)) => format!(
                "{} {limit} ms, {} {} ms",
                translate("Time limit"),
                translate("elapsed"),
                rec.elapsed_ms
            ),
            ("JSON value mismatch", ..) => {
                format!("{} ({})", translate(issue), translate("values hidden"))
            }
            _ => translate(issue).to_owned(),
        })
    }

    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.status.is_some_and(|s| !(100..600).contains(&s)) {
            return Err("Use a status from 100 to 599");
        }
        if self.json_limit_kib.is_some_and(|v| !(1..=512).contains(&v)) {
            return Err("Use a JSON limit from 1 to 512 KiB");
        }
        if self.max_ms == Some(0) {
            return Err("Use a positive time limit");
        }
        self.javascript.validate()?;
        self.rules.actions.validate()?;
        if self.capture.starts_with("hook_")
            || self.rules.captures.keys().any(|k| k.starts_with("hook_"))
        {
            return Err("Reserve hook_ for step actions");
        }
        if !self.rules.empty() {
            self.rules.validate()?;
        }
        if self.outputs().any(|key| key == "base_url")
            || self.rules.captures.contains_key(&self.capture)
        {
            return Err("Use unique output names other than base_url");
        }
        if !self.pointer.is_empty() && !rules::pointer_ok(&self.pointer) {
            return Err("Use a JSON pointer like /data/id");
        }
        if self.pointer.is_empty()
            && (!self.expected.is_empty()
                || !self.capture.is_empty()
                || (self.rules.empty()
                    && self.javascript.after.trim().is_empty()
                    && self.json_limit_kib.is_some()))
        {
            return Err("Select a JSON field first");
        }
        if !self.capture.is_empty() && !name_ok(&self.capture) {
            return Err("Use letters, digits or underscores for the output name");
        }
        if self.expected.starts_with("{{") && self.reference().is_none_or(|n| !name_ok(n)) {
            return Err("Use a variable like {{order_id}}");
        }
        if self.header.len() > 256 || self.expected.len() > 4096 || self.pointer.len() > 4096 {
            return Err("Step rule is too long");
        }
        Ok(())
    }

    pub(super) fn reference(&self) -> Option<&str> {
        self.expected
            .strip_prefix("{{")?
            .strip_suffix("}}")
            .map(str::trim)
    }

    pub(super) fn expected_variable(&self, env: Option<&Environment>) -> Option<String> {
        let name = self.reference()?;
        env?.variables
            .get(name)
            .filter(|v| v.enabled)
            .map(|v| v.value.clone())
    }

    pub(super) fn check(
        &self,
        response: &ExecutionResponse,
        elapsed: u64,
        variable: Option<&str>,
    ) -> Result<Vec<(String, String)>, &'static str> {
        if self.status.is_some_and(|s| s != response.status) {
            return Err("Step status mismatch");
        }
        if self.max_ms.is_some_and(|ms| elapsed > ms) {
            return Err("Step too slow");
        }
        if !self.header.is_empty()
            && !response
                .headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case(&self.header))
        {
            return Err("Header missing");
        }
        let mut values = self.rules.actions.collect(response)?;
        if self.pointer.is_empty() && self.rules.no_json() {
            return Ok(values);
        }
        if response.body_size > self.json_limit() as u64 {
            return Err("JSON check blocked by body limit");
        }
        if response.body_size != response.body.len() as u64 || response.full_body.is_some() {
            return Err("Incomplete JSON body");
        }
        let json =
            serde_json::from_slice::<Value>(&response.body).map_err(|_| "Invalid JSON body")?;
        values.extend(self.rules.evaluate(&json, response.status)?);
        if self.pointer.is_empty() {
            return Ok(values);
        }
        let v = json.pointer(&self.pointer).ok_or("JSON field missing")?;
        if self.expected.is_empty() && self.capture.is_empty() {
            return Ok(values);
        }
        let actual = rules::scalar(v)?;
        if !self.expected.is_empty() {
            let want = if self.reference().is_some() {
                variable.ok_or("Expected variable unavailable")?
            } else {
                self.expected.as_str()
            };
            if actual != want {
                return Err("JSON value mismatch");
            }
        }
        if !self.capture.is_empty() {
            values.push((
                self.capture.clone(),
                rules::capture(actual, response.status)?,
            ));
        }
        Ok(values)
    }
}

pub(super) fn validate_steps(entries: &[Entry], parallel: usize) -> Result<bool, &'static str> {
    let mut names = HashSet::new();
    for entry in entries {
        let s = &entry.step;
        if entry.selected {
            s.validate()?;
        }
        for key in s.outputs() {
            if !entry.selected {
                return Err("Select all steps that pass values or clear their outputs");
            }
            if !names.insert(key) {
                return Err("Use a different output name for each step");
            }
        }
    }
    let scripted = entries
        .iter()
        .any(|e| e.selected && !e.step.javascript.empty());
    if (scripted || !names.is_empty()) && parallel != 1 {
        return Err("Set concurrency to 1 to pass values");
    }
    Ok(scripted || !names.is_empty())
}

// Owned by a single invocation, never by the plan kept for retry or by the desktop.
pub(super) struct Outputs {
    round: std::sync::atomic::AtomicUsize,
    state: std::sync::Mutex<Option<serde_json::Value>>,
    id: Uuid,
    values: std::sync::Mutex<HashMap<String, Option<String>>>,
}

impl Outputs {
    pub(super) fn script_state(&self) -> Option<serde_json::Value> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
    pub(super) fn save_state(&self, value: Option<serde_json::Value>) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
    pub(super) fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            round: std::sync::atomic::AtomicUsize::new(usize::MAX),
            state: Default::default(),
            values: Default::default(),
        }
    }
    pub(super) fn environment(&self, plan: &Plan, index: usize) -> Option<Environment> {
        let mut env = plan.env.clone();
        if let Some(data) = &plan.inputs {
            data.bind(index, &mut env);
        }
        if plan.chained {
            let env = env.get_or_insert_with(|| Environment {
                id: self.id,
                name: "Runner".into(),
                variables: HashMap::new(),
            });
            let mut vars = self.values.lock().unwrap_or_else(|e| e.into_inner());
            let round = index / plan.targets.len();
            if self.round.swap(round, std::sync::atomic::Ordering::Relaxed) != round {
                self.save_state(None);
                vars.clear();
            }
            for (name, value) in vars.iter() {
                let Some(value) = value else {
                    env.variables.remove(name);
                    continue;
                };
                env.variables.insert(
                    name.clone(),
                    EnvironmentValue {
                        value: value.clone(),
                        enabled: true,
                        secret: true,
                    },
                );
            }
        }
        env
    }
    pub(super) fn publish(
        &self,
        changes: HashMap<String, Option<String>>,
    ) -> Result<(), &'static str> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut vars = self.values.lock().unwrap_or_else(|e| e.into_inner());
        vars.extend(changes);
        if vars.len() > 1024
            || vars.values().flatten().map(String::len).sum::<usize>() > 1024 * 1024
        {
            vars.clear();
            return Err("JavaScript variable limit exceeded");
        }
        Ok(())
    }
    pub(super) fn put(&self, name: &str, value: String) {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), Some(value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use insomnia_application::contracts::ResponseHeader;

    fn response() -> ExecutionResponse {
        let body = br#"{"a/b~":[{"id":42}],"other":"private"}"#.to_vec();
        ExecutionResponse {
            status: 201,
            body_size: body.len() as u64,
            body,
            headers: vec![ResponseHeader {
                name: "X-Id".into(),
                value: "hidden".into(),
            }],
            headers_elapsed: Duration::ZERO,
            dns: Duration::ZERO,
            connect: Duration::ZERO,
            elapsed: Duration::from_millis(2),
            details: String::new(),
            full_body: None,
        }
    }

    #[test]
    fn failure_details_show_measurements_but_never_templates_or_values() {
        let step = Step {
            status: Some(201),
            max_ms: Some(75),
            header: "private header".into(),
            expected: "private literal".into(),
            pointer: "/private".into(),
            ..Step::default()
        };
        let mut row = engine::Record {
            number: 1,
            target: 0,
            status: Some(409),
            elapsed_ms: 91,
            stream: None,
            bytes: 1024,
            issue: Some("Step status mismatch"),
            success: false,
        };
        let detail = |r: &engine::Record| step.failure_detail(r, |text| text).unwrap();
        assert_eq!(detail(&row), "Expected HTTP 201, received HTTP 409");
        row.issue = Some("Step too slow");
        assert_eq!(detail(&row), "Time limit 75 ms, elapsed 91 ms");
        row.issue = Some("JSON value mismatch");
        assert_eq!(detail(&row), "JSON value mismatch (values hidden)");
        row.issue = None;
        assert!(step.failure_detail(&row, |text| text).is_none());
    }

    #[test]
    fn schema_ranges_and_multiple_outputs_are_atomic() {
        let mut step:Step=serde_json::from_str(r#"{"rules":{"schema":{"type":"object","required":["other"]},"numbers":[{"pointer":"/a~1b~0/0/id","min":42,"max":42}],"captures":{"a":"/other","b":"/a~1b~0/0/id"}}}"#).unwrap();
        step.validate().unwrap();
        let r = response();
        assert_eq!(
            step.check(&r, 5, None).unwrap(),
            [
                ("a".to_owned(), "private".to_owned()),
                ("b".to_owned(), "42".to_owned())
            ]
        );
        step.rules.captures.insert("c".into(), "/missing".into());
        assert_eq!(step.check(&r, 5, None), Err("JSON field missing"));
        for (rule, msg) in [
            (
                r#"{"schema":{"required":["missing"]}}"#,
                "JSON Schema mismatch",
            ),
            (
                r#"{"numbers":[{"pointer":"/a~1b~0/0/id","max":41.9}]}"#,
                "JSON number outside range",
            ),
        ] {
            step.rules = serde_json::from_str(rule).unwrap();
            step.validate().unwrap();
            assert_eq!(step.check(&r, 5, None), Err(msg))
        }
        for rule in [
            r#"{"numbers":[{"pointer":"/id","min":3,"max":1}]}"#,
            r#"{"schema":{"$ref":"file:///x"}}"#,
            r#"{"captures":{"base_url":"/id"}}"#,
        ] {
            step.rules = serde_json::from_str(rule).unwrap();
            assert!(step.validate().is_err())
        }
    }

    #[test]
    fn escaped_fields_and_private_expectations() {
        let r = response();
        let mut step = Step {
            pointer: "/a~1b~0/0/id".into(),
            capture: "order_id".into(),
            status: Some(201),
            max_ms: Some(30),
            header: "x-id".into(),
            ..Step::default()
        };
        assert_eq!(step.check(&r, 30, None).unwrap()[0].1, "42");
        assert_eq!(step.check(&r, 31, None), Err("Step too slow"));
        step.expected = "{{order_id}}".into();
        assert_eq!(
            step.check(&r, 0, None),
            Err("Expected variable unavailable")
        );
        assert_eq!(
            step.check(&r, 0, Some("secret")),
            Err("JSON value mismatch")
        );
        assert!(step.check(&r, 0, Some("42")).is_ok());
        step.header = "missing".into();
        assert_eq!(step.check(&r, 0, None), Err("Header missing"));
    }

    #[test]
    fn json_limit_is_independent_of_the_preview_and_checks_the_end() {
        let mut r = response();
        let mut step = Step::default();
        assert_eq!(step.capture_bytes(32768), 32768);
        step.pointer = "/id".into();
        step.capture = "id".into();
        assert_eq!(step.capture_bytes(32768), 524288);
        for size in [32768, 32769, 131072, 524288] {
            r.body = br#"{"id":42}"#.to_vec();
            r.body.resize(size, b' ');
            r.body_size = size as u64;
            assert_eq!(step.check(&r, 0, None).unwrap()[0].1, "42");
            r.body[size - 1] = b'!';
            assert_eq!(step.check(&r, 0, None), Err("Invalid JSON body"));
        }
        r.body_size += 1;
        assert_eq!(
            step.check(&r, 0, None),
            Err("JSON check blocked by body limit")
        );
        for size in [0, 513] {
            step.json_limit_kib = Some(size);
            assert!(step.validate().is_err());
        }
        step.json_limit_kib = Some(1);
        assert!(step.validate().is_ok());
        assert_eq!(step.capture_bytes(32768), 32768);
        r.body_size = 1025;
        assert_eq!(
            step.check(&r, 0, None),
            Err("JSON check blocked by body limit")
        );
    }
    #[test]
    fn missing_partial_and_failed_responses_never_publish_outputs() {
        let mut r = response();
        let mut s = Step {
            pointer: "/missing".into(),
            capture: "id".into(),
            ..Step::default()
        };
        assert_eq!(s.check(&r, 0, None), Err("JSON field missing"));
        s.pointer = "/other".into();
        r.status = 401;
        assert_eq!(s.check(&r, 0, None), Err("Cannot pass this value"));
        r.status = 201;
        r.body_size += 1;
        assert_eq!(s.check(&r, 0, None), Err("Incomplete JSON body"));
    }
    #[test]
    fn no_parallel_or_ambiguous_producers() {
        let entry = || Entry {
            rpc: None,
            id: Uuid::new_v4(),
            label: String::new(),
            selected: true,
            delay: None,
            step: Step {
                capture: "id".into(),
                pointer: "/id".into(),
                ..Step::default()
            },
        };
        assert_eq!(validate_steps(&[entry()], 1), Ok(true));
        assert!(validate_steps(&[entry(), entry()], 1).is_err());
        assert!(validate_steps(&[entry()], 2).is_err());
        let mut old = entry();
        old.selected = false;
        assert!(validate_steps(&[old], 1).is_err());
    }
}
