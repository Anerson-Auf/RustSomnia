use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

fn digest(value: impl serde::Serialize) -> String {
    let bytes = serde_json::to_vec(&value).expect("serializable request fields");
    URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

// Store fingerprints instead of duplicating imported bodies and header values.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Source {
    op: Option<String>,
    route: String,
    name: String,
    query: String,
    headers: String,
    body: String,
}
impl Source {
    pub(super) fn from(r: &Request, id: &str) -> Self {
        Self {
            op: (!id.trim().is_empty()).then(|| digest(id)),
            route: digest((&r.method, &r.url)),
            name: digest(&r.name),
            query: digest(&r.query),
            headers: digest(&r.headers),
            body: match &r.body {
                Some(Body::Binary(_) | Body::Multipart(_)) => String::new(),
                _ => digest(&r.body),
            },
        }
    }
}

type Links = HashMap<Uuid, Source>;

pub(super) fn duplicate_ids(links: &Links) -> usize {
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for op in links.values().filter_map(|s| s.op.as_ref()) {
        if !seen.insert(op) {
            duplicates.insert(op);
        }
    }
    duplicates.len()
}

fn requests(groups: &[Collection]) -> Vec<&Request> {
    fn collect<'a>(groups: &'a [Collection], out: &mut Vec<&'a Request>) {
        for group in groups {
            out.extend(&group.requests);
            collect(&group.collections, out);
        }
    }
    let mut out = Vec::new();
    collect(groups, &mut out);
    out
}

#[derive(Default)]
struct Index {
    ops: HashMap<String, Option<Uuid>>,
    paths: HashMap<String, Option<Uuid>>,
}
impl Index {
    fn add(&mut self, id: Uuid, s: &Source) {
        if let Some(op) = &s.op {
            self.ops
                .entry(op.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some(id));
        }
        self.paths
            .entry(s.route.clone())
            .and_modify(|v| *v = None)
            .or_insert(Some(id));
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Change {
    New,
    Link(Uuid),
    Update(Uuid),
    Local(Uuid),
    Same(Uuid),
    Ambiguous,
}
impl Change {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "Add",
            Self::Link(_) => "Link only",
            Self::Update(_) => "Update",
            Self::Local(_) => "Keep local edits",
            Self::Same(_) => "Unchanged",
            Self::Ambiguous => "Choose match",
        }
    }
    pub(super) fn allowed(self) -> bool {
        !matches!(self, Self::Same(_) | Self::Ambiguous)
    }
    fn target(self) -> Option<Uuid> {
        match self {
            Self::Link(id) | Self::Update(id) | Self::Local(id) | Self::Same(id) => Some(id),
            _ => None,
        }
    }
}
fn compare(
    target: Uuid,
    actual: &Source,
    base: Option<&Source>,
    next: &Source,
) -> (Change, Vec<&'static str>) {
    let Some(base) = base else {
        return (Change::Link(target), vec![]);
    };
    if base == next {
        return (Change::Same(target), vec![]);
    }
    let mut fields = Vec::new();
    let mut local = false;
    for (field, before, now, after) in [
        ("Method / URL", &base.route, &actual.route, &next.route),
        ("Name", &base.name, &actual.name, &next.name),
        ("Query", &base.query, &actual.query, &next.query),
        ("Headers", &base.headers, &actual.headers, &next.headers),
        ("Body", &base.body, &actual.body, &next.body),
    ] {
        if before != now {
            local = true;
        } else if before != after {
            fields.push(field);
        }
    }
    (
        if local {
            Change::Local(target)
        } else {
            Change::Update(target)
        },
        fields,
    )
}

pub(super) struct Choice {
    pub id: Uuid,
    pub label: String,
    pub change: Change,
    pub fields: Vec<&'static str>,
}

