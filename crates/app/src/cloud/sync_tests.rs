use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const COLLECTION: &str = "/collections/c";

#[tokio::test]
async fn desktop_requires_an_unchanged_review_and_rechecks_local_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mirror.json");
    let manifest = r#"{"collection":"c"}"#;
    let cfg = Config::parse(manifest.as_bytes()).unwrap();
    let preview = online(Action::Preview(Choices::new())).unwrap();
    let c = collection("Shop");
    let fetch = || vec![get(COLLECTION, &c)];
    let plan = run(fetch(), &cfg, &preview, &path, false).await.unwrap();
    assert_eq!(plan.rows[0].change, Change::Download);
    assert!(plan.ready(false, false));
    let apply = |stamp, uploads| {
        online(Action::Apply {
            stamp,
            choices: Choices::new(),
            uploads,
            removals: false,
        })
        .unwrap()
    };
    let pull = apply(plan.stamp, false);
    let stale = vec![get(COLLECTION, &collection("Changed"))];
    assert_eq!(
        run(stale, &cfg, &pull, &path, false).await.unwrap_err(),
        CHANGED
    );
    assert!(!path.exists());
    run(fetch(), &cfg, &pull, &path, false).await.unwrap();
    let job = |action| Job {
        manifest: manifest.to_owned(),
        path: path.clone(),
        key: String::new(),
        action,
    };
    let Response::Editor { stamp, text } = desktop(job(Action::Edit)).await.unwrap() else {
        panic!()
    };
    let save_edit = |text| desktop(job(Action::Save { stamp, text }));
    assert!(
        save_edit(text.replace("\"_postman_id\": \"c\"", "\"_postman_id\": \"other\""))
            .await
            .is_err()
    );
    let lock = lock(&path).unwrap();
    assert!(save_edit(text.clone()).await.is_err());
    drop(lock);
    save_edit(text.replace("Shop", "Local")).await.unwrap();
    assert_eq!(save_edit(text).await.err(), Some(CHANGED));
    let plan = run(fetch(), &cfg, &preview, &path, false).await.unwrap();
    assert_eq!(plan.rows[0].change, Change::Upload);
    assert!(!plan.ready(false, false));
    let other = collection("Other");
    let conflict = || vec![get(COLLECTION, &other)];
    let plan = run(conflict(), &cfg, &preview, &path, false).await.unwrap();
    assert!(!plan.ready(true, true));
    let watch = online(Action::Watch { uploads: true }).unwrap();
    assert!(!watch.deletions);
    assert_eq!(
        run(conflict(), &cfg, &watch, &path, false)
            .await
            .unwrap_err(),
        merge::CONFLICT
    );
    let choices = Choices::from([("collection".to_owned(), Side::Local)]);
    let review = online(Action::Preview(choices.clone())).unwrap();
    let plan = run(conflict(), &cfg, &review, &path, false).await.unwrap();
    assert!(plan.ready(true, false));
    let opts = online(Action::Apply {
        stamp: plan.stamp,
        choices,
        uploads: true,
        removals: false,
    })
    .unwrap();
    let local = collection("Local");
    let calls = vec![
        get(COLLECTION, &other),
        get(COLLECTION, &other),
        put(COLLECTION, &local),
        get(COLLECTION, &local),
    ];
    run(calls, &cfg, &opts, &path, false).await.unwrap();
    assert!(run(fetch(), &cfg, &pull, &path, false).await.is_err());
}

const ENV: &str = "/environments/e";
const GLOBALS: &str = "/workspaces/w/global-variables";
const PACKAGE: &str = "/packages/p";
fn collection(name: &str) -> Value {
    json!({"collection":{"info":{"name":name,"_postman_id":"c"},"item":[{"id":"a","name":"read","request":{"method":"GET","url":"{{base_url}}/one"}}]}})
}

struct Call(&'static str, &'static str, Value, Value);
fn get(path: &'static str, body: &Value) -> Call {
    Call("GET", path, Value::Null, body.clone())
}
fn put(path: &'static str, body: &Value) -> Call {
    Call("PUT", path, body.clone(), json!({"ok":true}))
}

async fn serve(calls: Vec<Call>, cfg: &Config, opts: &Options, path: &Path) -> Result<()> {
    run(calls, cfg, opts, path, true).await.map(|_| ())
}

