# Inspect MCP tools, resources and prompts

Press `Ctrl+Shift+P` and choose `MCP tools`. Choose HTTP for a running service or stdio to start a local program.

## HTTP

Enter a trusted Streamable HTTP endpoint, for example `http://127.0.0.1:8000/mcp`. Connect lists advertised tools, resources and prompts. The client accepts JSON and SSE responses over HTTPS or literal loopback IPs over HTTP, with no URL credentials, query strings, cookies, workspace authentication or redirects.

Use `Connect with OAuth` to explicitly reuse the active HTTP request's login on its original server. A different scheme, host or port is rejected before looking up credentials. Normal Connect uses no saved login. The client asks the login service for a current token on each HTTP operation.

## Session scripts

[Install the Postman sandbox](javascript.md#postman-sandbox). In the MCP dialog choose `Scripts`, review the code and select `Enable scripts` before connecting. The editor keeps its contents until you close the dialog. Profiles save neither scripts nor permission. A new connection starts with empty variables. Only enable scripts you trust.

| Event | Available data |
| --- | --- |
| Before connect | Read the target and settings. For HTTP, set a path on the same origin and add headers. Call `pm.execution.skipRequest()` to cancel. |
| After connect | Check `pm.response.server`, protocol, instructions, capabilities, tools, resources, prompts and resource templates. |
| After response | Check `pm.request.method`, `pm.request.params`, `pm.response.result`, error and elapsed milliseconds. Edits apply to the next call. |
| After disconnect | Read the connection and clear session variables. |

Try this in After connect on a server with a tool named `stock`.

```js
pm.test("Stock is available", () => {
    pm.expect(pm.response.tools.map(tool => tool.name)).to.include("stock")
})
```

A failed connection check closes the session. A failed response check leaves the reply visible. Errors expose a category and a short message. An unavailable numeric code is `null`. Refreshing the catalog never reruns connection scripts.

For HTTP, scripts can supply an Authorization header unless you use OAuth. OAuth tokens and MCP session IDs stay outside the script context. The same origin, framing headers, TLS settings and approved local launch are fixed. Auxiliary HTTP calls are limited to GET, HEAD and OPTIONS on the selected HTTP origin. A local stdio script has no HTTP host. Calls still require confirmation.

## Connection profiles

Save a named HTTP address or stdio command in protected local storage. Profiles are scoped to workspace and environment. Loading one fills the fields without starting a process or contacting a server. Profiles never include OAuth grants or launch permission. Review the arguments before approving a launch.

Choose `Activity` to see the last 128 catalog and call operations with elapsed time and transport status. The log excludes request arguments, returned content, resource addresses and tokens.

## Local stdio

1. Select `stdio`. Enter an absolute path to a trusted executable, for example `C:\Tools\inventory.exe` on Windows.
2. Enter arguments as a JSON array, for example `["--stdio", "--warehouse", "West store"]` or `[]`. Use a separate element for each argument. Use absolute paths for scripts and data files. Avoid secrets in arguments because they can be visible in process listings.
3. Choose `Start server` and check the program and arguments before approving the launch. This starts real code with your account's permissions, even if you never call a tool. An interpreter also runs the script you specify.

The client starts the executable directly in its own directory. On Windows it accepts local EXE paths. It passes through basic path, home, locale and temporary directory settings. The process can access your files and network. Only use programs you trust. Launch settings are kept in the open dialog.

The server reads and writes one UTF-8 JSON-RPC message per line. Send diagnostics to stderr, which RustSomnia discards. The client answers ping and declines unsupported server requests. After a tool list change, choose `Refresh tools` and review the new definition. Refresh clears the current selection and arguments.

Disconnect closes stdin and waits briefly for the server to exit. If it stays open the client stops it. A canceled or timed-out call ends the stdio session to avoid reusing a late reply.

## Browse resources and prompts

The filter searches all advertised entries. Choose `Read resource` to send its listed URI back to the server. A file URI is never opened on this computer. Choose `Get prompt` with a JSON object of string arguments. Both operations require confirmation. Returned messages are displayed as data. A server may offer resources or prompts without any tools.

## Review a call

Filter the list by name. Select a tool to view its definition and input schema, then enter a JSON object in the arguments editor. Review both the destination and arguments before choosing `Call tool` and confirming. Tools can change remote data. Treat descriptions and results as untrusted text. The client does not execute content returned by a server.

The result pane shows the JSON result, including tool-reported errors. Disconnect clears the catalog, arguments and results. The client attempts to close a server-issued session. Reconnect if the session has expired. Canceling a local request cannot undo actions already taken by the server.

Both transports support protocol versions 2025-11-25, 2025-06-18 and 2025-03-26. Discovery is limited to 32 pages per capability, 1,024 items and 2 MiB of definitions. A call accepts 256 KiB of input and a response up to 1 MiB. Discovery never calls a tool automatically.
