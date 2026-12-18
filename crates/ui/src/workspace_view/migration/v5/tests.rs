use super::super::parse;
use super::*;

#[test]
fn export_preserves_names_that_look_like_yaml_values() {
    use crate::workspace_view::portable::encode_v5;
    let mut group = Collection::new("001");
    let mut request = transfer::blank();
    request.name = "true".into();
    request.url = "https://example.test/items".into();
    group.requests.push(request);
    let bytes = encode_v5(Uuid::new_v4(), &[group], true, None).unwrap().0;
    let imported = parse(&bytes).unwrap();
    let folder = &imported.workspace.collections[0].collections[0];
    assert_eq!(folder.name, "001");
    assert_eq!(folder.requests[0].name, "true");
}

#[test]
fn export_round_trip_redacts_literals_and_maintains_stable_ids() {
    use crate::workspace_view::portable::encode_v5;
    let id = Uuid::new_v4();
    let mut group = Collection::new("Private Folder");
    let mut child = Collection::new("Items");
    let mut r = transfer::blank();
    r.method = SomniaMethod::Post;
    r.name = "Private Request".into();
    r.url = "https://private.example/items?key=hidden".into();
    r.auth = Some(Auth::ApiKey {
        key: "secret-name".into(),
        value: "secret-value".into(),
        location: ApiKeyLocation::Query,
    });
    r.body = Some(Body::Json(r#"{"token":"private"}"#.into()));
    r.headers.entries.push(Header {
        name: "Authorization".into(),
        value: "Bearer hidden".into(),
        enabled: false,
    });
    r.query.push(QueryParam {
        name: "sensitive".into(),
        value: "{{filter}}".into(),
        enabled: true,
    });
    let key = r.id;
    let mut skipped = r.clone();
    skipped.id = Uuid::new_v4();
    skipped.body = Some(Body::Binary("private-file".into()));
    child.requests.push(r);
    child.requests.push(skipped);
    group.collections.push(child);
    let groups = [group];
    let (bytes, count, omitted) = encode_v5(id, &groups, false, None).unwrap();
    assert_eq!((count, omitted), (1, 1));
    let text = std::str::from_utf8(&bytes).unwrap();
    for word in [
        "private",
        "hidden",
        "sensitive",
        "secret-value",
        "secret-name",
    ] {
        assert!(!text.to_lowercase().contains(word))
    }
    let doc: Value = serde_saphyr::from_slice(&bytes).unwrap();
    assert_eq!(
        doc["collection"][0]["children"][0]["children"][0]["meta"]["id"],
        format!("req_{}", key.simple())
    );
    assert_eq!(doc["environments"]["data"]["filter"], "");
    assert_eq!(bytes, encode_v5(id, &groups, false, None).unwrap().0);
    let imported = parse(&bytes).unwrap();
    assert_eq!((imported.requests, imported.skipped), (1, 0));
    let request = &imported.workspace.collections[0].collections[0].collections[0].requests[0];
    assert!(matches!(
        request.auth,
        Some(Auth::ApiKey {
            location: ApiKeyLocation::Query,
            ..
        })
    ));
    assert!(matches!(request.body, Some(Body::Json(_))));
    assert_eq!(request.query[0].value, "{{filter}}");
    assert_ne!(key, request.id);
    let saved = serde_json::to_vec(&imported.v5_ids.unwrap()).unwrap();
    let links: portable::V5Ids = serde_json::from_slice(&saved).unwrap();
    let (again, _, _) = encode_v5(
        imported.workspace.id,
        &imported.workspace.collections,
        false,
        Some(std::sync::Arc::new(links)),
    )
    .unwrap();
    let reloaded: Value = serde_saphyr::from_slice(&again).unwrap();
    assert_eq!(doc["meta"], reloaded["meta"]);
    assert_eq!(
        doc["environments"]["meta"],
        reloaded["environments"]["meta"]
    );
    assert_eq!(
        doc["collection"][0]["meta"],
        reloaded["collection"][0]["meta"]
    );
    assert_eq!(
        doc["collection"][0]["children"][0]["children"][0]["meta"],
        reloaded["collection"][0]["children"][0]["children"][0]["meta"]
    );
    assert!(
        portable::V5Ids::source(&serde_json::json!({"meta":{"id":"req_private"}}), "req_")
            .is_none()
    );
    assert!(!request.headers.entries[0].enabled);
    let text = String::from_utf8(encode_v5(id, &groups, true, None).unwrap().0).unwrap();
    assert!(text.contains("Private Folder") && text.contains("Private Request"));
    assert!(!text.contains("private.example"));
}

const FILE: &str = r#"
type: collection.insomnia.rest/5.0
schema_version: "5.1"
name: Store
headers:
  - {name: X-Shop, value: global}
authentication:
  type: bearer
  token: "{{ _.token }}"
collection:
  - name: Orders
    environment:
      shop: west
    children:
      - name: Orders
        children:
          - name: Create
            meta: {id: req_one}
            method: POST
            url: "{{ _.base }}/{{ _.shop }}"
            headers:
              - {name: x-shop, value: custom}
            body:
              mimeType: application/json
              text: '{"shop":"{{ _.shop }}"}'
            parameters:
              - {name: count, value: 3, disabled: true}
            scripts:
              afterResponse: neverRun()
          - name: Create
            method: GET
            authentication: {type: none}
            url: "https://example.test/"
          - method: POST
            url: "https://example.test/"
            body:
              mimeType: multipart/form-data
              params:
                - {name: local, type: file, fileName: "/private"}
environments:
  name: Shared
  data: {base: "https://example.test", token: fixture}
  subEnvironments:
    - name: QA
      data: {base: "https://qa.example.test"}
"#;

#[test]
fn folders_repeated_names_private_variables_and_explicit_auth_opt_out() {
    let p = parse(FILE.as_bytes()).unwrap();
    assert_eq!(p.hooks.len(), 1);
    assert!(
        p.hooks
            .values()
            .next()
            .unwrap()
            .after
            .contains("neverRun()")
    );
    assert_eq!((p.requests, p.skipped), (2, 2));
    let ws = p.workspace;
    let group = &ws.collections[0].collections[0].collections[0];
    let a = &group.requests[0];
    let b = &group.requests[1];
    assert_ne!(a.id, b.id);
    assert_eq!(a.name, b.name);
    assert!(a.auth.is_some() && b.auth.is_none());
    assert_eq!(a.headers.entries.len(), 2);
    assert_eq!(a.headers.entries[0].value, "custom");
    assert_eq!(b.headers.entries[0].value, "global");
    assert!(!a.query[0].enabled);
    assert_eq!(a.query[0].value, "3");
    assert!(!a.url.contains("west"));
    assert!(matches!(&a.body,Some(Body::Json(body)) if !body.contains("west")));
    assert_eq!(ws.environments.len(), 2);
    let qa = &ws.environments[1];
    assert!(qa.variables.values().all(|v| v.secret));
    let ready = insomnia_application::request_preparation::RequestPreparation::prepare(a, Some(qa))
        .unwrap();
    assert_eq!(ready.url, "https://qa.example.test/west");
    assert!(matches!(ready.auth,Some(Auth::Bearer{token}) if token=="fixture"));
}

#[test]
fn imports_spec_collection_text_forms_and_excludes_unsupported_methods() {
    let p=parse(br#"{"type":"spec.insomnia.rest/5.0","collection":[
        {"method":"POST","url":"https://example.test","body":{"mimeType":"application/x-www-form-urlencoded","params":[{"name":"key","value":"1"}]}},
        {"method":"POST","url":"https://example.test","body":{"mimeType":"multipart/form-data","params":[{"name":"key","value":"2"}]}},
        {"url":"https://example.test","method":"GET","authentication":{"type":"custom"}},
        {"url":"wss://example.test","method":"WEBSOCKET"}
    ]}"#).unwrap();
    let rows = &p.workspace.collections[0].requests;
    assert_eq!((p.requests, p.skipped), (2, 2));
    assert!(matches!(&rows[0].body,Some(Body::Form(f)) if f[0].value=="1"));
    assert!(matches!(&rows[1].body,Some(Body::Multipart(f)) if f.len()==1));
}

#[test]
fn duplicate_ids_and_unbounded_inheritance_fail_before_import() {
    let duplicate = FILE.replace(
        "method: GET",
        "meta: {id: req_one}\n            method: GET",
    );
    assert!(parse(duplicate.as_bytes()).is_err());
    let mut node = serde_json::json!({"method":"GET","url":"https://example.test"});
    for _ in 0..42 {
        node = serde_json::json!({"children":[node]});
    }
    let data = serde_json::json!({"type":"collection.insomnia.rest/5.0","collection":[node]});
    assert!(super::parse(&data).is_err());
    let data = serde_json::json!({"type":"collection.insomnia.rest/5.0","headers":[{"name":"x","value":"x".repeat(262144)}],"collection":vec![serde_json::json!({"method":"GET","url":"https://example.test"});65]});
    assert!(super::parse(&data).is_err());
}
