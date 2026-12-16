# RustSomnia

A native HTTP client for the desktop, built with Rust and GPUI. Keep requests in local collections, switch environments and inspect the response beside the request that produced it.

![A POST request with a JSON order on the left and the local server’s HTTP 201 response on the right](docs/order.jpg)

## Run on Windows

Install Rust 1.95 or later with the MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. Run this from the repository root.

```powershell
cargo run --release --locked -p insomnia-app
```

Press `Ctrl+N` for a new request or `Ctrl+Shift+V` to import a cURL command from the clipboard. Review the URL and headers, then press `Ctrl+Enter` to send. Save with `Ctrl+S` and reopen by name with `Ctrl+P`.

To use the same request against two servers, press `Ctrl+E` and define `base_url` in each environment. Use `{{base_url}}/v1/orders` in the URL field. Switch the environment in the top right before sending.

## Import from Postman or Insomnia

Press `Ctrl+Shift+I` and select a Postman v2 collection or an Insomnia v4 JSON export. Review the import counts before creating the new workspace. The importer skips scripts, file uploads and unsupported authentication methods. For Insomnia environments, only string values are imported.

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

## Tests

```powershell
cargo test --locked -p insomnia-application -p insomnia-storage -p insomnia-ui
```

The full workspace suite also makes requests to `httpbin.org`.
