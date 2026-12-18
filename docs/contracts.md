# Check an OpenAPI response

From the command palette open OpenAPI editor. Paste a document or open a local file. Validate and compare lists the operation IDs and changes from the last opened or saved copy. A YAML syntax error moves the caret to the reported line.

Enter an operation ID and choose Check active response to validate the last complete live response from the current tab. The editor keeps a draft in memory when hidden. Save a copy to a new file before exiting. Existing files are never overwritten.

## Command line

Use OpenAPI 3.0 or 3.1 YAML or JSON. All inputs are local files up to 4 MiB each.

The editor, collection importer and mock generator read one YAML document at a time. Use unique keys and keep nesting within 64 levels. Anchors are local to the document. The parser limits expanded scalar text and stored anchors to 16 MiB each. External includes are disabled. Use `true` and `false` for booleans. Values such as `on` and `off` remain strings.

```powershell
rustsomnia-contract api.yaml
rustsomnia-contract api.yaml --compare next.yaml
rustsomnia-contract api.yaml --check listOrders 200 application/json response.json
```

The first command checks operation IDs, paths, response entries and supported local references. The second reports added, removed and modified operations and component changes. A change does not necessarily break compatibility.

The third checks the exact status, its class or the default response, in that order. Content types support wildcards. JSON responses use the declared schema. For operations without an ID, pass a quoted method and path such as `"GET /orders"`.

Invalid input and failed checks return exit code 1. Errors include the JSON Pointer and violated schema path. They omit field values. Keep field names free of sensitive data. This checker covers response contracts, not every OpenAPI authoring rule. External references, binary response schemas and regular expressions requiring backtracking are unsupported.
