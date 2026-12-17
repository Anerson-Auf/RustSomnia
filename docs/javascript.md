# JavaScript in Runner

In a request's Checks dialog choose Before request JS or After response JS. Set concurrency to 1. Run asks for consent every time, including in a production environment. The prompt shows the server. Review the code and the selected environment first. Scripts can read enabled variables, request data and response values, and can send these values to the selected server through your requests.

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

## Available APIs

The worker embeds [QuickJS](https://docs.rs/rquickjs/0.15.0/rquickjs/struct.Runtime.html). Both `pm` and `insomnia` expose the following methods. Each phase has a new context and supports async functions, top-level await and Promise-based tests.

* `test(name, fn)`, `expect(value)`, equality, deep equality, type, property, membership, length, pattern and numeric comparisons.
* `response.code`, numeric `response.status`, `response.responseTime`, `response.text()`, `response.json()`, header access and status assertions.
* `request.method`, template URL, `request.headers` with get, has, all, add, remove and upsert, `request.body.raw` and `request.body.update(text)`. Only before-request code can modify request data.
* `variables`, `collectionVariables` and `environment` share a temporary dictionary with get, set, unset, has, toObject and replaceIn. `iterationData` is read-only. `info` contains requestName, requestId, eventName and iteration.

This API omits package loading, callback tests, timers, additional network requests, files, shell access and dynamic scheduling. Only run code you trust. A worker is a separate process with the current user's OS privileges. It starts with an empty inherited environment and no JavaScript host bindings. The parent enforces a three-second timeout and cancels the worker if the run stops. Each evaluation has a 32 MiB engine heap, 384 KiB stack limit and a 500 ms interruption budget. The input and result limits are 8 MiB and 256 KiB. Source is limited to 128 KiB per step and 2 MiB per plan. Response scripts require a complete UTF-8 body within the step capture limit.

Scripted runs use one fixed HTTP origin. The address, method, Host, framing headers, `base_url` and row variables cannot be set by a script. File uploads are unavailable. Scripts cannot grant permission to perform writes. A script error fails the request in the report. Test names, script source, console output and exception text stay out of JUnit.
