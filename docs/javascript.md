# JavaScript in Runner

In a request's Checks dialog choose Before request JS or After response JS. Set concurrency to 1. Run asks for consent every time, including in a production environment. The prompt shows the server. Review the code and the selected environment first. Scripts can read enabled variables, request data including configured credentials, and response values, and can send these values to the selected server through your requests.

Importing a file never runs code. Select Import scripts into Runner to keep inline Postman v2 or Insomnia v4/v5 scripts for the chosen requests locally. Without that choice, only the HTTP definitions are imported. Open Runner to inspect or edit each step. Saved scenarios include the source. Exported scenario JSON is plain text. Keep credentials out of code. The Copy checks shortcut is disabled for steps with scripts.

## Example

Before sending a request to `{{base_url}}/orders`, set a header.

```js
pm.request.headers.upsert({ key: "X-Run", value: String(pm.info.iteration) })
```

Check the reply and make its ID available to the next step.

```js
pm.test("Order created", () => {
    pm.response.to.have.status(201)
    pm.expect(pm.response.json()).to.have.property("id")
})
pm.environment.set("order_id", pm.response.json().id)
```

Use `{{base_url}}/orders/{{order_id}}` in the next request. If a check fails, the step fails and later requests are skipped. Variables and removals are held in memory for one iteration. The saved environment is untouched.

## CLI

```powershell
rustsomnia-run collection.json --origin http://127.0.0.1:8080 --allow-scripts --allow-writes --junit result.xml
```