pub(super) struct Review {
    pub manual: HashMap<Uuid, String>,
    pub workspace: Uuid,
    pub changes: HashMap<Uuid, Change>,
    pub fields: HashMap<Uuid, Vec<&'static str>>,
    pub retained: usize,
}
impl Review {
    pub(super) fn new(ws: &Workspace, old: &Links, new: &Links) -> Self {
        let mut previous = Index::default();
        let mut incoming = Index::default();
        let mut local = HashMap::new();
        for r in requests(&ws.collections) {
            let actual = Source::from(r, "");
            previous.add(r.id, old.get(&r.id).unwrap_or(&actual));
            local.insert(r.id, actual);
        }
        for (&id, s) in new {
            incoming.add(id, s);
        }
        let mut changes = HashMap::new();
        let mut used = HashMap::new();
        let mut fields = HashMap::new();
        for (&id, s) in new {
            let by_op = s.op.as_ref().and_then(|op| {
                if incoming.ops.get(op) == Some(&Some(id)) {
                    previous.ops.get(op).copied().flatten()
                } else {
                    None
                }
            });
            let by_path = previous.paths.get(&s.route).copied();
            let conflict =
                by_op.is_some_and(|target| by_path.is_some() && old[&target].route != s.route);
            let change = if conflict || by_op.is_none() && by_path == Some(None) {
                Change::Ambiguous
            } else if let Some(target) = by_op.or(by_path.flatten()) {
                let (change, list) = compare(target, &local[&target], old.get(&target), s);
                if !list.is_empty() {
                    fields.insert(id, list);
                }
                change
            } else if s
                .op
                .as_ref()
                .is_some_and(|op| previous.ops.contains_key(op))
            {
                Change::Ambiguous
            } else {
                Change::New
            };
            if let Some(target) = change.target().or(by_op).or(by_path.flatten()) {
                *used.entry(target).or_insert(0usize) += 1;
            }
            changes.insert(id, change);
        }
        for (incoming, change) in &mut changes {
            if change.allowed() && change.target().is_some_and(|id| used[&id] > 1) {
                *change = Change::Ambiguous;
                fields.remove(incoming);
            }
        }
        let claimed: HashSet<_> = changes.values().filter_map(|c| c.target()).collect();
        let retained = local
            .keys()
            .filter(|id| old.contains_key(id) && !claimed.contains(id))
            .count();
        Self {
            manual: HashMap::new(),
            workspace: ws.id,
            changes,
            fields,
            retained,
        }
    }

    // Build candidates on demand. A spec with many duplicate IDs must not allocate a cross product.
    pub(super) fn choices(&self, ws: &Workspace, old: &Links, next: &Source) -> Vec<Choice> {
        let reserved: HashSet<_> = self.changes.values().filter_map(|c| c.target()).collect();
        let mut choices = Vec::new();
        let mut groups: Vec<_> = ws.collections.iter().rev().collect();
        while let Some(group) = groups.pop() {
            groups.extend(group.collections.iter().rev());
            for r in &group.requests {
                if reserved.contains(&r.id) {
                    continue;
                }
                let base = old.get(&r.id);
                let matches = base.map_or_else(
                    || digest((&r.method, &r.url)) == next.route,
                    |b| b.route == next.route || (next.op.is_some() && next.op == b.op),
                );
                if !matches {
                    continue;
                }
                let (change, fields) = compare(r.id, &Source::from(r, ""), base, next);
                if !change.allowed() {
                    continue;
                }
                let name = if r.name.contains("://") || r.name.starts_with("//") || r.name == r.url
                {
                    ""
                } else {
                    r.name.split(['?', '#']).next().unwrap_or_default()
                };
                let label = format!(
                    "{}  {}  {} / {}",
                    &r.id.to_string()[..8],
                    method(&r.method),
                    group.name,
                    name
                );
                choices.push(Choice {
                    id: r.id,
                    label,
                    change,
                    fields,
                });
            }
        }
        choices
    }

    pub(super) fn resolve(&mut self, source: Uuid, choice: Choice) -> bool {
        if self.changes.get(&source) != Some(&Change::Ambiguous)
            || self.changes.values().any(|c| c.target() == Some(choice.id))
        {
            return false;
        }
        if !matches!(choice.change, Change::Link(_)) {
            self.retained -= 1;
        }
        self.changes.insert(source, choice.change);
        self.fields.insert(source, choice.fields);
        self.manual.insert(source, choice.label);
        true
    }

    pub(super) fn release(&mut self, source: Uuid) {
        if self.manual.remove(&source).is_some() {
            if !matches!(self.changes[&source], Change::Link(_)) {
                self.retained += 1;
            }
            self.changes.insert(source, Change::Ambiguous);
            self.fields.remove(&source);
        }
    }

