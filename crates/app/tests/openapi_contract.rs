use std::process::Command;

const SPEC: &str = r##"openapi: 3.0.3
paths:
  /orders:
    get:
      operationId: listOrders
      responses:
        "2XX":
          description: Orders
          content:
            application/json:
              schema:
                type: array
                items: {$ref: "#/components/schemas/Order"}
        "204":
          description: Empty
components:
  schemas:
    Order:
      type: object
      required: [id]
      properties:
        id: {type: integer, nullable: true}
"##;

#[test]
fn validate_compare_and_check_offline_without_disclosing_response_data() {
    let dir = tempfile::tempdir().unwrap();
    let write = |file: &str, data: &str| std::fs::write(dir.path().join(file), data).unwrap();
    write("api.yaml", SPEC);
    let run = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustsomnia-contract"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.current_dir(dir.path())
            .arg("api.yaml")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&[]).status.success());
    let check = |status, media| run(&["--check", "listOrders", status, media, "body.json"]);
    write("body.json", r#"[{"id":42},{"id":null}]"#);
    assert!(
        check("200", "application/json; charset=utf-8")
            .status
            .success()
    );
    assert!(!check("404", "application/json").status.success());
    assert!(!check("200", "text/plain").status.success());
    assert!(!check("204", "application/json").status.success());
    write("body.json", r#"[{"id":"private"}]"#);
    let fail = check("200", "application/json");
    assert!(!fail.status.success());
    let message = String::from_utf8_lossy(&fail.stderr);
    assert!(
        message.contains("/0/id") && message.contains("type") && !message.contains("private"),
        "{message}"
    );
    write("second.yaml", &SPEC.replace("listOrders", "readOrders"));
    let diff = String::from_utf8(run(&["--compare", "second.yaml"]).stdout).unwrap();
    assert!(diff.contains("- listOrders") && diff.contains("+ readOrders"));
    write(
        "api.yaml",
        &SPEC.replace("#/components/schemas/Order", "file:///local"),
    );
    assert!(!run(&[]).status.success());
}