Inline Postman scripts follow [the collection, folder and request order](https://learning.postman.com/docs/tests-and-scripts/write-scripts/intro-to-scripts/) for both phases. Within each scope events run in file order. A check or scenario can supply a `javascript` object with string fields `before` and `after`. Extra code runs after imported code in that phase. Identical script sources are applied once. With no opt-in the CLI stops before sending. `--skip-postman-scripts` records omissions in JUnit and cannot be combined with `--allow-scripts`. External scripts, invalid events and unsupported phases cannot run.

## Postman Sandbox

To run the [Postman Sandbox](https://github.com/postmanlabs/postman-sandbox) in the desktop app and CLI, install the optional browser bundle once for the current user.

```powershell
rustsomnia-run --install-postman-sandbox
rustsomnia-run collection.json --origin http://127.0.0.1:8080 --allow-scripts
```

The installer downloads Postman Sandbox 6.9.0, Handlebars 4.7.10 and LinkeDOM 0.18.15 from npm without running package scripts. For an offline installation, point `RUSTSOMNIA_POSTMAN_SANDBOX` to an absolute path to the same unmodified [npm archive](https://registry.npmjs.org/postman-sandbox/-/postman-sandbox-6.9.0.tgz). Runner verifies SHA-256 before reading the browser bundle. An invalid archive stops the run before the first send. No Node installation or Postman sign-in is required.

The SDK supplies request and response objects, Chai assertions, JSON Schema checks, callback tests, timers, legacy scripts and bundled modules such as `require("lodash")`. Use `pm.request.url.addQueryParams("page=2")` to change the query on the approved origin. `pm.info` includes the iteration count. Imported IDs and collection paths are available through `pm.info.requestId` and `pm.execution.location`.

Use `pm.response.stream` to check response bytes, including data that isn't UTF-8. The same buffer is available on replies from `pm.sendRequest` and `pm.execution.runRequest`. The sandbox requires the complete body within the capture limit.

The SDK follows [Postman event names](https://learning.postman.com/docs/tests-and-scripts/write-scripts/postman-sandbox-reference/pm-info/). Use `pm.info.eventName` to distinguish `beforeInvoke`, `onIncomingMessage` and `afterResponse` for gRPC. GraphQL uses `beforeQuery` and `afterResponse`. HTTP keeps `prerequest` and `test`.

The SDK includes structured query parameters in `pm.request.url.query`. Use `upsert`, `add` or `remove` to edit the outgoing query without changing the saved request. Scripts can update `pm.request.auth.parameters()` for Basic, Bearer and API key credentials. Host and framing headers stay protected.

Local, data, environment, collection and global variables have separate scopes. Runner keeps changes, the script cookie jar and `pm.vault` in memory for the iteration. When the SDK runs scripts, requests in the same iteration share a temporary HTTP client. This includes auxiliary and referenced requests. Use `pm.cookies` to read the matching cookies at the start of a hook. Use `pm.cookies.jar()` to set, get, remove or clear cookies for the approved host. Changes apply to the next HTTP send. Saved workspace cookies stay separate. Each iteration starts with an empty jar.

The vault starts empty unless you supply [explicit environment bindings](postman-cloud.md). It has no direct connection to Postman Local Vault or the OS credential store.

## HTML previews

In a post-response script, build a view from the response.

```js
pm.visualizer.set(
  '<table>{{#each items}}<tr><td>{{name}}</td><td>{{price}}</td></tr>{{/each}}</table>',
  pm.response.json()
)
```

Open the row in Runner to see the table. Use View response to switch back to the original body. Diff compares the original responses. In the CLI, add `--visualizer orders.html` to save previews in request order. Choose a new file and keep it private. Rendered data may contain sensitive response values. JUnit excludes the previews.

Runner compiles Handlebars and runs inline JavaScript from the template in a separate worker context. Use `pm.getData((err, data) => { ... })` and DOM methods to populate the view. Data fields cannot introduce executable scripts. `pm.visualizer.clear()` removes the preview. The desktop keeps a separate JavaScript session while the result is selected. Buttons, text fields, checkboxes, radio buttons, selection lists and expandable sections drive events in that document. Click a selection list to cycle through its options. Reset buttons restore the original form values unless the reset handler calls `preventDefault()`. Radio groups are scoped to their form. Switching to the raw response and back keeps the session. Selecting another row closes it. Reopening the row starts a fresh session without repeating the HTTP request.

```js
pm.visualizer.set(`
    <button id="next">Next order</button>
    <p id="order"></p>
    <script>
      pm.getData((err, data) => {
        let i = 0
        const title = document.getElementById("order")
        const show = () => { title.textContent = data.orders[i].name }
        show()
        document.getElementById("next").addEventListener("click", () => {
          i = (i + 1) % data.orders.length
          show()
        })
      })
    </script>
`, {orders: [{name:"Tea"}, {name:"Coffee"}]})
```

The desktop displays sanitized formatting, lists and tables with up to 32 native controls. Only inline scripts from the original template run, in an isolated process without network or vault access. Bind events with JavaScript. Inline HTML event attributes, styles, canvas and remote libraries are unavailable. The exported HTML file is a static snapshot. Each preview is limited to 128 KiB and shares the 8 MiB Runner preview budget with responses.

For an offline install place [handlebars-4.7.10.tgz](https://registry.npmjs.org/handlebars/-/handlebars-4.7.10.tgz) and [linkedom-0.18.15.tgz](https://registry.npmjs.org/linkedom/-/linkedom-0.18.15.tgz) next to the sandbox archive. Runner verifies both before use. With only the older sandbox installed Runner shows the template and data as text.

### Canvas and CSS on Windows

Select a result and choose Open web preview for a trusted template. The window uses the installed WebView2 runtime for Canvas, CSS, SVG and browser events. Resize it to test responsive layouts. The preview uses the existing result without repeating the request. From the CLI use `--web-preview 1 --allow-scripts` for the first result. Close the window to finish the command.

```js
pm.visualizer.set(`
  <style>
    body { display: grid; place-items: center; min-height: 90vh; margin: 0 }
    canvas { width: min(90vw, 40rem); aspect-ratio: 2 }
  </style>
  <canvas width="640" height="320" aria-label="Orders per day"></canvas>
  <script>
    pm.getData((err, { orders }) => {
      const ctx = document.querySelector("canvas").getContext("2d")
      ctx.fillStyle = "#187963"
      orders.forEach((value, i) => ctx.fillRect(i * 80, 320, 64, -value * 4))
    })
  </script>
`, { orders: [25, 30, 18, 54, 29, 47, 42, 68] })
```

The window uses a temporary private profile. It blocks network resources, new windows, downloads, permission requests and navigation. Include images and fonts as data URLs. Only script elements from the original template run. Use event listeners in those scripts. Response fields cannot supply scripts or event attributes. Use trusted code since a script can read all data supplied to the visualizer and consume CPU. The normal preview and exported file keep their existing restrictions.

### External JavaScript and CSS

Choose With assets in the desktop result or add `--web-assets assets.json` alongside `--web-preview 1`. The manifest maps exact HTTPS URLs to reviewed local files. The renderer reads files beside the manifest and checks each SHA-256 digest. It never fetches a CDN URL. Up to 32 files and 1 MiB of UTF-8 source fit in one manifest. Use plain filenames ending in `.js` or `.css`. Subdirectories, symlinks, duplicate URLs and unverified files are rejected.

For example, take `dist/chart.umd.min.js` from the Chart.js 4.6.3 npm archive. Keep the original file bytes. Save this manifest beside it.

```json
[
  {
    "url": "https://cdn.jsdelivr.net/npm/chart.js@4.6.3/dist/chart.umd.min.js",
    "file": "chart.umd.min.js",
    "sha256": "aa7281a46b2bee72d57d87f710ff7d4e085b6c44681b0eb79556dd2513c96ea8"
  }
]
```

```js
pm.visualizer.set(`
  <canvas id="chart"></canvas>
  <script src="https://cdn.jsdelivr.net/npm/chart.js@4.6.3/dist/chart.umd.min.js"></script>
  <script>
    pm.getData((err, values) => new Chart(document.getElementById("chart"), {
      type: "bar",
      data: { labels: ["Tea", "Coffee"], datasets: [{ label: "Orders", data: values }] }
    }))
  </script>
`, [18, 27])
```

Map stylesheets the same way using a literal `<link rel="stylesheet" href="https://example.org/theme.css">` in the template. Use self-contained browser bundles. Dynamic imports, nested resource downloads and inline event attributes remain blocked. An approved script sees the preview data. Only approve code you trust.

### Live CLI report

Add `--live-html` to a trusted run with `--allow-scripts`. The CLI prints a private loopback URL and stays open. Open the link in a browser to interact with the current result. The page has Previous, Next, Reset and Close controls. Changing results starts a new visualizer session. No request in the collection is repeated.

```powershell
rustsomnia-run orders.json --origin https://api.example.com --allow-scripts --live-html
```

Keep the link private. Anyone with the link on this machine can read the report until it closes. Use Close or Ctrl+C to stop the server. It also stops after 15 minutes without an interaction. The page runs only the bundled client script. Template code stays in the isolated worker. The server verifies the host, origin and random access key before returning data. For an unattended run, use `--visualizer FILE` to write the static snapshot.

## Packages and datasets

To use `pm.require("npm:my-helper")`, pass `--postman-packages packages.json` with reviewed CommonJS source. Runner only loads modules you supply and the SDK's built-ins. The package file limit is 1 MiB.

```json
{"npm:my-helper":"exports.next = n => n + 1"}
```

### GraphQL and request fields

Runner imports Postman GraphQL bodies with their query, variables and operation name. For JSON GraphQL operations use `pm.request.query` and `JSON.parse(pm.request.variables)`. The response exposes `data`, optional `errors`, and `transport.http` with the HTTP status code and headers.

```js
pm.test("GraphQL result", () => {
    pm.response.to.have.statusCode(200)
    pm.response.to.be.ok
    pm.expect(pm.response.data).to.have.property("item")
})
```

The SDK exposes configured Basic, Bearer and API key fields through `pm.request.auth`. Stored templates remain templates. For example, use `pm.variables.replaceIn(pm.request.auth.parameters().get("token"))` to resolve a Bearer value. URL-encoded and text multipart fields are available on `pm.request.body`.

### Additional HTTP requests

```js
const health = await pm.sendRequest("{{base_url}}/health")
pm.expect(health.code).to.equal(200)
const order = await pm.execution.runRequest("lookup-order", {variables:{id:"42"}})
if (order) pm.expect(order.json()).to.have.property("id")
```

`pm.sendRequest` also accepts a request object and a callback. Runner resolves the URL and checks the origin, method and headers before sending. Write methods require `--allow-writes` in the CLI or confirmation of a desktop selection containing a write. These permissions also apply to edits of `pm.request.method`.

`pm.execution.runRequest` runs a selected HTTP request with its own scripts. A skipped reference returns `null`. Overrides apply to that call. Script variable changes return to the caller. A reference can call `pm.sendRequest` but cannot start another reference. The step shares a budget of ten additional calls across both phases. Each response must fit in 512 KiB of UTF-8. Each worker has a 30-second wall clock limit including HTTP calls.

### Local datasets

Pass `--postman-datasets data.json` to make local tables and saved views available to [dataset scripts](https://learning.postman.com/docs/tests-and-scripts/write-scripts/postman-sandbox-reference/pm-datasets/). Each table is a nonempty array of objects with scalar values.

```json
{
  "shop": {
    "tables": {"items": [{"name": "lime", "price": 3}, {"name": "kiwi", "price": 4}]},
    "views": {"one": "SELECT price FROM items WHERE name = ?"}
  }
}
```

```js
const shop = pm.datasets("shop")
const rows = await shop.executeQuery("SELECT name FROM items WHERE price > ?", [3])
for await (const row of rows.rows) pm.environment.set("fruit", row.name)
const prices = await shop.executeView("one", ["kiwi"])
for await (const row of prices.rows) pm.expect(row.price).to.equal(4)
```

Runner also exposes the current data row through `pm.datasets("runner").executeQuery("SELECT * FROM iteration")`. The worker creates an in-memory SQLite database from the supplied data. Read-only queries support bound parameters and common aggregate, numeric and string functions. Writes, attached databases, extension loading and recursive queries are denied. Use up to 1 MiB of input data and 16 queries per phase. Each result can contain up to 4,096 rows within 256 KiB.

### gRPC messages

The desktop [gRPC Runner](grpc.md#postman-scripts) also offers an On message hook for assertions on each reply, with request and response metadata and message lists.

See [MCP session scripts](mcp.md#session-scripts) for the four connection and call events in the MCP dialog.

For a Kafka producer or a bounded consumer, see [Kafka script checks](kafka.md).

### Collection flow

In a pre-request script, `pm.execution.skipRequest()` skips the current send and its tests. Use `pm.execution.setNextRequest("id-or-name")` in either phase to choose a request in the same selection and iteration. IDs take precedence over names. Unknown and ambiguous destinations fail the step. The last choice wins. Passing `null` finishes the current iteration.

```js
if (pm.response.code === 204) pm.execution.setNextRequest(null)
```

Backward jumps share a budget of 100 additional steps within the 10,000-row run limit. Runner preserves iteration variables across a loop. The desktop and JUnit reports mark skipped steps and number repeat visits separately.

The SDK uses a 64 MiB QuickJS heap, a 3 MiB stack limit and a two-second evaluation budget. To test it after installation, run `cargo test --locked -p insomnia-app --test postman -- --ignored`.

## Built-in APIs without the optional bundle

The worker embeds [QuickJS](https://docs.rs/rquickjs/0.15.0/rquickjs/struct.Runtime.html). Both `pm` and `insomnia` expose the following methods. Each phase has a new context and supports async functions, top-level await and Promise-based tests.

* `test(name, fn)`, `expect(value)`, equality, deep equality, type, property, membership, length, pattern and numeric comparisons.
* `response.code`, numeric `response.status`, `response.responseTime`, `response.text()`, `response.json()`, header access and status assertions.
* `request.method`, template URL, `request.headers` with get, has, all, add, remove and upsert, `request.body.raw` and `request.body.update(text)`. Only before-request code can modify request data.
* `variables`, `collectionVariables` and `environment` share a temporary dictionary with get, set, unset, has, toObject and replaceIn. `iterationData` is read-only. `info` contains requestName, requestId, eventName and iteration.

This API omits package loading, callback tests, timers, additional network requests, files, shell access and dynamic scheduling. Only run code you trust. A worker is a separate process with the current user's OS privileges. It starts with an empty inherited environment and no JavaScript host bindings. The parent waits up to three seconds for worker output between calls and cancels the worker if the run stops. Each evaluation has a 32 MiB engine heap, 384 KiB stack limit and a 500 ms interruption budget. The input and result limits are 8 MiB and 256 KiB. Source is limited to 128 KiB per step and 2 MiB per plan. The built-in runtime requires a complete UTF-8 body within the step capture limit.

Both modes use one fixed HTTP origin. The server, Host, framing headers, `base_url` and row variables cannot be set by a script. File uploads are unavailable. Scripts cannot grant permission to perform writes. A script error fails the request in the report. Test names, script source, console output and exception text stay out of JUnit.