    pub(super) fn apply(
        &self,
        ws: &Workspace,
        old: &Links,
        new: &Links,
        selected: Workspace,
    ) -> (Workspace, Links, HashSet<Uuid>) {
        let mut out = ws.clone();
        let mut links = HashMap::new();
        let mut updates = HashMap::new();
        let mut added = Collection::new("OpenAPI");
        for r in requests(&selected.collections) {
            let change = self.changes[&r.id];
            if !change.allowed() {
                continue;
            }
            if let Some(id) = change.target() {
                links.insert(id, new[&r.id].clone());
                if !matches!(change, Change::Link(_)) {
                    updates.insert(id, r);
                }
            } else {
                links.insert(r.id, new[&r.id].clone());
                added.requests.push(r.clone());
            }
        }
        fn visit(nodes: &mut [Collection], updates: &HashMap<Uuid, &Request>, old: &Links) {
            for node in nodes {
                for r in &mut node.requests {
                    let Some(&next) = updates.get(&r.id) else {
                        continue;
                    };
                    let base = &old[&r.id];
                    let local = Source::from(r, "");
                    if local.route == base.route {
                        r.method = next.method.clone();
                        r.url.clone_from(&next.url);
                    }
                    if local.name == base.name {
                        r.name.clone_from(&next.name);
                    }
                    if local.query == base.query {
                        r.query.clone_from(&next.query);
                    }
                    if local.headers == base.headers {
                        r.headers.clone_from(&next.headers);
                    }
                    if local.body == base.body {
                        r.body.clone_from(&next.body);
                    }
                }
                visit(&mut node.collections, updates, old);
            }
        }
        visit(&mut out.collections, &updates, old);
        if !added.requests.is_empty() {
            if let Some(group) = out.collections.iter_mut().find(|c| c.name == "OpenAPI") {
                group.requests.extend(added.requests);
            } else {
                out.collections.push(added);
            }
        }
        (out, links, updates.into_keys().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(path: &str, op: &str, title: &str) -> (Workspace, Links) {
        let data = serde_json::json!({"openapi":"3.1.0","paths":{(path):{"get":{"summary":title,"operationId":op,"parameters":[{"in":"query","name":"limit","example":title}]}}}});
        let mut links = Links::new();
        let ws = parse_linked(&serde_json::to_vec(&data).unwrap(), &mut links)
            .unwrap()
            .workspace;
        (ws, links)
    }

    #[test]
    fn stable_id_moves_a_route_and_preserves_local_values() {
        let (mut ws, old) = spec("/users", "list", "before");
        let request = &mut ws.collections[0].requests[0];
        let id = request.id;
        request.name = "My custom name".into();
        request.headers.entries.push(Header {
            name: "X-Test".into(),
            value: "local".into(),
            enabled: true,
        });
        request.auth = Some(Auth::Bearer {
            token: "demo".into(),
        });
        ws.environments[0]
            .variables
            .get_mut("base_url")
            .unwrap()
            .value = "https://local.test".into();
        let (next, new) = spec("/people", "list", "after");
        let review = Review::new(&ws, &old, &new);
        assert_eq!(review.changes.values().next(), Some(&Change::Local(id)));
        let (result, links, changed) = review.apply(&ws, &old, &new, next);
        let r = &result.collections[0].requests[0];
        assert_eq!(r.id, id);
        assert_eq!(r.url, "{{base_url}}/people");
        assert_eq!(r.name, "My custom name");
        assert_eq!(r.query[0].value, "after");
        assert_eq!(r.headers.entries[0].value, "local");
        assert!(r.auth.is_some());
        assert!(changed.contains(&id));
        assert_eq!(
            result.environments[0].variables["base_url"].value,
            "https://local.test"
        );
        assert_eq!(
            Review::new(&result, &links, &new).changes.values().next(),
            Some(&Change::Same(id))
        );
        let saved = serde_json::to_string(&links).unwrap();
        assert!(!saved.contains("demo") && !saved.contains("after"));
    }

    #[test]
    fn duplicate_routes_are_not_overwritten_and_legacy_requests_are_only_linked() {
        let (mut ws, _) = spec("/orders", "", "local");
        let (next, incoming) = spec("/orders", "new", "new");
        let review = Review::new(&ws, &Links::new(), &incoming);
        let id = ws.collections[0].requests[0].id;
        assert_eq!(review.changes.values().next(), Some(&Change::Link(id)));
        let (out, _, updates) = review.apply(&ws, &Links::new(), &incoming, next);
        assert_eq!(out.collections[0].requests[0].name, "local");
        assert!(updates.is_empty());
        let mut copy = ws.collections[0].requests[0].clone();
        copy.id = Uuid::new_v4();
        ws.collections[0].requests.push(copy);
        let review = Review::new(&ws, &Links::new(), &incoming);
        assert_eq!(review.changes.values().next(), Some(&Change::Ambiguous));
    }

    #[test]
    fn a_manual_link_survives_duplicate_paths_and_only_updates_the_chosen_copy() {
        let (mut ws, _) = spec("/orders", "", "first");
        let mut copy = ws.collections[0].requests[0].clone();
        copy.id = Uuid::new_v4();
        copy.name = "second".into();
        let target = copy.id;
        ws.collections[0].requests.push(copy);
        let (next, new) = spec("/orders", "all", "imported");
        let source = *new.keys().next().unwrap();
        let old = Links::new();
        let mut review = Review::new(&ws, &old, &new);
        let mut choices = review.choices(&ws, &old, &new[&source]);
        assert_eq!(choices.len(), 2);
        assert!(review.resolve(source, choices.pop().unwrap()));
        assert_eq!(review.changes[&source], Change::Link(target));
        assert!(!review.resolve(source, choices.pop().unwrap()));
        let (linked, links, updated) = review.apply(&ws, &old, &new, next);
        assert!(updated.is_empty());
        assert_eq!(links.len(), 1);
        assert_eq!(
            Review::new(&linked, &links, &new).changes[&source],
            Change::Same(target)
        );
        let (latest, changes) = spec("/orders", "all", "changed");
        let plan = Review::new(&linked, &links, &changes);
        let (result, _, updated) = plan.apply(&linked, &links, &changes, latest);
        assert_eq!(updated, HashSet::from([target]));
        assert_eq!(result.collections[0].requests[0].name, "first");
        assert_eq!(result.collections[0].requests[1].name, "second");
    }

    #[test]
    fn two_incoming_operations_cannot_claim_the_same_local_target() {
        let (mut ws, old) = spec("/users", "list", "before");
        let id = ws.collections[0].requests[0].id;
        ws.collections[0].requests[0].name = "Edited locally".into();
        let (_, mut new) = spec("/people", "list", "after");
        let first = *new.keys().next().unwrap();
        let (_, other) = spec("/users", "other", "second");
        let second = *other.keys().next().unwrap();
        new.extend(other);
        let mut review = Review::new(&ws, &old, &new);
        assert!(review.changes.values().all(|c| *c == Change::Ambiguous));
        let a = review.choices(&ws, &old, &new[&first]).pop().unwrap();
        let b = review.choices(&ws, &old, &new[&second]).pop().unwrap();
        assert!(review.resolve(first, a));
        assert_eq!(review.changes[&first], Change::Local(id));
        assert_eq!(review.retained, 0);
        assert!(!review.fields[&first].contains(&"Name"));
        assert!(!review.resolve(second, b));
        assert!(review.choices(&ws, &old, &new[&second]).is_empty());
        review.release(first);
        assert_eq!(review.retained, 1);
        assert_eq!(review.choices(&ws, &old, &new[&second]).len(), 1);
    }

    #[test]
    fn missing_operations_survive_and_new_paths_are_explicit_additions() {
        let (ws, links) = spec("/old", "old", "one");
        let (next, incoming) = spec("/next", "next", "two");
        let review = Review::new(&ws, &links, &incoming);
        assert_eq!(review.retained, 1);
        assert_eq!(review.changes.values().next(), Some(&Change::New));
        let (result, _, _) = review.apply(&ws, &links, &incoming, next);
        assert_eq!(requests(&result.collections).len(), 2);
        assert_eq!(result.collections[0].requests[0].url, "{{base_url}}/old");
    }
}
