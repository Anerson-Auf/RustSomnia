use super::*;

pub(super) struct Endpoint {
    pub id: Uuid,
    pub method: SomniaMethod,
    pub path: String,
    pub name: String,
    pub folder: String,
    search: String,
}

pub(in crate::workspace_view::migration) struct Catalog {
    pub(in crate::workspace_view::migration) duplicate_ids: usize,
    pub(in crate::workspace_view::migration) links: HashMap<Uuid, refresh::Source>,
    pub(super) review: Option<refresh::Review>,
    pub(super) preview: Preview,
    pub(super) rows: Vec<Endpoint>,
    pub(super) visible: Vec<usize>,
    pub(super) selected: HashSet<Uuid>,
}

// Keep query strings, fragments and URL credentials out of the list and search index.
fn path(url: &str) -> &str {
    let url = url.trim().split(['?', '#']).next().unwrap_or_default();
    if let Some(rest) = url
        .strip_prefix("//")
        .or_else(|| url.split_once("://").map(|(_, rest)| rest))
    {
        return rest.find('/').map_or("/", |i| &rest[i..]);
    }
    url.strip_prefix("{{base_url}}").unwrap_or(url)
}

fn collect(groups: &[Collection], rows: &mut Vec<Endpoint>) {
    for group in groups {
        for req in &group.requests {
            let path = path(&req.url).to_owned();
            let name = if req.name.contains("://")
                || req.name.trim_start().starts_with("//")
                || req.name == req.url
                || req.name == path
            {
                String::new()
            } else {
                req.name
                    .split(['?', '#'])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            };
            let folder = group.name.chars().take(256).collect::<String>();
            let search = format!("{} {path} {name} {folder}", method(&req.method)).to_lowercase();
            rows.push(Endpoint {
                id: req.id,
                method: req.method.clone(),
                path,
                name,
                folder,
                search,
            });
        }
        collect(&group.collections, rows);
    }
}

impl Catalog {
    pub(in crate::workspace_view::migration) fn new(preview: Preview) -> Self {
        let mut rows = Vec::with_capacity(preview.requests);
        collect(&preview.workspace.collections, &mut rows);
        let selected = rows.iter().map(|r| r.id).collect();
        Self {
            links: HashMap::new(),
            duplicate_ids: 0,
            review: None,
            visible: (0..rows.len()).collect(),
            preview,
            rows,
            selected,
        }
    }

    pub(super) fn filter(&mut self, text: &str) {
        let text = text.to_lowercase();
        let terms: Vec<_> = text.split_whitespace().collect();
        self.visible.clear();
        self.visible
            .extend(self.rows.iter().enumerate().filter_map(|(i, row)| {
                terms
                    .iter()
                    .all(|word| row.search.contains(word))
                    .then_some(i)
            }));
    }

    pub(super) fn select_matches(&mut self, replace: bool) {
        if replace {
            self.selected.clear();
        }
        self.selected
            .extend(self.visible.iter().map(|&i| self.rows[i].id).filter(|id| {
                self.review
                    .as_ref()
                    .is_none_or(|review| review.changes[id].allowed())
            }));
        self.release_unselected();
    }

    pub(super) fn release_unselected(&mut self) {
        if let Some(review) = &mut self.review {
            let unused: Vec<_> = review
                .manual
                .keys()
                .copied()
                .filter(|id| !self.selected.contains(id))
                .collect();
            for id in unused {
                review.release(id);
            }
        }
    }

    pub(super) fn toggle(&mut self, id: Uuid) {
        if self
            .review
            .as_ref()
            .is_some_and(|r| !r.changes[&id].allowed())
        {
            return;
        }
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
    }

    pub(super) fn into_workspace(self) -> Workspace {
        fn prune(groups: &mut Vec<Collection>, selected: &HashSet<Uuid>) {
            groups.retain_mut(|folder| {
                folder.requests.retain(|r| selected.contains(&r.id));
                prune(&mut folder.collections, selected);
                !folder.requests.is_empty() || !folder.collections.is_empty()
            });
        }
        let mut ws = self.preview.workspace;
        if self.selected.len() != self.rows.len() {
            prune(&mut ws.collections, &self.selected);
        }
        ws
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_view::migration::parse;

    #[test]
    fn preview_omits_authority_even_without_a_scheme() {
        let c = Catalog::new(
            parse(
                br#"{"info":{"name":"API"},"item":[
                {"name":"//login:secret@example.test/users","request":{
                    "method":"GET","url":"//login:secret@example.test/users?key=private#fragment"
                }}
            ]}"#,
            )
            .unwrap(),
        );
        let row = &c.rows[0];
        assert_eq!(row.path, "/users");
        assert!(row.name.is_empty());
        for value in ["login", "secret", "example.test", "private", "fragment"] {
            assert!(!row.search.contains(value));
        }
        assert_eq!(path("//login:secret@example.test"), "/");
        assert_eq!(path("https://login:secret@example.test/a"), "/a");
        assert_eq!(path("{{base_url}}/orders"), "/orders");
    }

    #[test]
    fn filter_and_combine_matches_preserving_the_workspace() {
        let mut c = Catalog::new(
            parse(
                br#"{"openapi":"3.0.0","info":{"title":"Store"},
            "servers":[{"url":"https://example.test"}],"paths":{
            "/orders":{"get":{"tags":["Orders"]},"post":{"tags":["Orders"],"summary":"Buy"}},
            "/items/{id}":{"put":{"tags":["Products"]}},
            "/users":{"delete":{"tags":["Users"]}}}}"#,
            )
            .unwrap(),
        );
        c.filter("buy   POST");
        assert_eq!(c.visible.len(), 1);
        c.select_matches(true);
        c.filter("products /ITEMS");
        c.select_matches(false);
        c.filter("missing");
        assert!(c.visible.is_empty());
        assert_eq!(c.selected.len(), 2);
        let ws = c.into_workspace();
        assert_eq!(ws.collections.len(), 2);
        assert_eq!(ws.collections[0].requests.len(), 1);
        assert_eq!(ws.collections[0].requests[0].method, SomniaMethod::Post);
        assert_eq!(
            ws.collections[1].requests[0].url,
            "{{base_url}}/items/{{id}}"
        );
        assert_eq!(ws.active_environment, Some(ws.environments[0].id));
        assert_eq!(
            ws.environments[0].variables["base_url"].value,
            "https://example.test"
        );
    }

    #[test]
    fn nested_selection_uses_ids_and_omits_query_values_from_search() {
        let mut c = Catalog::new(
            parse(
                br#"{"info":{"name":"API"},"item":[{"name":"Group","item":[
            {"name":"same","request":{"method":"GET","url":"https://example.test/a?token=private"}},
            {"name":"same","request":{"method":"GET","url":"https://example.test/b"}}]}]}"#,
            )
            .unwrap(),
        );
        c.filter("private");
        assert!(c.visible.is_empty());
        c.filter("same");
        assert_eq!(c.visible.len(), 2);
        c.toggle(c.rows[1].id);
        let ws = c.into_workspace();
        let mut rows = vec![];
        collect(&ws.collections, &mut rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "/a");
        assert_eq!(rows[0].folder, "Group");
    }
}
