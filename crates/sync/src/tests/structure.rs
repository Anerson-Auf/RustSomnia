use super::*;
use crate::merge::{Decisions, combine};

fn item(label: &str) -> Request {
    Request {
        name: label.into(),
        url: "https://example.test/".into(),
        ..Default::default()
    }
}
fn groups() -> Vec<Collection> {
    let mut groups = vec![
        Collection::new("one"),
        Collection::new("two"),
        Collection::new("three"),
    ];
    groups[0].requests = ["a", "b", "c"].map(item).to_vec();
    groups
}
fn names(folder: &Collection) -> Vec<&str> {
    folder.requests.iter().map(|r| r.name.as_str()).collect()
}
fn decide(
    base: &[Collection],
    left: &[Collection],
    right: &[Collection],
    field: &str,
    remote: bool,
) -> Vec<Collection> {
    let mut d = Decisions::new();
    let overlap = combine(&d, base, left, right).unwrap_err();
    assert_eq!(overlap.field, field);
    assert!(overlap.can_select() && overlap.structural());
    assert!(!overlap.description().contains("private"));
    d.insert(overlap, remote);
    let merged = combine(&d, base, left, right).unwrap();
    encode(&merged).unwrap();
    merged
}

#[test]
fn a_moved_request_requires_review_before_inheriting_other_credentials() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    let mut req = l[0].requests.remove(0);
    req.name = "independent".into();
    l[1].requests.push(req);
    r[0].requests[0].auth = Some(insomnia_domain::Auth::Bearer {
        token: "private".into(),
    });
    let keep = decide(&base, &l, &r, "move and request data", false);
    assert!(keep[1].requests[0].auth.is_none());
    let other = decide(&base, &l, &r, "move and request data", true);
    assert!(other[0].requests[0].auth.is_some());
    assert_eq!(other[0].requests[0].name, "independent");
}

#[test]
fn moving_an_item_does_not_discard_concurrent_edits() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    let item = l[0].requests.remove(1);
    l[1].requests.push(item);
    r[0].requests[1].name = "renamed".into();
    r[2].name = "elsewhere".into();
    let out = combine(&Decisions::new(), &base, &l, &r).unwrap();
    assert_eq!(names(&out[0]), ["a", "c"]);
    assert_eq!(names(&out[1]), ["renamed"]);
    assert_eq!(out[2].name, "elsewhere");
    let row = r[0].requests.remove(1);
    r[2].requests.push(row);
    for side in [true, false] {
        let out = decide(&base, &l, &r, "move", side);
        assert_eq!(names(&out[if side { 2 } else { 1 }]), ["renamed"]);
        assert_eq!(out.iter().map(|c| c.requests.len()).sum::<usize>(), 3);
    }
}

#[test]
fn deleting_a_folder_selects_its_whole_subtree_but_keeps_other_folders() {
    let mut base = groups();
    base[0].collections = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    l.remove(0);
    l[0].name = "survives".into();
    r[0].collections[0].requests[1].body = Some(Body::Raw("private".into()));
    r[0].collections[1].requests.push(item("added"));
    r[2].requests.push(item("independent"));
    let deleted = decide(&base, &l, &r, "delete/edit", false);
    assert_eq!(deleted.len(), 2);
    assert_eq!(deleted[0].name, "survives");
    assert_eq!(names(&deleted[1]), ["independent"]);
    let kept = decide(&base, &l, &r, "delete/edit", true);
    assert_eq!(encode(&kept[..1]).unwrap(), encode(&r[..1]).unwrap());
    assert_eq!(kept[1].name, "survives");
}

#[test]
fn additions_keep_their_anchors_when_order_is_chosen() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    l[0].requests.swap(0, 1);
    r[0].requests.swap(1, 2);
    l[0].requests.insert(1, item("new left"));
    r[0].requests.insert(1, item("new right"));
    let left = decide(&base, &l, &r, "request order", false);
    assert_eq!(names(&left[0]), ["b", "new left", "a", "new right", "c"]);
    let right = decide(&base, &l, &r, "request order", true);
    assert_eq!(names(&right[0]), ["new left", "a", "new right", "c", "b"]);
    let mut l = base.clone();
    let mut r = base.clone();
    l.swap(0, 1);
    r.swap(1, 2);
    let chosen = decide(&base, &l, &r, "folder order", true);
    assert_eq!(encode(&chosen).unwrap(), encode(&r).unwrap());
}

#[test]
fn same_id_additions_and_delete_against_reorder_are_explicit() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    let row = item("local");
    r[0].requests.push(Request {
        name: "private".into(),
        ..row.clone()
    });
    l[0].requests.push(row);
    assert_eq!(
        names(&decide(&base, &l, &r, "new item", true)[0]),
        ["a", "b", "c", "private"]
    );
    let mut l = base.clone();
    let mut r = base.clone();
    l[0].requests.remove(0);
    r[0].requests.swap(0, 2);
    assert_eq!(
        names(&decide(&base, &l, &r, "delete/edit", true)[0]),
        ["c", "b", "a"]
    );
    assert_eq!(
        names(&decide(&base, &l, &r, "delete/edit", false)[0]),
        ["c", "b"]
    );
}

