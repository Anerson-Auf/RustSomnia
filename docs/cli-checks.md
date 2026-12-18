# Use ordered checks in CI

The CLI stops before sending any request if the collection, a folder or a request has an active Postman script. Review the code before choosing [explicit JavaScript execution](javascript.md) with `--allow-scripts` or opting in to `--skip-postman-scripts`. Each omitted script appears as a skipped test in JUnit. In the desktop import preview, open `Skipped Postman scripts` to see the same locations. Each entry gives the scope, event type and JSON Pointer in the input file. For example, `request test /item/0/item/2/event/1` points to the second event on the third request in the first folder. The labels omit request names and script contents.

Create a JSON array with one object per request in the order the runner reads the collection. It visits the requests in each folder before its child folders. Use `{}` for a request without extra checks. The file may contain up to 1 MiB.

For example, the collection sends `POST {{base_url}}/orders`, then `GET {{base_url}}/orders/{{order_id}}`. Save the following array as `checks.json`.

```json
[
  { "status": 201, "pointer": "/id", "capture": "order_id" },
  { "status": 200, "pointer": "/id", "expected": "{{order_id}}" }
]
```

Review the destination and request bodies before allowing writes.

```powershell
rustsomnia-run collection.json --origin http://127.0.0.1:8080 --allow-writes --checks checks.json --junit result.xml
```

Each rule supports an exact `status`, a positive time limit in `max_ms`, a required `header`, a JSON `pointer`, an `expected` literal or variable reference, and a `capture` name. Use `json_limit_kib` with a pointer to lower the complete document limit from 512 KiB to a minimum of 1 KiB. An oversized document blocks the check and any dependent step. Common status and content-type checks also apply. Use variables from a private environment file for sensitive expectations. The desktop Runner's `Copy checks` output uses this format. Match the selected steps to the collection order before running.

Captures require concurrency 1, an explicit origin followed by a slash or `{{base_url}}/`, and static header names. The runner clears output names from the initial environment. A capture requires a successful 2xx response and a nonempty scalar. A missing output stops the sequence. Remaining steps are marked as skipped in JUnit. The runner never retries a write automatically.

JUnit reports the expected and observed HTTP status or time limit and elapsed milliseconds when a step fails one of those checks. A failed JSON comparison hides both values.
