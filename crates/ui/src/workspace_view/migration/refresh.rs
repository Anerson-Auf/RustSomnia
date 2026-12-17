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
    Same,
    Ambiguous,
}
impl Change {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::New => "Add",
            Self::Link(_) => "Link only",
            Self::Update(_) => "Update",
            Self::Local(_) => "Keep local edits",
            Self::Same => "Unchanged",
            Self::Ambiguous => "Ambiguous",
        }
    }
    pub(super) fn allowed(self) -> bool {
        !matches!(self, Self::Same | Self::Ambiguous)
    }
    fn target(self) -> Option<Uuid> {
        match self {
            Self::Link(id) | Self::Update(id) | Self::Local(id) => Some(id),
            _ => None,
        }
    }
}
pub(super) struct Review {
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
        for (&id, s) in new {
            let by_op = s.op.as_ref().and_then(|op| {
                if incoming.ops.get(op) == Some(&Some(id)) {
                    previous.ops.get(op).copied().flatten()
                } else {
                    None
                }
            });
            let by_path = previous.paths.get(&s.route).copied();
            let conflict = by_op.is_some() && by_path.is_some() && by_path != Some(by_op);
            let change = if conflict || by_op.is_none() && by_path == Some(None) {
                Change::Ambiguous
            } else if let Some(target) = by_op.or(by_path.flatten()) {
                let actual = &local[&target];
                match old.get(&target) {
                    None => Change::Link(target),
                    Some(base) if base == s => Change::Same,
                    Some(base)
                        if actual.route != base.route
                            || actual.name != base.name
                            || actual.query != base.query
                            || actual.headers != base.headers
                            || actual.body != base.body =>
                    {
                        Change::Local(target)
                    }
                    Some(_) => Change::Update(target),
                }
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
        for change in changes.values_mut() {
            if change.target().is_some_and(|id| used[&id] > 1) {
                *change = Change::Ambiguous;
            }
        }
        let retained = local
            .keys()
            .filter(|id| old.contains_key(id) && !used.contains_key(id))
            .count();
        let mut fields = HashMap::new();
        for (&id, change) in &changes {
            let Some(target) = change.target() else {
                continue;
            };
            let Some(base) = old.get(&target) else {
                continue;
            };
            let actual = &local[&target];
            let next = &new[&id];
            let mut list = Vec::new();
            for (field, before, now, after) in [
                ("Method / URL", &base.route, &actual.route, &next.route),
                ("Name", &base.name, &actual.name, &next.name),
                ("Query", &base.query, &actual.query, &next.query),
                ("Headers", &base.headers, &actual.headers, &next.headers),
                ("Body", &base.body, &actual.body, &next.body),
            ] {
                if before == now && before != after {
                    list.push(field);
                }
            }
            fields.insert(id, list);
        }
        Self {
            workspace: ws.id,
            changes,
            fields,
            retained,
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
            Some(&Change::Same)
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