#[test]
fn opposing_folder_moves_cannot_make_a_cycle_or_lose_the_children() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    let first = l.remove(0);
    l[0].collections.push(first);
    let second = r.remove(1);
    r[0].collections.push(second);
    r[0].requests[0].name = "renamed".into();
    l[1].name = "outside".into();
    for remote in [false, true] {
        let out = decide(&base, &l, &r, "folder cycle", remote);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].name, "outside");
        let a = if remote {
            &out[0]
        } else {
            &out[0].collections[0]
        };
        assert_eq!(names(a), ["renamed", "b", "c"]);
        assert_eq!(out[0].id, base[usize::from(!remote)].id);
    }
}

#[test]
fn placing_a_folder_under_another_preserves_its_incoming_request_order() {
    let base = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    let first = l.remove(0);
    l[0].collections.push(first);
    r[0].requests.swap(1, 2);
    let out = combine(&Decisions::default(), &base, &l, &r).unwrap();
    assert_eq!(names(&out[0].collections[0]), ["a", "c", "b"]);
}

#[test]
fn separate_additions_and_deletions_across_many_folders_preserve_identity() {
    let base = (0..100)
        .map(|_| {
            let mut f = Collection::new("same");
            f.requests = (0..98).map(|_| item("same")).collect();
            f
        })
        .collect::<Vec<_>>();
    let mut left = base.clone();
    let mut right = base.clone();
    for (a, b) in left.iter_mut().zip(&mut right) {
        a.requests.remove(0);
        b.requests.remove(97);
        a.requests.insert(10, item("left"));
        b.requests.insert(40, item("right"));
    }
    let out = combine(&Decisions::new(), &base, &left, &right).unwrap();
    encode(&out).unwrap();
    assert_eq!(out.len(), 100);
    for (i, f) in out.iter().enumerate() {
        assert_eq!(f.requests.len(), 98);
        assert!(f.requests.iter().any(|r| r.id == left[i].requests[10].id));
        assert!(f.requests.iter().any(|r| r.id == right[i].requests[40].id));
        assert!(
            f.requests
                .iter()
                .all(|r| r.id != base[i].requests[0].id && r.id != base[i].requests[97].id)
        );
    }
}

#[test]
fn an_order_choice_does_not_resolve_an_unrelated_list_in_the_same_folder() {
    let mut base = groups();
    base[0].collections = groups();
    let mut l = base.clone();
    let mut r = base.clone();
    l[0].requests.swap(0, 1);
    r[0].requests.swap(0, 2);
    l[0].collections.swap(0, 1);
    r[0].collections.swap(0, 2);
    let mut d = Decisions::new();
    let first = combine(&d, &base, &l, &r).unwrap_err();
    assert_eq!(first.field, "request order");
    d.insert(first, false);
    let second = combine(&d, &base, &l, &r).unwrap_err();
    assert_eq!(second.field, "folder order");
    d.insert(second, true);
    let out = combine(&d, &base, &l, &r).unwrap();
    assert_eq!(names(&out[0]), names(&l[0]));
    assert_eq!(out[0].collections[0].id, r[0].collections[0].id);
}

#[tokio::test]
async fn resolve_structure_and_fields_against_one_verified_remote_revision() {
    let dir = remote();
    let config = Config::new(dir.path().to_str().unwrap(), "team", &generate().unwrap()).unwrap();
    let a = client(&config).await;
    let b = client(&config).await;
    let base = groups();
    let Outcome::Pushed(first) = exchange(&a, &config, base.clone(), None, None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let mut left = base.clone();
    let mut right = base;
    left[0].requests.remove(0);
    left[0].requests[0].name = "local b".into();
    left[1].name = "local folder".into();
    right[0].requests[0].body = Some(Body::Raw("private".into()));
    right[0].requests[1].name = "remote b".into();
    right[2].name = "remote folder".into();
    let Outcome::Pushed(head) = exchange(&a, &config, right.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let Outcome::Conflict(del) = exchange(&b, &config, left.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(
        del.structural_choice()
            && del.deletes_item(false)
            && !del.deletes_item(true)
            && del.detail.contains("local deleted")
            && !del.detail.contains("private")
    );
    let Outcome::Conflict(edit) = exchange(
        &b,
        &config,
        left.clone(),
        Some(first.clone()),
        Some(Choice::Remote(del)),
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!(edit.decision_count(), 1);
    assert!(edit.detail.ends_with(" name"));
    let mut changed = left.clone();
    changed[1].name = "changed during review".into();
    let Outcome::Conflict(stale) = exchange(
        &b,
        &config,
        changed,
        Some(first.clone()),
        Some(Choice::Local(edit.clone())),
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!(stale.decision_count(), 0);
    assert!(stale.structural_choice());
    assert_eq!(b.head(&config).await.unwrap().unwrap(), head.head);
    let Outcome::Incoming { mark, groups, .. } =
        exchange(&b, &config, left, Some(first), Some(Choice::Local(edit)))
            .await
            .unwrap()
    else {
        panic!()
    };
    assert_eq!(names(&groups[0]), ["a", "local b", "c"]);
    assert!(matches!(&groups[0].requests[0].body,Some(Body::Raw(s)) if s=="private"));
    assert_eq!(groups[1].name, "local folder");
    assert_eq!(groups[2].name, "remote folder");
    let Outcome::Incoming {
        mark: other,
        groups: confirmed,
        ..
    } = exchange(&a, &config, right, Some(head), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(mark == other);
    assert_eq!(encode(&groups).unwrap(), encode(&confirmed).unwrap());
}
