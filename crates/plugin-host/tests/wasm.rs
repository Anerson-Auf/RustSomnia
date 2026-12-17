use insomnia_plugin_host::{Access, Checks, MAX_MODULE_BYTES, WasmCheck};

fn compile(source: &str) -> Result<WasmCheck, &'static str> {
    WasmCheck::compile(&wat::parse_str(source).unwrap())
}

fn check(code: &str) -> Checks {
    let mut checks = Checks::http("200-399", "").unwrap();
    let source = format!(
        r#"(module (func (export "rustsomnia_check_v1") (param i32 i32) (result i32) {code}))"#
    );
    checks.add_plugin("check.wasm", compile(&source).unwrap());
    checks
}

#[test]
fn the_example_receives_a_normalized_type_and_reports_its_name() {
    let wasm = compile(include_str!("../../plugin-api/examples/json-or-empty.wat")).unwrap();
    let mut plan = Checks::http("2xx", "").unwrap();
    plan.add_plugin(
        "json.wasm",
        wasm.with_access(Access {
            status: true,
            media_type: true,
        }),
    );
    assert_eq!(
        plan.failure(200, Some("Application/JSON; charset=utf-8")),
        None
    );
    assert_eq!(plan.failure(204, None), None);
    for header in [
        None,
        Some("application/xml"),
        Some("application/jsonp"),
        Some("application/json/extra"),
    ] {
        let failure = plan.evaluate(201, header).unwrap();
        assert_eq!(failure.name.as_deref(), Some("json.wasm"));
        assert_eq!(failure.reason, "Plugin check failed");
    }
    assert_eq!(plan.evaluate(400, None).unwrap().name, None);
}

#[test]
fn traps_invalid_results_and_runaway_code_fail_closed() {
    for code in [
        "unreachable",
        "i32.const 2",
        "(loop $forever (br $forever)) unreachable",
    ] {
        assert_eq!(
            check(code).failure(200, None),
            Some("Plugin execution failed")
        );
    }
}

#[test]
fn rejects_imports_wrong_signatures_start_loops_and_excess_memory() {
    for source in [
        r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)) (func (export "rustsomnia_check_v1") (param i32 i32) (result i32) i32.const 0))"#,
        r#"(module (func (export "rustsomnia_check_v1") (result i32) i32.const 0))"#,
        r#"(module (memory 33) (func (export "rustsomnia_check_v1") (param i32 i32) (result i32) i32.const 0))"#,
        r#"(module (func $init (loop $a (br $a))) (start $init) (func (export "rustsomnia_check_v1") (param i32 i32) (result i32) i32.const 0))"#,
        "(module)",
    ] {
        assert!(compile(source).is_err());
    }
    assert!(WasmCheck::compile(&vec![0; MAX_MODULE_BYTES + 1]).is_err());
    assert!(WasmCheck::compile(b"not wasm").is_err());
}

#[test]
fn concurrent_calls_have_fresh_state_and_no_access_to_media_parameters() {
    let plugin = compile(
        r#"(module
        (import "rustsomnia" "media_type_byte" (func $byte (param i32) (result i32)))
        (global $seen (mut i32) (i32.const 0))
        (func (export "rustsomnia_check_v1") (param i32 i32) (result i32)
            global.get $seen
            i32.const 1 global.set $seen
            local.get 1 call $byte i32.const -1 i32.ne i32.or))"#,
    )
    .unwrap();
    let mut checks = Checks::default();
    checks.add_plugin(
        "fresh.wasm",
        plugin.with_access(Access {
            status: false,
            media_type: true,
        }),
    );
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..16 {
                    assert_eq!(checks.failure(200, Some("text/plain; extra=sample")), None)
                }
            });
        }
    });
}

#[test]
fn grants_are_explicit_and_independent_for_shared_code() {
    let rule = compile(include_str!("../../plugin-api/examples/json-or-empty.wat")).unwrap();
    for (status, media_type) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut plan = Checks::default();
        plan.add_plugin("data", rule.with_access(Access { status, media_type }));
        assert_eq!(
            plan.failure(200, Some("application/json")).is_none(),
            media_type
        );
        assert_eq!(plan.failure(204, None).is_none(), status);
    }
    let hidden = compile(
        r#"(module
       (import "rustsomnia" "media_type_byte" (func $byte (param i32) (result i32)))
       (func (export "rustsomnia_check_v1") (param i32 i32) (result i32)
         local.get 0 local.get 1 i32.or i32.const 0 call $byte i32.const -1 i32.ne i32.or))"#,
    )
    .unwrap();
    let mut defaults = Checks::default();
    defaults.add_plugin("hidden", hidden);
    assert_eq!(defaults.failure(201, Some("application/json")), None);
}
