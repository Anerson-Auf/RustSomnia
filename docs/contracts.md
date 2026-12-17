# Check an OpenAPI response in CI

Use OpenAPI 3.0 or 3.1 YAML or JSON. All inputs are local files up to 4 MiB each.

```powershell
rustsomnia-contract api.yaml
rustsomnia-contract api.yaml --compare next.yaml
rustsomnia-contract api.yaml --check listOrders 200 application/json response.json
```

The first command checks operation IDs, paths, response entries and supported local references. The second reports added, removed and modified operations and component changes. A change does not necessarily break compatibility.

The third checks the exact status, its class or the default response, in that order. Content types support wildcards. JSON responses use the declared schema. For operations without an ID, pass a quoted method and path such as `"GET /orders"`.

Invalid input and failed checks return exit code 1. Errors include the JSON Pointer and violated schema path. They omit field values. Keep field names free of sensitive data. This checker covers response contracts, not every OpenAPI authoring rule. External references, binary response schemas and regular expressions requiring backtracking are unsupported.
