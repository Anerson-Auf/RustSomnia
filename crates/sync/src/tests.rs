use super::*;
mod structure;
use insomnia_domain::{Body, Collection, Headers, Request, SomniaMethod};
use std::process::Stdio;
use uuid::Uuid;

fn sample(value: &str) -> Vec<Collection> {
    let mut group = Collection::new("Store");
    group.requests.push(Request {
        name: "Get".into(),
        url: value.into(),
        id: Uuid::new_v4(),
        method: SomniaMethod::Get,
        headers: Headers { entries: vec![] },
        query: vec![],
        auth: None,
        body: None,
    });
    vec![group]
}
fn remote() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut command = std::process::Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    assert!(
        command
            .current_dir(dir.path())
            .args(["init", "--bare", "--template="])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    dir
}

async fn client(config: &Config) -> Repo {
    let mut repo = Repo::new(config).await.unwrap();
    repo.identity = Some(("Fixture".into(), "fixture@example.test".into()));
    repo
}

#[tokio::test]
async fn two_replicas_sync_reject_stale_writes_and_resolve_conflicts() {
    let dir = remote();
    let path = dir.path().to_str().unwrap();
    let key = generate().unwrap();
    let config = Config::new(path, "team", &key).unwrap();
    let a = client(&config).await;
    let b = client(&config).await;
    let mut tree = sample("https://example.test/fixture-value");
    let Outcome::Pushed(first) = exchange(&a, &config, tree.clone(), None, None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let (_, bytes) = b.fetch(&config, &first.head, None).await.unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("fixture-value"));
    let wrong = Config::new(path, "team", &generate().unwrap()).unwrap();
    assert!(exchange(&b, &wrong, vec![], None, None).await.is_err());
    let Outcome::Incoming {
        mark, mut groups, ..
    } = exchange(&b, &config, vec![], None, None).await.unwrap()
    else {
        panic!()
    };
    assert!(first == mark);
    assert_eq!(groups[0].requests[0].id, tree[0].requests[0].id);
    assert!(matches!(
        exchange(&a, &config, tree.clone(), Some(first.clone()), None)
            .await
            .unwrap(),
        Outcome::Current(_)
    ));
    tree[0].name = "Primary".into();
    let Outcome::Pushed(second) = exchange(&a, &config, tree.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_ne!(first.head, second.head);
    assert!(
        b.publish(&config, Some(&first.head), b"stale")
            .await
            .is_err()
    );
    assert_eq!(b.head(&config).await.unwrap().unwrap(), second.head);
    groups[0].name = "Other".into();
    let Outcome::Conflict(observed) =
        exchange(&b, &config, groups.clone(), Some(first.clone()), None)
            .await
            .unwrap()
    else {
        panic!()
    };
    groups[0].name = "Late edit".into();
    let Outcome::Conflict(latest) = exchange(
        &b,
        &config,
        groups.clone(),
        Some(first.clone()),
        Some(Choice::Remote(observed)),
    )
    .await
    .unwrap() else {
        panic!()
    };
    let Outcome::Pushed(third) = exchange(
        &b,
        &config,
        groups,
        Some(first),
        Some(Choice::Local(latest)),
    )
    .await
    .unwrap() else {
        panic!()
    };
    let Outcome::Incoming { groups, mark, .. } = exchange(&a, &config, tree, Some(second), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(groups[0].name, "Late edit");
    assert!(third == mark);
}

#[tokio::test]
async fn separate_changes_reach_both_clients_from_the_authenticated_common_parent() {
    let dir = remote();
    let config = Config::new(dir.path().to_str().unwrap(), "team", &generate().unwrap()).unwrap();
    let a = client(&config).await;
    let b = client(&config).await;
    let mut local = sample("https://example.test/one");
    local[0].requests.push(
        sample("https://example.test/two")
            .remove(0)
            .requests
            .remove(0),
    );
    let Outcome::Pushed(first) = exchange(&a, &config, local.clone(), None, None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let mut remote = local.clone();
    remote[0].requests[0].name = "New label".into();
    local[0].requests[1].url.push_str("/edit");
    let Outcome::Pushed(second) = exchange(&a, &config, remote.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let mut invalid = first.clone();
    invalid.digest = "invalid".into();
    assert!(
        exchange(&b, &config, local.clone(), Some(invalid), None)
            .await
            .is_err()
    );
    let Outcome::Incoming { groups, mark, .. } = exchange(&b, &config, local, Some(first), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(groups[0].requests[0].name, "New label");
    assert!(groups[0].requests[1].url.ends_with("/edit"));
    let Outcome::Incoming {
        groups: reloaded,
        mark: confirmed,
        ..
    } = exchange(&a, &config, remote, Some(second), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(mark == confirmed);
    assert_eq!(encode(&groups).unwrap(), encode(&reloaded).unwrap());
}

#[test]
fn same_name_distinct_ids_field_conflicts_and_unsafe_combinations() {
    use crate::merge::combine;
    let base = sample("https://example.test");
    let mut a = base.clone();
    let mut b = base.clone();
    a[0].requests[0].name = "First".into();
    b[0].requests[0].body = Some(Body::Raw("private".into()));
    assert_eq!(
        combine(&Default::default(), &base, &a, &b).unwrap()[0].requests[0].name,
        "First"
    );
    a[0].requests[0].url = "https://other.example.test".into();
    assert_eq!(
        combine(&Default::default(), &base, &a, &b)
            .unwrap_err()
            .field,
        "destination"
    );
    a[0].requests.clear();
    assert_eq!(
        combine(&Default::default(), &base, &a, &b)
            .unwrap_err()
            .field,
        "delete/edit"
    );
    let mut a = base.clone();
    let mut b = base.clone();
    for tree in [&mut a, &mut b] {
        tree[0]
            .requests
            .push(sample("https://example.test").remove(0).requests.remove(0));
    }
    let merged = combine(&Default::default(), &base, &a, &b).unwrap();
    assert_eq!(merged[0].requests.len(), 3);
    assert_ne!(merged[0].requests[1].id, merged[0].requests[2].id);
}

#[tokio::test]
async fn choose_fields_without_discarding_the_other_replica_changes() {
    let dir = remote();
    let config = Config::new(dir.path().to_str().unwrap(), "team", &generate().unwrap()).unwrap();
    let a = client(&config).await;
    let b = client(&config).await;
    let base = sample("https://example.test/one");
    let Outcome::Pushed(first) = exchange(&a, &config, base.clone(), None, None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let mut left = base.clone();
    let mut right = base;
    left[0].name = "Keep local folder".into();
    left[0].requests[0].name = "Local".into();
    left[0].requests[0].body = Some(Body::Raw("private-left".into()));
    right[0].requests[0].method = SomniaMethod::Post;
    right[0].requests[0].name = "Remote".into();
    right[0].requests[0].body = Some(Body::Raw("private-right".into()));
    let Outcome::Pushed(second) = exchange(&a, &config, right.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    let Outcome::Conflict(name) = exchange(&b, &config, left.clone(), Some(first.clone()), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(name.field_choice() && name.detail.ends_with(" name"));
    let Outcome::Conflict(body) = exchange(
        &b,
        &config,
        left.clone(),
        Some(first.clone()),
        Some(Choice::Local(name)),
    )
    .await
    .unwrap() else {
        panic!()
    };
    assert!(
        body.field_choice() && body.detail.ends_with(" body") && !body.detail.contains("private")
    );
    assert_eq!(b.head(&config).await.unwrap().unwrap(), second.head);
    let Outcome::Incoming { groups, mark, .. } =
        exchange(&b, &config, left, Some(first), Some(Choice::Remote(body)))
            .await
            .unwrap()
    else {
        panic!()
    };
    assert_eq!(groups[0].name, "Keep local folder");
    assert_eq!(groups[0].requests[0].name, "Local");
    assert!(matches!(groups[0].requests[0].method, SomniaMethod::Post));
    assert!(matches!(&groups[0].requests[0].body,Some(Body::Raw(v)) if v=="private-right"));
    let Outcome::Incoming {
        groups: sync,
        mark: confirmed,
        ..
    } = exchange(&a, &config, right, Some(second), None)
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(mark == confirmed);
    assert_eq!(encode(&groups).unwrap(), encode(&sync).unwrap());
}

#[test]
fn keep_endpoint_and_sensitive_fields_together() {
    let base = sample("https://example.test");
    let mut left = base.clone();
    let mut right = base.clone();
    left[0].requests[0].url = "https://other.invalid".into();
    right[0].requests[0].name = "Remote".into();
    right[0].requests[0].body = Some(Body::Raw("private".into()));
    let mut decisions = crate::merge::Decisions::new();
    let overlap = crate::merge::combine(&decisions, &base, &left, &right).unwrap_err();
    assert_eq!(overlap.field, "destination");
    decisions.insert(overlap, false);
    let merged = crate::merge::combine(&decisions, &base, &left, &right).unwrap();
    assert_eq!(merged[0].requests[0].name, "Remote");
    assert!(merged[0].requests[0].body.is_none());
}

#[test]
fn rejects_commands_files_wrong_branch_and_modified_payload() {
    let dir = remote();
    let path = dir.path().to_str().unwrap();
    let key = generate().unwrap();
    for invalid in [
        "-c",
        "file:///tmp/x",
        "ssh://example.test/x",
        "https://u:p@example.test/x",
        "https://example.test/x?token=oops",
        "ext::demo",
    ] {
        assert!(Config::new(invalid, "abc", &key).is_err());
    }
    assert!(Config::new(path, "../main", &key).is_err());
    let config = Config::new(path, "first", &key).unwrap();
    let mut groups = sample("{{url}}");
    let mut sealed = config.seal("", encode(&groups).unwrap()).unwrap();
    assert!(
        Config::new(path, "second", &key)
            .unwrap()
            .open("", &sealed)
            .is_err()
    );
    assert!(config.open("other", &sealed).is_err());
    *sealed.last_mut().unwrap() ^= 1;
    assert!(config.open("", &sealed).is_err());
    groups[0].requests[0].body = Some(Body::Binary("fixture.bin".into()));
    assert!(encode(&groups).is_err());
}
