[![RustSomnia, a native API client for Windows. POST /v1/orders returns 201 Created.](docs/cover.png)](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

[Download the Windows x64 installer](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

Open `Assets` on the latest release, download `Rustsomnia-<version>-windows-x64-setup.exe` and run it. The installer includes the desktop app. You only need Rust to build from source.

## Features

- Send HTTP requests, exchange WebSocket messages and follow server-sent events.
- Load a service definition in the [gRPC client](docs/grpc.md) and invoke a method with JSON.
- Organize requests in nested folders. Switch environments without editing URLs, inherit folder settings and preview the resolved URL with `Ctrl+Shift+L`.
- Run a request or a folder with configurable concurrency and delays. Retry failures and export timings and statuses to CSV or JSON.
- Compare responses with history, query JSON with JSONPath or XML with XPath, and capture a response value for the next request.
- Browse requests from OpenAPI 3.x, Swagger 2.0, Postman v2 or Insomnia v4 files with `Ctrl+Shift+I`. Choose which requests to import into a new workspace.

## Your first request

Press `Ctrl+N` for a new request or `Ctrl+Shift+V` to import a cURL command from the clipboard. Review the URL and headers, then press `Ctrl+Enter` to send. Save with `Ctrl+S` and reopen by name with `Ctrl+P`.

To try the same request against two servers, press `Ctrl+E` and define `base_url` in each environment. Use `{{base_url}}/v1/orders` in the URL field and switch environments in the top right.

![A POST request with a JSON order on the left and the local server’s HTTP 201 response on the right](docs/order.jpg)

## Pick endpoints to import

Open a file with `Ctrl+Shift+I` or import a specification by URL. All requests start selected. Filter by method, path, name or folder. For example, type `GET orders` and choose `Only matches`. Change the filter and choose `Add matches` to include another group.

Use the arrow keys to navigate, `Ctrl+Space` to toggle a row and `Ctrl+Enter` to import. `Esc` cancels. The new workspace keeps the selected requests in their folders and includes the imported environments. Check variables and authentication before sending.

## Run a collection

Use the CSV / JSON button to run the selected requests once per data row. For example, load a CSV with a `sku` header and use `{{row.sku}}` in the path. Review the [input format and retry behavior](docs/runner-inputs.md) before sending.

Open Request Runner with `Ctrl+Shift+R` or choose `Run folder` from a folder’s menu. Set concurrency to 1 to run requests in order. Use intervals such as `250 ms`, `1.5 s` or `2 min` to space out starts.

To pass a value between requests, open [the two-step order example](docs/scenarios.md). Move steps with the arrows or `Ctrl+Up` and `Ctrl+Down`. Use `Checks` on a row to add requirements for that request.

Set the expected status to a code (`404`), a family (`2xx`) or a range (`200-399`, the default). To check the response format too, enter a Content-Type such as `application/json`. Leave it blank to accept any type. A mismatch counts as a failure for Stop on error, Retry and exported results.

The report shows response times, including p95, and requests per second. CSV and JSON exports omit URLs, credentials and response bodies.

Runner reads each response to the end and counts all bytes. It keeps up to 32 KiB per preview and 8 MiB per run, without writing large bodies to temporary files. Send a request individually to save the complete response.

A JSON pointer checks the complete document up to 512 KiB. Set a smaller per-step limit in KiB with `json_limit_kib` (1 to 512). A larger response fails the check and produces no output variable. The visible preview stays at 32 KiB.

## Saving and sharing requests

Press `Ctrl+Shift+P` and choose `Copy redacted cURL` to share a request template. Check the URL path before sharing it.

Saved requests live in SQLite. On Windows, the app protects authentication fields, headers and secret variables with DPAPI. URLs, query parameters and request bodies can still contain readable values.

## Windows startup

The screenshot and measurements are from [RustSomnia 0.1.0](https://github.com/Anerson-Auf/RustSomnia/commit/4dc9626ac77c627b016b598647457cc65bdd5862). The table shows five launches of the release build on Windows 11 with an empty workspace, after one warm-up.

| Measurement | Median of 5 | Range |
| --- | ---: | ---: |
| Main window detected | 207.3 ms | 205.3 to 220.3 ms |
| Window detected and input idle | 209.8 ms | 207.7 to 223.2 ms |
| Working set after 5 s | 67.34 MiB | 67.27 to 67.41 MiB |

[Reproduce the measurements](docs/windows-startup.md) or [inspect the samples](docs/startup.csv).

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
cargo test --locked -p insomnia-application -p insomnia-storage -p insomnia-ui
```

The full workspace suite also makes requests to `httpbin.org`.
