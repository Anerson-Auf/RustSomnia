use super::super::parse;
use super::*;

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
