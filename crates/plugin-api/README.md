# Response checks

Request Runner checks the status and optional Content-Type first. It then runs enabled WebAssembly checks in installation order. The first failure marks the request as failed for Stop on error, Retry and exports. The results list shows which check failed. Exports include the success flag and omit plugin names.

## Try a WebAssembly check

The [example](examples/json-or-empty.wat) accepts `204 No Content` or `application/json`. To try it, run this command from the repository root.

```sh
cargo run --locked -p insomnia-plugin-host --example build_check -- crates/plugin-api/examples/json-or-empty.wat
```

The helper validates the module and writes `json-or-empty.wasm` next to the source file. It refuses to overwrite an existing file.

1. Open Request Runner with `Ctrl+Shift+R`. Keep the default status range and leave the Content-Type field blank.
2. Press `Ctrl+P`, choose `Add .wasm` and select the compiled file. Grant this example both `HTTP status` and `MIME`, then click `Enable`.
3. Choose `Done` and run the selected requests. A `200` with `application/json; charset=utf-8` passes. A `200` with `text/html` fails.

![Runner showing the enabled json-or-empty.wasm check in the Store API workspace](../../docs/runner-plugins.png)

You can add up to four checks. On Windows, Runner saves a copy of each module in encrypted local storage for this workspace. Changes to the original file have no effect. Remove the old copy before adding an updated module. Reopening Runner requires enabling saved checks again. On other platforms checks last only until you close Runner.

## WebAssembly interface

Each module starts without access. A hidden status is passed as zero. A hidden media type has length zero and the byte import returns -1 for every index. Revoking the last permission disables the module. Closing Runner clears all grants.

Export `rustsomnia_check_v1(status: i32, media_type_length: i32) -> i32`. Return `0` for success or `1` for failure. A trap, exhausted fuel or any other return value counts as an execution error and fails the check.

The only optional import is `rustsomnia.media_type_byte(index: i32) -> i32`. It returns one byte of the lowercase ASCII media type, or `-1` outside its bounds. Parameters are stripped. A missing or invalid type has length zero. The host exposes no URLs, credentials, other headers, payloads, filesystem, network or WASI calls.

Each module can be at most 128 KiB. Each invocation gets a fresh instance, up to 2 MiB of linear memory, one table of up to 1,024 entries and 100,000 units of Wasmi fuel including startup. Runner validates the entry point and runs the start function once at load time under the same limits.

## Built-in Rust checks

Request Runner builds one `insomnia_plugin_host::Checks` per run and shares it with workers and retries.

To add a check, implement `ResponseCheck` and register it with `checks.add(...)` when building the plan. For example, a check for endpoints that should return no body can enforce the status code.

```rust
use insomnia_plugin_api::{ResponseCheck, ResponseMeta};

struct RequireNoContent;

impl ResponseCheck for RequireNoContent {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
        (response.status != 204).then_some("Expected 204 No Content")
    }
}
```

Register only trusted Rust code this way. Compiled-in checks run in the application process without WebAssembly limits.