async fn run(
    calls: Vec<Call>,
    cfg: &Config,
    opts: &Options,
    path: &Path,
    cli: bool,
) -> Result<Review> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for Call(method, route, body, reply) in calls {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut input = Vec::new();
            while !input.ends_with(b"\r\n\r\n") {
                input.push(client.read_u8().await.unwrap());
                assert!(input.len() < 8192);
            }
            let request = String::from_utf8(input).unwrap();
            assert!(
                request.starts_with(&format!("{method} {route} HTTP/")),
                "{request}"
            );
            let headers = request.to_ascii_lowercase();
            assert!(headers.contains("x-api-key: fixture-token\r\n"));
            if method != "GET" {
                assert!(headers.contains("if-match: \"v1\""));
                if method == "PATCH" {
                    assert!(headers.contains("application/merge-patch+json"));
                }
                let n: usize = headers
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut bytes = vec![0; n];
                client.read_exact(&mut bytes).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), body);
            }
            let reply = reply.to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
            client.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let api = Api::new(&base, "fixture-token")?;
    let outcome = if cli {
        reconcile(&api, cfg, opts, path)
            .await
            .map(|_| Review::default())
    } else {
        sync(&api, cfg, opts, path).await
    };
    tokio::time::timeout(Duration::from_secs(3), server)
        .await
        .unwrap()
        .unwrap();
    outcome
}

