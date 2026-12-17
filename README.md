[![RustSomnia, a native API client for Windows. POST /v1/orders returns 201 Created.](docs/cover.png)](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

[Download the Windows x64 installer](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

Open `Assets` on the latest release, download `Rustsomnia-<version>-windows-x64-setup.exe` and run it. The installer includes the desktop app. You only need Rust to build from source.

## Features

Open Environments with `Ctrl+E` and choose `Use as base` to share enabled, non-secret variables across one workspace. Active values take precedence. Disabling a key locally blocks inheritance for that key. The URL suggestions and `Ctrl+Space` picker show which environment supplies each value. Selecting no environment disables inheritance.

- Send HTTP requests, exchange WebSocket messages and follow server-sent events.
- Load a service definition in the [gRPC client](docs/grpc.md) and invoke a method with JSON.
- Organize requests in nested folders. Switch environments without editing URLs, inherit folder settings and preview the resolved URL with `Ctrl+Shift+L`.
- [Send once](docs/single-auth.md) with Digest, AWS Signature V4, OAuth 1.0 or Windows NTLM without saving credentials.
- Run a request or a folder with configurable concurrency and delays. Retry failures and export timings and statuses to CSV or JSON.
- [Inspect MCP tools](docs/mcp.md) over HTTP or local stdio, review their input schemas and confirm each call.
- Compare responses with history, query JSON with JSONPath or XML with XPath, and capture a response value for the next request.
- [Mock a JSON response](docs/local-mock.md) on localhost. Switch between success, error and delay without changing the URL.
- Browse requests from OpenAPI 3.x, Swagger 2.0, Postman v2, Insomnia v4 JSON or [Insomnia v5 YAML and JSON](docs/insomnia-v5.md) files with `Ctrl+Shift+I`. Choose which requests to import into a new workspace.

## Your first request

For GraphQL, open Body and choose GraphQL on an empty request or an existing JSON envelope with a `query` field. The editor switches to POST. Edit Operation and Variables separately. Load schema sends an explicit introspection request and offers typed fields. Type a dotted path such as `user.na` and hover over a suggestion for arguments, return type and documentation. Sending checks syntax, built-in variable types and required field arguments against the active schema. Reload the schema after changing the endpoint, environment or credentials. Queries containing template placeholders skip syntax checks. Selecting a field inserts its name at the cursor. GraphQL errors appear above the response even when HTTP returns 200. The saved body uses standard JSON.

Press `Ctrl+N` for a new request or `Ctrl+Shift+V` to import a cURL command from the clipboard. Review the URL and headers, then press `Ctrl+Enter` to send. Save with `Ctrl+S` and reopen by name with `Ctrl+P`.

For OAuth 2.0, open the request tools and enter your provider’s settings. Complete sign-in in the browser. If you close the browser tab early, choose `Cancel sign-in` in the status bar to stop waiting and try again. A refusal from the provider ends the attempt immediately.

To try the same request against two servers, press `Ctrl+E` and define `base_url` in each environment. Use `{{base_url}}/v1/orders` in the URL field and switch environments in the top right.

![A POST request with a JSON order on the left and the local server’s HTTP 201 response on the right](docs/order.jpg)

[Windows recovery](docs/recovery.md) stores drafts and history separately. Save important drafts before downgrading.

## Pick endpoints to import

For OpenAPI and Swagger, choose `Update current` to review changes to the active workspace. Start with an empty selection and pick the operations to apply. A unique `operationId` can follow a route change. Otherwise RustSomnia matches the method and path template.

When more than one request matches, open `Choose match` and select the target by folder, name and short ID. Use the arrow keys and Enter or click a row. Esc returns without choosing. Deselect a linked row to release the target. Each existing request can receive at most one update. Bulk selection skips unresolved operations.

The preview lists which request fields will change. Locally edited names, routes, headers, query parameters and bodies stay in place as separate groups. Older imports without a saved baseline can be linked without overwriting their fields. Missing endpoints, authentication and environments stay untouched. Check new path variables before running the updated requests.

Open a file with `Ctrl+Shift+I` or import a specification by URL. All requests start selected. Filter by method, path, name or folder. For example, type `GET orders` and choose `Only matches`. Change the filter and choose `Add matches` to include another group.

Use the arrow keys to navigate, `Ctrl+Space` to toggle a row and `Ctrl+Enter` to import. `Esc` cancels. The new workspace keeps the selected requests in their folders and includes the imported environments. Check variables and authentication before sending.

## Compare environments

Send a GET, switch environments with `Ctrl+E` and choose `Send GET and compare` on the same tab. Review the destination and request credentials before sending. The second request uses the newly selected variables, cookie session and transport profile. Editing the request hides the shortcut until the next send.

Diff shows the environment names, HTTP statuses and times. Enter comma-separated field names such as `request_id, timestamp` and choose `Filter diff` to ignore them throughout both JSON documents. Clear the field and apply again to restore the full comparison. Filtering requires complete JSON responses.

## Share an OAuth login

Sign in on a saved request, open its Auth tab and choose `Share OAuth with folder`. The current environment and nested folders use that login for requests without their own authorization. The closest shared login wins. The server origin stays pinned. Proxies and client certificates stay with their original requests.

Choose `Request only` to skip inherited credentials, or `Disable auth` to skip request authorization, the Authorization header and OAuth in this environment. Cookies, client certificates and custom headers are separate. Use `Stop sharing OAuth` to remove the folder link. Runner uses the same policy.

## Run a collection

Use the CSV / JSON button to run the selected requests once per data row. For example, load a CSV with a `sku` header and use `{{row.sku}}` in the path. Review the [input format and retry behavior](docs/runner-inputs.md) before sending.

Open Request Runner with `Ctrl+Shift+R` or choose `Run folder` from a folder’s menu. Set concurrency to 1 to run requests in order. Use intervals such as `250 ms`, `1.5 s` or `2 min` to space out starts.

Add [JavaScript before a request or after a response](docs/javascript.md) in the step checks. Scripts require confirmation for each run. The CLI accepts `--allow-scripts` for trusted collections.

To pass a value between requests, open [the two-step order example](docs/scenarios.md). Move steps with the arrows or `Ctrl+Up` and `Ctrl+Down`. Use `Checks` on a row to add requirements for that request.

Set the expected status to a code (`404`), a family (`2xx`) or a range (`200-399`, the default). To check the response format too, enter a Content-Type such as `application/json`. Leave it blank to accept any type. A mismatch counts as a failure for Stop on error, Retry and exported results.

For a custom rule, open `Plugins` in Runner with `Ctrl+P` and choose `Add .wasm`. Grant access to status or media type per check, then enable it. The [example plugin](crates/plugin-api/README.md) uses both to accept JSON or a 204. Permissions reset when Runner closes.

The report shows response times, including p95, and requests per second. CSV and JSON exports omit URLs, credentials and response bodies.

Runner reads each response to the end and counts all bytes. It keeps up to 32 KiB per preview and 8 MiB per run, without writing large bodies to temporary files. Send a request individually to save the complete response.

A JSON pointer checks the complete document up to 512 KiB. Set a smaller per-step limit in KiB with `json_limit_kib` (1 to 512). A larger response fails the check and produces no output variable. The visible preview stays at 32 KiB.

## Saving and sharing requests

On startup, RustSomnia loads the last active workspace and lists the others by name. Use the workspace switcher to load another project. The previous workspace stays in memory for a quick switch back.

Press `Ctrl+Shift+P` and choose `Copy redacted cURL` to share a request template. Check the URL path before sharing it.

For Git, choose `Export collection template for Git` in the same palette. The Postman v2.1 JSON file keeps saved HTTP requests in folder order. Existing whole-field variables keep their names. Literal URLs, credentials, query fields, headers and bodies become empty variable slots. Form and multipart text payloads become one raw body slot. Requests with files and streaming requests are skipped.

Choose `Hide names` for generated labels. Review variable names and any labels you choose to include before committing. Import with `Ctrl+Shift+I` and supply values locally. The export never includes environment values, cookies, response history or transport profiles.

To keep saved collections in sync between computers, open [Git sync](docs/git-sync.md) from the palette. The encrypted branch includes literal request values. Share its key only with people you trust to read and edit those requests.

Saved requests live in SQLite. On startup and workspace switches, RustSomnia loads the folder tree, names, methods and URLs for search. Only restored tabs need their bodies, headers, query fields and credentials immediately. Opening a request fetches its details on demand. Runner fetches selected requests together before the first send. On Windows, the app protects authentication fields, nonempty header lists (including disabled headers) and secret variables with DPAPI. Empty lists use `[]`. Existing encrypted lists remain readable. URLs, query parameters and request bodies can still contain readable values.

## Import a browser recording

Export a HAR file from the Network panel of your browser’s developer tools. Press `Ctrl+Shift+I` and choose the file. The importer groups HTTP requests by origin and combines repeated calls to the same method and path. Query names appear as disabled, empty fields.

The importer skips URLs with embedded credentials and discards query values, fragments, headers, cookies, bodies and responses. Hosts, paths and parameter names can still contain private data. Review them before sharing. Keep the original HAR private.

## Windows startup

On one Windows 11 machine, the median time to a visible main window was 179 ms for RustSomnia and 1,439 ms for Insomnia. Each client had one warm-up and five measured launches with fresh profiles.

| Metric | RustSomnia 0.2.5 | Insomnia 13.5.0 |
| --- | ---: | ---: |
| Window detected | 178.8 ms | 1,439.1 ms |
| Working set after 5 s | 72.71 MiB | 1,039.04 MiB |
| Private bytes after 5 s | 133.50 MiB | 881.84 MiB |
| Processes | 1 | 7 |

The clients open on different screens. Window detection can precede readiness for input. Memory totals include child processes, so shared pages can appear more than once in the working set.

[Read the method and ranges](docs/windows-clients.md) or [inspect the samples](docs/windows-clients.csv). The [earlier startup measurements](docs/windows-startup.md) and screenshot used RustSomnia 0.1.0.

## Contributing

Contributions and pull requests are welcome. For a bug fix, include steps to reproduce it and a regression test where practical. For a UI change, show the affected workflow in a screenshot.

### Build from source

RustSomnia uses Rust and GPUI. On Windows, install a recent stable Rust toolchain for MSVC, the Visual Studio C++ build tools and the Windows SDK. Run these commands from the repository root.

```powershell
cargo run --release --locked -p insomnia-app
```

### Run a collection in CI

The console runner uses the desktop HTTP scheduler in an isolated session. Give it a trusted Postman v2 JSON file. Requests may use `{{base_url}}` for the required origin.

```powershell
cargo run --release --locked -p insomnia-app --bin rustsomnia-run -- collection.json --origin http://127.0.0.1:8080 --status 2xx --junit result.xml
```

Use `--env-file vars.json` for a local JSON object with string values. Keep it out of Git. Use a fresh path for each JUnit report. Reports contain request numbers, timing and failure categories. They omit labels, bodies, URLs and input values.

Use `--checks checks.json` for [ordered step checks](docs/cli-checks.md). A successful request can pass a JSON value to the next one. When a chain fails, the JUnit report lists the remaining steps as skipped.

The runner validates every request before starting. Requests must stay on the selected origin. Only GET, HEAD and OPTIONS run unless you explicitly add `--allow-writes`. Review the collection before enabling writes. Optional flags include `--timeout` in seconds, `--concurrency` from 1 to 32 and `--content-type`.

Exit codes are 0 for success, 1 for failed checks or transport errors and 2 for invalid input or a runner error.

### Tests

```powershell
cargo test --locked --workspace
```

HTTP tests use temporary loopback servers. With dependencies already cached, run `cargo test --locked --offline --workspace`.
