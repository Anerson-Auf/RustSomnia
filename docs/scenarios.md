# Create an order and check it

Save a POST request to create an order and a GET request to read `{{base_url}}/orders/{{order_id}}`. Check the destination and choose a test environment.

1. Open Runner with `Ctrl+Shift+R`, select both requests and put POST first. Set concurrency to 1.
2. On POST, select Checks. Enter status `201`, JSON pointer `/id` and Pass as `order_id`. Apply the rule. If you already have a response open, the Check button in its JSON tree opens the step with the pointer filled in.
3. On GET, set status `200`, pointer `/id` and Equals `{{order_id}}`. Leave Equals empty to check only that the field exists. The optional time limit covers the full request. Header names are case insensitive.
4. Save the scenario, review the selected requests and run it. The confirmation counts requests that may write data. If a step misses its status or time limit, the result shows the expected and measured numbers. JSON comparisons hide both values. Response previews can still contain sensitive data.

The JSON report includes `expected_status` and `max_ms` when configured. A failed step check adds `step_failure` with the reason. Header names, JSON pointers and compared values stay out of the report. CSV keeps its original six columns.

Step checks apply alongside the common status and media type checks. A partial response cannot pass a JSON check. Only successful 2xx responses can supply a nonempty string, number or boolean. Values are substituted literally. Use them only in trusted templates.

Each iteration starts without the output names, even if they exist in the active environment. A failure stops the sequence before further requests start. Review the sequence in New run before repeating it. Individual retries are disabled for chains.

Type a name and choose Save scenario to keep multiple presets per folder or workspace. Saving again under the same name replaces that preset. A blank name selects the default preset. Next name cycles through saved names without changing the current run. Choose Load scenario to apply the selected preset. Reattach input files after loading.

A preset is local. It stores request IDs, order, delays, settings and rules in desktop state. Use variable references for sensitive expectations. The active environment, output values and response bodies are excluded. Load scenario resolves the current requests and refuses to load if a step is missing.

Choose `Copy checks` to copy a JSON array in the order of the selected steps. Each entry describes one request. The array excludes request content, environment values and results. Replace literal expectations with variable references before copying. The file is limited to 1 MiB. Keep requests in the same order in the target collection.

## Multiple checks and outputs

In the step editor, paste the following object into JSON rules. For the CLI, put it under the step's `rules` key in the `--checks` file.

```json
{
  "schema": {"type": "object", "required": ["id", "total", "currency"]},
  "numbers": [{"pointer": "/total", "min": 0.01, "max": 500}],
  "captures": {"order_id": "/id", "unit": "/currency"}
}
```

All checks must pass before any output is published. A rule set accepts one offline JSON Schema, up to 32 inclusive numeric ranges and 16 named captures, within 64 KiB. Numeric comparisons use floating point and reject values beyond the safe integer range. Keep concurrency at 1 for outputs. A failed rule stops the chain. For privacy, Copy checks accepts structural schemas and rejects keywords such as `const` or `examples` that could carry literal data.

## Temporary actions

For a fresh request key and the server's tracking ID, add this property to the JSON rules object.

```json
{"actions":{"before":{"hook_key":"uuid"},"after":{"hook_trace":"request_id"}}}
```

Use `{{hook_key}}` in the current request and `{{hook_trace}}` in a later step. Before supports `uuid` and `unix_seconds`. After supports `status`, `request_id` (X-Request-ID) and `e_tag` (ETag) from successful 2xx responses. Use at most 12 action names prefixed with `hook_` per step. Keep them out of host names and header names.

Review both the actions and their destinations. The desktop asks for confirmation on every run. The CLI blocks actions until you pass `--allow-actions`. This feature cannot execute imported scripts or call external programs.

## One file for the desktop and CI

Choose Export scenario in Runner. Review input rows before saving. The file is plain JSON and includes the scenario name, request names and paths, IDs, timings, checks, column mappings and all attached rows. It excludes request bodies, authentication, environment variables, action permissions and outputs. Store it privately if the input rows are sensitive.

Open scenario file resolves links without sending any requests. The local ID takes precedence if the method still matches. In a separate import, a unique method and full path identify a request. Missing or ambiguous links block the run. The file defines execution order.

```powershell
rustsomnia-run collection.json --origin http://127.0.0.1:8080 --scenario scenario.json --junit report.xml
```

Use the same Postman collection and supply matching environment values. The scenario sets concurrency, timeout, timings and checks. The CLI still requires explicit write and action permissions. A minimal file for two input rows looks like this.

```json
{
  "name": "availability",
  "steps": [
    {"request": {"method": "GET", "path": ["Shop", "Inventory", "List"]}, "checks": {"status": 200}}
  ],
  "data": {"columns": ["region"], "rows": [["north"], ["south"]]}
}
```

Use `{{row.region}}` in the request path or query. The scenario file limit is 5 MiB and the run limit is 10,000 requests.
