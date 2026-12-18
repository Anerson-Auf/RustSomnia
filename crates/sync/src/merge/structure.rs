//! Resolve identity and parentage across the whole tree before merging sibling order.
//! A move is one change of parent, never a deletion followed by an unrelated insert.
use super::{Decisions, Overlap, conflict, merge_item, pick, short};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const ROOT: &str = "root";
type Result<T> = std::result::Result<T, Overlap>;
type Order<'a> = (&'a str, bool);

#[derive(Clone, Copy, PartialEq)]
struct Node<'a> {
    parent: &'a str,
    folder: bool,
    value: &'a Value,
}
#[derive(Default)]
struct Tree<'a> {
    nodes: HashMap<&'a str, Node<'a>>,
    orders: HashMap<Order<'a>, Vec<&'a str>>,
    reordered: HashSet<&'a str>,
}
impl<'a> Tree<'a> {
    fn index(values: &'a [Value]) -> Result<Self> {
        let mut tree = Self::default();
        tree.add(ROOT, true, values)?;
        Ok(tree)
    }
    fn add(&mut self, parent: &'a str, folder: bool, values: &'a [Value]) -> Result<()> {
        for value in values {
            let id = value["id"]
                .as_str()
                .ok_or_else(|| conflict(parent, "format"))?;
            if self
                .nodes
                .insert(
                    id,
                    Node {
                        parent,
                        folder,
                        value,
                    },
                )
                .is_some()
            {
                return Err(conflict(id, "format"));
            }
            self.orders.entry((parent, folder)).or_default().push(id);
            if folder {
                for (key, kind) in [("collections", true), ("requests", false)] {
                    self.add(
                        id,
                        kind,
                        value[key]
                            .as_array()
                            .ok_or_else(|| conflict(id, "format"))?,
                    )?;
                }
            }
        }
        Ok(())
    }
    fn order(&self, key: Order<'a>) -> &[&'a str] {
        self.orders.get(&key).map_or(&[], Vec::as_slice)
    }
    // Mark both ends of each inversion without charging unrelated inserts or removals.
    fn track_reorders(&mut self, base: &Self) {
        for (&key, items) in &self.orders {
            let ranks: HashMap<_, _> = base
                .order(key)
                .iter()
                .copied()
                .enumerate()
                .map(|(i, id)| (id, i))
                .collect();
            let ranked: Vec<_> = items
                .iter()
                .filter_map(|&id| ranks.get(id).map(|&i| (id, i)))
                .collect();
            let mut max = 0;
            for &(id, pos) in &ranked {
                if pos < max {
                    self.reordered.insert(id);
                }
                max = max.max(pos);
            }
            let mut min = usize::MAX;
            for &(id, pos) in ranked.iter().rev() {
                if pos > min {
                    self.reordered.insert(id);
                }
                min = min.min(pos);
            }
        }
    }
    fn subtree(&self, id: &'a str, side: bool, forced: &mut HashMap<&'a str, bool>) {
        forced.insert(id, side);
        for kind in [true, false] {
            for child in self.order((id, kind)) {
                self.subtree(child, side, forced);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Placement<'a> {
    parent: &'a str,
    folder: bool,
    // None keeps the ordinary per-field three-way merge.
    source: Option<&'a Value>,
    move_with_data: Option<bool>,
}
impl<'a> From<Node<'a>> for Placement<'a> {
    fn from(n: Node<'a>) -> Self {
        Self {
            parent: n.parent,
            folder: n.folder,
            source: Some(n.value),
            move_with_data: None,
        }
    }
}
type Plan<'a> = BTreeMap<&'a str, Placement<'a>>;

fn sides(l: Option<&Node<'_>>, r: Option<&Node<'_>>) -> String {
    let label = |n: Option<&Node<'_>>| {
        n.map_or_else(
            || "deleted".to_string(),
            |n| {
                format!(
                    "{} in {}",
                    if n.folder { "folder" } else { "request" },
                    short(n.parent)
                )
            },
        )
    };
    format!("local {} / remote {}", label(l), label(r))
}

struct Merge<'a, 'd> {
    base: Tree<'a>,
    local: Tree<'a>,
    remote: Tree<'a>,
    choices: &'d Decisions,
}
impl<'a> Merge<'a, '_> {
    fn side(&self, remote: bool) -> &Tree<'a> {
        if remote { &self.remote } else { &self.local }
    }
    fn placements(&self) -> Result<Plan<'a>> {
        let mut plan = Plan::new();
        let mut forced = HashMap::new();
        let ids = self
            .local
            .nodes
            .keys()
            .chain(self.remote.nodes.keys())
            .copied()
            .collect::<BTreeSet<_>>();
        // A folder decision covers its contents, including unchanged descendants. Visit
        // competing subtrees from the outside so the user need not confirm every child.
        let mut folders = Vec::new();
        for &id in &ids {
            let (old, l, r) = (
                self.base.nodes.get(id),
                self.local.nodes.get(id),
                self.remote.nodes.get(id),
            );
            if ![old, l, r].into_iter().flatten().any(|n| n.folder) {
                continue;
            }
            let field = match (old, l, r) {
                (Some(b), Some(item), None) if item != b || self.local.reordered.contains(id) => {
                    "delete/edit"
                }
                (Some(b), None, Some(item)) if item != b || self.remote.reordered.contains(id) => {
                    "delete/edit"
                }
                (None, Some(a), Some(b)) if a != b => "new folder",
                (Some(b), Some(l), Some(r)) if b.folder != l.folder || b.folder != r.folder => {
                    "item type"
                }
                _ => continue,
            };
            let depth = |tree: &Tree<'a>| {
                let mut n = id;
                let mut level = 0;
                while let Some(node) = tree.nodes.get(n) {
                    level += 1;
                    n = node.parent
                }
                if level == 0 { usize::MAX } else { level }
            };
            folders.push((depth(&self.local).min(depth(&self.remote)), id, field));
        }
        folders.sort_unstable();
        for (_, id, field) in folders {
            if forced.contains_key(id) {
                continue;
            }
            let side = conflict(id, field)
                .deletion_on(!self.remote.nodes.contains_key(id))
                .decide(
                    self.choices,
                    format!(
                        "subtree / {}",
                        sides(self.local.nodes.get(id), self.remote.nodes.get(id))
                    ),
                )?;
            self.local.subtree(id, side, &mut forced);
            self.remote.subtree(id, side, &mut forced);
        }
        for id in ids {
            if let Some(&side) = forced.get(id) {
                if let Some(&n) = self.side(side).nodes.get(id) {
                    plan.insert(id, n.into());
                }
                continue;
            }
            let (old, l, r) = (
                self.base.nodes.get(id),
                self.local.nodes.get(id),
                self.remote.nodes.get(id),
            );
            let select = |field| {
                conflict(id, field)
                    .deletion_on(r.is_none())
                    .decide(self.choices, sides(l, r))
            };
            let node = match (old, l, r) {
                (None, Some(a), Some(b)) if a != b => {
                    if select("new item")? {
                        (*b).into()
                    } else {
                        (*a).into()
                    }
                }
                (None, Some(item), _) | (None, _, Some(item)) => (*item).into(),
                (Some(b), Some(item), None) | (Some(b), None, Some(item)) => {
                    if item == b && !self.side(l.is_none()).reordered.contains(id) {
                        continue;
                    }
                    if select("delete/edit")? != r.is_some() {
                        continue;
                    }
                    (*item).into()
                }
                (Some(b), Some(a), Some(c)) => {
                    // Moving a request can change its inherited base URL or credentials.
                    let paired = !b.folder
                        && a.parent != c.parent
                        && ["url", "method", "auth", "headers", "query", "body"]
                            .iter()
                            .any(|&k| {
                                a.value[k] != c.value[k]
                                    && ((a.parent != b.parent && c.value[k] != b.value[k])
                                        || (c.parent != b.parent && a.value[k] != b.value[k]))
                            });
                    let move_with_data = paired
                        .then(|| select("move and request data"))
                        .transpose()?;
                    let parent = if let Some(remote) = move_with_data {
                        if remote { c.parent } else { a.parent }
                    } else {
                        match pick(&b.parent, &a.parent, &c.parent) {
                            Some(p) => *p,
                            None => {
                                if select("move")? {
                                    c.parent
                                } else {
                                    a.parent
                                }
                            }
                        }
                    };
                    Placement {
                        move_with_data,
                        parent,
                        folder: a.folder,
                        source: None,
                    }
                }
                (_, None, None) => continue,
            };
            plan.insert(id, node);
        }
        self.repair(&mut plan)?;
        Ok(plan)
    }

    fn repair(&self, plan: &mut Plan<'a>) -> Result<()> {
        // Individually valid moves can form a cycle or exceed the depth bound together.
        // Reapply parent links along the disputed chain only. Retain the field decisions.
        let mut applied = HashSet::new();
        loop {
            let mut issue = None;
            for (&id, n) in plan.iter() {
                let mut path = vec![id];
                let mut parent = n.parent;
                while parent != ROOT {
                    if let Some(at) = path.iter().position(|v| *v == parent) {
                        issue = Some(("folder cycle", path.split_off(at)));
                        break;
                    }
                    if path.len() >= 40 + usize::from(!n.folder) {
                        issue = Some(("folder depth", path));
                        break;
                    }
                    let Some(p) = plan.get(parent).filter(|p| p.folder) else {
                        issue = Some(("missing folder", path));
                        break;
                    };
                    path.push(parent);
                    parent = p.parent;
                }
                if issue.is_some() {
                    break;
                }
            }
            let Some((field, path)) = issue else {
                return Ok(());
            };
            let id = path[0];
            let affected = path
                .iter()
                .map(|id| short(id))
                .collect::<Vec<_>>()
                .join(" / ");
            let overlap = conflict(id, field);
            if !applied.insert(overlap.clone()) {
                return Err(conflict(id, "format"));
            }
            let side = overlap.decide(self.choices, format!("parent links {affected}"))?;
            let tree = self.side(side);
            for item in path {
                let mut current = item;
                while let Some(&node) = tree.nodes.get(current) {
                    plan.entry(current)
                        .and_modify(|p| {
                            if p.folder == node.folder {
                                p.parent = node.parent;
                            } else {
                                *p = node.into();
                            }
                        })
                        .or_insert_with(|| node.into());
                    current = node.parent;
                }
                if !tree.nodes.contains_key(item) && field == "missing folder" {
                    plan.remove(item);
                }
            }
        }
    }

    fn order(&self, plan: &Plan<'a>, key: Order<'a>) -> Result<Vec<&'a str>> {
        let selected = |tree: &Tree<'a>| {
            tree.order(key)
                .iter()
                .copied()
                .filter(|id| plan.get(id).is_some_and(|p| (p.parent, p.folder) == key))
                .collect::<Vec<_>>()
        };
        let left = selected(&self.local);
        let right = selected(&self.remote);
        if left == right {
            return Ok(left);
        }
        let l: HashSet<_> = left.iter().copied().collect();
        let r: HashSet<_> = right.iter().copied().collect();
        let shared = |ids: &[&'a str]| {
            ids.iter()
                .copied()
                .filter(|id| l.contains(id) && r.contains(id))
                .collect::<Vec<_>>()
        };
        let base = shared(self.base.order(key));
        let a = shared(&left);
        let b = shared(&right);
        let (parent, folders) = key;
        let use_remote = if let Some(source) = plan.get(parent).and_then(|p| p.source) {
            self.remote
                .nodes
                .get(parent)
                .is_some_and(|n| std::ptr::eq(n.value, source))
        } else if let Some(order) = pick(&base, &a, &b) {
            *order == b && a != b
        } else {
            let first = a
                .iter()
                .zip(&b)
                .position(|(a, b)| a != b)
                .unwrap_or_default();
            conflict(
                parent,
                if folders {
                    "folder order"
                } else {
                    "request order"
                },
            )
            .decide(
                self.choices,
                format!(
                    "position {} / local {} / remote {}",
                    first + 1,
                    short(a[first]),
                    short(b[first])
                ),
            )?
        };
        let (primary, other, common) = if use_remote {
            (right, left, r)
        } else {
            (left, right, l)
        };
        // Anchor additions unique to the other side at their next shared neighbour.
        let mut before: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut pending = Vec::new();
        for id in other {
            if common.contains(id) {
                if !pending.is_empty() {
                    before.insert(id, std::mem::take(&mut pending));
                }
            } else {
                pending.push(id);
            }
        }
        let mut order = Vec::new();
        for id in primary {
            if let Some(extra) = before.remove(id) {
                order.extend(extra);
            }
            order.push(id);
        }
        order.extend(pending);
        Ok(order)
    }

    fn build(
        &self,
        plan: &Plan<'a>,
        key: Order<'a>,
        used: &mut HashSet<&'a str>,
    ) -> Result<Vec<Value>> {
        let mut list = Vec::new();
        for id in self.order(plan, key)? {
            if !used.insert(id) {
                return Err(conflict(id, "format"));
            }
            let n = &plan[id];
            let mut value = match n.source {
                Some(source) if n.folder => serde_json::json!({"id":id,"name":source["name"]}),
                Some(source) => source.clone(),
                None => merge_item(
                    id,
                    self.base.nodes[id].value,
                    self.local.nodes[id].value,
                    self.remote.nodes[id].value,
                    self.choices,
                    n.move_with_data,
                )?,
            };
            if n.folder {
                value["requests"] = Value::Array(self.build(plan, (id, false), used)?);
                value["collections"] = Value::Array(self.build(plan, (id, true), used)?);
            }
            list.push(value);
        }
        Ok(list)
    }
}

pub(super) fn merge(
    choices: &Decisions,
    base: &[Value],
    local: &[Value],
    remote: &[Value],
) -> Result<Vec<Value>> {
    let base = Tree::index(base)?;
    let mut local = Tree::index(local)?;
    let mut remote = Tree::index(remote)?;
    local.track_reorders(&base);
    remote.track_reorders(&base);
    let merge = Merge {
        base,
        local,
        remote,
        choices,
    };
    let plan = merge.placements()?;
    let mut used = HashSet::new();
    let result = merge.build(&plan, (ROOT, true), &mut used)?;
    if used.len() != plan.len() {
        return Err(conflict(ROOT, "format"));
    }
    Ok(result)
}
