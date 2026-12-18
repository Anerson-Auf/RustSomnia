# Run a collection from Postman Cloud

Use a Postman API key with access to the selected resources. Supply it to the process as `POSTMAN_API_KEY` through your secret manager. The Runner calls the [Postman API](https://learning.postman.com/api-docs/api-reference/) over HTTPS. Downloads use the account's API quota. The run and list commands keep inputs in memory. The desktop sync panel and the sync command can upload edits. The collection's own requests still run against your chosen origin.

## Desktop sync

Open the command palette and select `Postman Cloud`. Enter a session key in the masked field or leave it empty to use `POSTMAN_API_KEY`. Paste a manifest into the editor or open a JSON file. Set the region to `us` or `eu` and enter a collection UID. The other resources are optional.

1. Choose a new mirror in a private folder or open an existing mirror for this manifest. Both the mirror and the adjacent `.base` file contain plaintext shared values. Keep them out of source control.
2. Select `Preview changes`. Choose a side for each conflict. The panel recalculates the plan with those choices. A fresh preview clears all choices.
3. Check each direction before selecting `Apply changes`. Uploads and removals require separate permission. A change to either copy or the baseline invalidates the plan.
4. Use `Edit mirror` to change the local JSON without a network call. Keep the binding and IDs intact. Save locally, then preview and apply again to publish. The mirror stays separate from your RustSomnia workspace. Sync never executes collection scripts.
5. After a successful pass, optionally enable uploads and select `Start auto sync`. The first poll follows in five minutes. Conflicts, cloud removals and errors pause polling. Reopen the panel from the status bar to review changes.

Closing the panel while auto sync is active keeps the session key in memory. Stop auto sync and close the panel, switch workspaces or quit to discard the session. Polls use the account API quota. The same API limits and concurrent write risks described below apply to the desktop.

## Two-way sync

Use a private directory outside source control. The editable mirror and its `.base` file contain collection data, scripts and shared variables in plain text. Protect both as secrets. The API key comes from the environment. The command never executes the downloaded scripts.

```powershell
rustsomnia-run --postman-sync cloud.json shop.json
rustsomnia-run --postman-sync cloud.json shop.json --apply
rustsomnia-run --postman-local shop.json --origin https://api.example.com
```

The first command previews the changes. The second saves the selected collection, environment, workspace globals and team packages. The third runs the local copy without a Postman account connection. The collection still sends requests to the specified origin. Review its scripts before adding `--allow-scripts`.

Edit `resources` in the mirror. Keep `binding`, the original item IDs and the adjacent `.base` file intact. Use a new path when changing the manifest. Collection items and responses merge by ID, variables by key. Unidentified arrays such as script lines merge as one value. A changed field on both sides stops the run before uploading. Inspect both copies and pass `--resolve local` or `--resolve remote` for conflicting values. Conflicting order changes use the chosen array. Run without `--apply` to preview the decision.

```powershell
rustsomnia-run --postman-sync cloud.json shop.json --apply --allow-writes
rustsomnia-run --postman-sync cloud.json shop.json --apply --allow-writes --watch 300
```

To resolve each conflict independently, repeat `--resolve` with `collection`, `environment`, `globals` or the package alias from the manifest. The following preview keeps local collection edits and cloud environment edits where both sides touched the same value. Unresolved conflicts block all writes. Use either one global choice or named choices. Watch mode requires manual conflict review.

```powershell
rustsomnia-run --postman-sync cloud.json shop.json --resolve collection=local --resolve environment=remote
```

Uploads require `--allow-writes`. Review removals before adding `--allow-deletions`. Sync updates existing resources only. It never deletes a cloud collection, workspace or environment. Team packages support changes to the script and description. The command does not upload Local Vault values, run-time edits made by scripts or dataset rows.

Watch polls at the requested interval in seconds, from 30 to 86400. Stop with Ctrl+C. Errors or conflicts stop polling. A lock prevents two writers from syncing the same path. Each pass reads every selected resource. Uploads recheck the remote content, use a strong ETag when available and fetch the result again. Without a conditional write, a concurrent edit between the last read and write may still be lost. There is no transaction across Postman resources. After an interrupted pass review the plan again. The baseline advances only after every write has been confirmed.

## Find resource IDs

Use `--postman-list` to print one page of JSON. Add `--region eu` for EU workspaces. Each command makes a single read-only API call. Names and IDs may be private. The catalog excludes environment values, package code and monitor logs.

```powershell
rustsomnia-run --postman-list workspaces
rustsomnia-run --postman-list collections --workspace WORKSPACE_ID
rustsomnia-run --postman-list environments --workspace WORKSPACE_ID
rustsomnia-run --postman-list packages
rustsomnia-run --postman-list monitors --workspace WORKSPACE_ID
rustsomnia-run --postman-list mocks --workspace WORKSPACE_ID
```

Use the workspace `id`, collection and environment `uid`, and package `id` in the manifest below. Repeat with `--offset` and the returned `nextOffset` for additional collections. For workspaces, packages and monitors, pass `nextCursor` as `--cursor`. Listing monitors and mocks does not trigger a run or call a mock server.

## Saved dataset views

Use a trusted installation of the [Postman CLI](https://learning.postman.com/docs/postman-cli/postman-cli-datasets) with a signed-in session. Select the executable and the saved view on the command line. The collection cannot choose an executable, cloud query or credentials.

```powershell
rustsomnia-run collection.json --origin https://api.example.com --allow-scripts --postman-cli C:\Tools\postman.exe --postman-view shop=00000000-0000-4000-abcd-000000000001/orders
```

Replace the example ID and view name. The CLI runs `postman dataset view run orders --dataset ID --json` once before the collection. Scripts can read the snapshot using `await pm.datasets("shop").executeView("orders")` or query the local `rows` table with `pm.datasets("shop").executeQuery(...)`. The external CLI uses its own login. No API key appears in the arguments. The limits are four snapshots, 1 MiB and 4,096 rows each. Only run trusted views. They may query external services.

Repeat `--postman-view` with the same alias and dataset ID to load multiple saved views. Runner checks the origin, timeout, concurrency, report paths, sandbox archive and view bindings before requesting a snapshot. Each call to `executeView` uses its own snapshot. SQL table names follow the argument order for that alias, starting with `rows`, then `rows_2`, `rows_3` and `rows_4`.

```powershell
rustsomnia-run collection.json --origin https://api.example.com --allow-scripts --postman-cli C:\Tools\postman.exe --postman-view shop=00000000-0000-4000-abcd-000000000001/orders --postman-view shop=00000000-0000-4000-abcd-000000000001/products
```

```js
const shop = pm.datasets("shop")
const products = await shop.executeView("products")
const orders = await shop.executeQuery("SELECT title FROM rows JOIN rows_2 ON rows.product = rows_2.id")
```

## Collection manifest

Save a local manifest as `cloud.json`. Replace the IDs with your own. Only the collection ID is required.

```json
{
  "region": "us",
  "collection": "collection-uid",
  "environment": "environment-uid",
  "globals": "workspace-id",
  "packages": {
    "@shop/price": "package-id"
  }
}
```

```powershell
rustsomnia-run --postman-cloud cloud.json --origin https://api.example.com --allow-scripts
```

- Choose `eu` for the EU API. No custom API server, redirects or ambient proxies are allowed.
- Review the current collection and [team packages](https://learning.postman.com/api-docs/api-reference/packages/get-package) before allowing scripts. They can change in the cloud between runs. The CLI loads the current scripts for the named package IDs. The manifest maps each `pm.require` name to one package.
- Install the [Postman sandbox](javascript.md#postman-sandbox) for packages and scoped variables. Global variables use the workspace ID. Enabled environment values override collection and global values. A local `--env-file` takes precedence. The CLI fixes `base_url` to `--origin`.
- For offline use, supply an exported globals file with `--postman-globals FILE` alongside a local collection. Local CommonJS files are supported through `--postman-packages`.
- [Postman Local Vault](https://learning.postman.com/docs/use/postman-vault/manage-vault-secrets/) stays on its owner's device. To provide a value from the environment, add `--vault-env demo=MY_TEST_SECRET`. Repeat for each allowed name. Read with `await pm.vault.get("demo")`. Script changes expire after each iteration. Scripts can send values to the selected origin. Keep secrets out of the manifest. The CLI rejects a vault binding to `POSTMAN_API_KEY`.