#[tokio::test]
async fn previews_pulls_merges_pushes_and_confirms_all_resource_types() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mirror.json");
    let cfg = Config::parse(
        br#"{"collection":"c","environment":"e","globals":"w","packages":{"@team/mod":"p"}}"#,
    )
    .unwrap();
    let c = collection("Shop");
    let env = json!({"name":"Dev","values":[{"key":"tier","value":"1","enabled":true}]});
    let g = json!({"values":[{"key":"retry","value":2}]});
    let p = json!({"id":"p","description":"Example","script":"exports.x=1"});
    let initial = || {
        vec![
            get(COLLECTION, &c),
            get(
                ENV,
                &json!({"environment":{"id":"e","name":"Dev","values":env["values"]}}),
            ),
            get(GLOBALS, &g),
            get(PACKAGE, &p),
        ]
    };
    serve(initial(), &cfg, &Options::default(), &path)
        .await
        .unwrap();
    assert!(!path.exists());
    let apply = Options {
        apply: true,
        ..Default::default()
    };
    serve(initial(), &cfg, &apply, &path).await.unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("fixture-token"));
    assert!(local(&path, false).is_err());
    let original = read(&path).unwrap().unwrap();
    let mut edit = original.clone();
    edit.resources.get_mut("collection").unwrap()["info"]["name"] = json!("Orders");
    edit.resources.get_mut("environment").unwrap()["values"][0]["value"] = json!("2");
    edit.resources.get_mut("globals").unwrap()["values"][0]["value"] = json!(3);
    edit.resources.get_mut("@team/mod").unwrap()["script"] = json!("exports.x=2");
    save(&path, Some(&original), &edit).unwrap();
    assert!(
        serve(initial(), &cfg, &apply, &path)
            .await
            .unwrap_err()
            .contains("--allow-writes")
    );
    let mut remote = c.clone();
    remote["collection"]["item"][0]["name"] = json!("remote");
    let mut merged = remote.clone();
    merged["collection"]["info"]["name"] = json!("Orders");
    let env_next = json!({"environment":edit.resources["environment"]});
    let mut after = env_next.clone();
    after["environment"]["id"] = json!("e");
    let global_next = &edit.resources["globals"];
    let mut package_next = p.clone();
    package_next["script"] = json!("exports.x=2");
    let mut calls = initial();
    calls[0] = get(COLLECTION, &remote);
    calls.extend([
        get(COLLECTION, &remote),
        put(COLLECTION, &merged),
        get(COLLECTION, &merged),
        get(
            ENV,
            &json!({"environment":{"id":"e","name":"Dev","values":env["values"]}}),
        ),
        put(ENV, &env_next),
        get(ENV, &after),
        get(GLOBALS, &g),
        put(GLOBALS, global_next),
        get(GLOBALS, global_next),
        get(PACKAGE, &p),
        Call(
            "PATCH",
            PACKAGE,
            json!({"script":"exports.x=2"}),
            package_next.clone(),
        ),
        get(PACKAGE, &package_next),
    ]);
    let push = Options {
        writes: true,
        ..apply
    };
    serve(calls, &cfg, &push, &path).await.unwrap();
    let synced = local(&path, true).unwrap();
    assert_eq!(synced.environment["tier"], "2");
    assert_eq!(synced.globals["retry"], "3");
    assert_eq!(synced.packages["@team/mod"], "exports.x=2");
    assert_eq!(
        serde_json::from_slice::<Value>(&synced.collection).unwrap(),
        merged["collection"]
    );
    serve(
        vec![
            get(COLLECTION, &merged),
            get(ENV, &after),
            get(GLOBALS, global_next),
            get(PACKAGE, &package_next),
        ],
        &cfg,
        &push,
        &path,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn stops_on_conflicts_removals_races_and_unconfirmed_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mirror.json");
    let cfg = Config::parse(br#"{"collection":"c"}"#).unwrap();
    let opts = Options {
        writes: true,
        apply: true,
        ..Default::default()
    };
    let c = collection("base");
    serve(vec![get(COLLECTION, &c)], &cfg, &opts, &path)
        .await
        .unwrap();
    let baseline = read(&path).unwrap().unwrap();
    let mut doc = baseline.clone();
    let local = collection("mine");
    doc.resources
        .insert("collection".into(), local["collection"].clone());
    save(&path, Some(&baseline), &doc).unwrap();
    let remote = collection("theirs");
    assert_eq!(
        serve(vec![get(COLLECTION, &remote)], &cfg, &opts, &path).await,
        Err(merge::CONFLICT)
    );
    assert_eq!(
        serve(
            vec![get(COLLECTION, &c), get(COLLECTION, &remote)],
            &cfg,
            &opts,
            &path
        )
        .await,
        Err(CHANGED)
    );
    assert!(
        serve(
            vec![
                get(COLLECTION, &c),
                get(COLLECTION, &c),
                put(COLLECTION, &local),
                get(COLLECTION, &c)
            ],
            &cfg,
            &opts,
            &path
        )
        .await
        .unwrap_err()
        .contains("different content")
    );
    assert!(read(&sibling(&path, ".base")).unwrap() == Some(baseline));
    let mut empty = doc.clone();
    empty.resources.get_mut("collection").unwrap()["item"] = json!([]);
    save(&path, Some(&doc), &empty).unwrap();
    assert!(
        serve(vec![get(COLLECTION, &c)], &cfg, &opts, &path)
            .await
            .unwrap_err()
            .contains("--allow-deletions")
    );
    save(&path, Some(&empty), &doc).unwrap();
    let prefer = Options {
        choice: Choice::Remote,
        ..opts
    };
    serve(vec![get(COLLECTION, &remote)], &cfg, &prefer, &path)
        .await
        .unwrap();
    assert_eq!(
        read(&path).unwrap().unwrap().resources["collection"]["info"]["name"],
        "theirs"
    );
}

#[tokio::test]
async fn resolves_two_conflicts_independently_before_writing_either_resource() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mirror.json");
    let cfg = Config::parse(br#"{"collection":"c","globals":"w"}"#).unwrap();
    let options = |line: &str| Options::parse(line.split_whitespace().map(str::to_owned)).unwrap();
    let global = |n: u32| json!({"values":[{"key":"tier","value":n}]});
    let upload = collection("mine");
    let cloud = collection("theirs");
    let apply = options("--apply");
    serve(
        vec![
            get(COLLECTION, &collection("original")),
            get(GLOBALS, &global(0)),
        ],
        &cfg,
        &apply,
        &path,
    )
    .await
    .unwrap();
    let base = read(&path).unwrap().unwrap();
    let mut local = base.clone();
    local
        .resources
        .insert("collection".into(), upload["collection"].clone());
    local.resources.insert("globals".into(), global(1));
    save(&path, Some(&base), &local).unwrap();

    let preview = || vec![get(COLLECTION, &cloud), get(GLOBALS, &global(2))];
    let partial = options("--apply --allow-writes --resolve collection=local");
    assert_eq!(
        serve(preview(), &cfg, &partial, &path).await,
        Err(merge::CONFLICT)
    );
    assert!(read(&path).unwrap() == Some(local));
    assert!(read(&sibling(&path, ".base")).unwrap() == Some(base));
    let unknown = options("--apply --resolve environment=local");
    assert!(
        serve(vec![], &cfg, &unknown, &path)
            .await
            .unwrap_err()
            .contains("Unknown")
    );

    let both =
        options("--apply --allow-writes --resolve collection=local --resolve globals=remote");
    let mut calls = preview();
    calls.extend([
        get(COLLECTION, &cloud),
        put(COLLECTION, &upload),
        get(COLLECTION, &upload),
    ]);
    serve(calls, &cfg, &both, &path).await.unwrap();
    let result = read(&path).unwrap().unwrap();
    assert_eq!(result.resources["collection"], upload["collection"]);
    assert_eq!(result.resources["globals"], global(2));
    assert!(read(&sibling(&path, ".base")).unwrap() == Some(result));
}

#[test]
fn rejects_unsafe_watch_options_and_masked_secrets() {
    for s in [
        "--watch 60",
        "--apply --watch 0",
        "--allow-deletions",
        "--apply --watch 30 --resolve remote",
        "--apply --watch 30 --resolve collection=local",
        "--resolve collection=local --resolve collection=remote",
        "--resolve globals=remote --resolve local",
        "--resolve local --resolve globals=remote",
        "--resolve =local",
    ] {
        assert!(Options::parse(s.split_whitespace().map(str::to_owned)).is_err());
    }
    let cfg = Config::parse(br#"{"collection":"c","globals":"w"}"#).unwrap();
    let r = resources(&cfg).unwrap();
    assert!(
        r[1].payload(
            &json!({"values":[{"key":"token","type":"secret","value":"*****"}]}),
            &Value::Null
        )
        .is_err()
    );
}
