# Inspect MCP tools

Press `Ctrl+Shift+P` and choose `MCP tools`. Enter a trusted Streamable HTTP endpoint, for example `http://127.0.0.1:8000/mcp`. Connect fetches tool definitions. It does not run tools. The client supports HTTPS and literal loopback IPs over HTTP, with no URL credentials, query strings, cookies, workspace authentication or redirects.

Filter the list by name. Select a tool to view its definition and input schema, then enter a JSON object in the arguments editor. Review both the destination and arguments before choosing `Call tool` and confirming. Tools can change remote data. Treat descriptions and results as untrusted text. The client does not execute content returned by a server.

The result pane shows the JSON result, including tool-reported errors. Disconnect clears the catalog, arguments and results. The client attempts to close a server-issued session. Reconnect if the session has expired. Canceling a local request cannot undo actions already taken by the server.

This client supports JSON and SSE responses to POST, with protocol versions 2025-11-25, 2025-06-18 and 2025-03-26. Discovery is limited to 32 pages, 1,024 tools and 2 MiB of definitions. A call accepts 256 KiB of input and a response up to 1 MiB. There is no local process transport or automatic tool execution.
