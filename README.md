[![RustSomnia, a native API client for Windows. POST /v1/orders returns 201 Created.](docs/cover.png)](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

[Download the Windows x64 installer](https://github.com/Anerson-Auf/RustSomnia/releases/latest)

Open `Assets` on the latest release, download `Rustsomnia-<version>-windows-x64-setup.exe` and run it. The installer includes the desktop app. You only need Rust to build from source.

## Features

- Send HTTP requests, exchange WebSocket messages and follow server-sent events.
- Organize requests in nested folders. Switch environments without editing URLs, inherit folder settings and preview the resolved URL with `Ctrl+Shift+L`.
- Run a request or a folder with configurable concurrency and delays. Retry failures and export timings and statuses to CSV or JSON.
- Compare responses with history, query JSON with JSONPath or XML with XPath, and capture a response value for the next request.
- Browse requests from OpenAPI 3.x, Swagger 2.0, Postman v2 or Insomnia v4 files with `Ctrl+Shift+I`. Choose which requests to import into a new workspace.

## Your first request

Press `Ctrl+N` for a new request or `Ctrl+Shift+V` to import a cURL command from the clipboard. Review the URL and headers, then press `Ctrl+Enter` to send. Save with `Ctrl+S` and reopen by name with `Ctrl+P`.

To try the same request against two servers, press `Ctrl+E` and define `base_url` in each environment. Use `{{base_url}}/v1/orders` in the URL field and switch environments in the top right.

![A POST request with a JSON order on the left and the local server’s HTTP 201 response on the right](docs/order.jpg)

## Pick endpoints to import

For OpenAPI and Swagger, choose `Update current` to review changes to the active workspace. Start with an empty selection and pick the operations to apply. A unique `operationId` can follow a route change. Otherwise RustSomnia matches the method and path template.

When more than one request matches, open `Choose match` and select the target by folder, name and short ID. Use the arrow keys and Enter or click a row. Esc returns without choosing. Deselect a linked row to release the target. Each existing request can receive at most one update. Bulk selection skips unresolved operations.

The preview lists which request fields will change. Locally edited names, routes, headers, query parameters and bodies stay in place as separate groups. Older imports without a saved baseline can be linked without overwriting their fields. Missing endpoints, authentication and environments stay untouched. Check new path variables before running the updated requests.

Open a file with `Ctrl+Shift+I` or import a specification by URL. All requests start selected. Filter by method, path, name or folder. For example, type `GET orders` and choose `Only matches`. Change the filter and choose `Add matches` to include another group.

Use the arrow keys to navigate, `Ctrl+Space` to toggle a row and `Ctrl+Enter` to import. `Esc` cancels. The new workspace keeps the selected requests in their folders and includes the imported environments. Check variables and authentication before sending.

## Run a collection

Open Request Runner with `Ctrl+Shift+R` or choose `Run folder` from a folder’s menu. Set concurrency to 1 to run requests in order. Use intervals such as `250 ms`, `1.5 s` or `2 min` to space out starts.

Set the expected status to a code (`404`), a family (`2xx`) or a range (`200-399`, the default). To check the response format too, enter a Content-Type such as `application/json`. Leave it blank to accept any type. A mismatch counts as a failure for Stop on error, Retry and exported results.

The report shows response times, including p95, and requests per second. CSV and JSON exports omit URLs, credentials and response bodies.

## Saving and sharing requests

On startup, RustSomnia loads the last active workspace and lists the others by name. Use the workspace switcher to load another project. The previous workspace stays in memory for a quick switch back.

Press `Ctrl+Shift+P` and choose `Copy redacted cURL` to share a request template. Check the URL path before sharing it.

For Git, choose `Export collection template for Git` in the same palette. The Postman v2.1 JSON file keeps saved HTTP requests in folder order. Existing whole-field variables keep their names. Literal URLs, credentials, query fields, headers and bodies become empty variable slots. Form and multipart text payloads become one raw body slot. Requests with files and streaming requests are skipped.

Choose `Hide names` for generated labels. Review variable names and any labels you choose to include before committing. Import with `Ctrl+Shift+I` and supply values locally. The export never includes environment values, cookies, response history or transport profiles.

To keep saved collections in sync between computers, open [Git sync](docs/git-sync.md) from the palette. The encrypted branch includes literal request values. Share its key only with people you trust to read and edit those requests.

Saved requests live in SQLite. On startup and workspace switches, RustSomnia loads the folder tree, names, methods and URLs for search. Only restored tabs need their bodies, headers, query fields and credentials immediately. Opening a request fetches its details on demand. Runner fetches selected requests together before the first send. On Windows, the app protects authentication fields, headers and secret variables with DPAPI. URLs, query parameters and request bodies can still contain readable values.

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

### Tests

```powershell
cargo test --locked -p insomnia-application -p insomnia-storage -p insomnia-ui
```

The full workspace suite also makes requests to `httpbin.org`.
