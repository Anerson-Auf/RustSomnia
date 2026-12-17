use super::*;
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
