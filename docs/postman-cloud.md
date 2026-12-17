# Run a collection from Postman Cloud

Use a Postman API key with access to the selected resources. Supply it to the process as `POSTMAN_API_KEY` through your secret manager. The Runner calls the [Postman API](https://learning.postman.com/api-docs/api-reference/) over HTTPS. Downloads use the account's API quota. The CLI keeps inputs in memory and never uploads changes. The collection's own requests still run against your chosen origin.

## Saved dataset views

Use a trusted installation of the [Postman CLI](https://learning.postman.com/docs/postman-cli/postman-cli-datasets) with a signed-in session. Select the executable and the saved view on the command line. The collection cannot choose an executable, cloud query or credentials.

```powershell
rustsomnia-run collection.json --origin https://api.example.com --allow-scripts --postman-cli C:\Tools\postman.exe --postman-view shop=00000000-0000-4000-abcd-000000000001/orders
```

Replace the example ID and view name. The CLI runs `postman dataset view run orders --dataset ID --json` once before the collection. Scripts can read the snapshot using `await pm.datasets("shop").executeView("orders")` or query the local `rows` table with `pm.datasets("shop").executeQuery(...)`. The external CLI uses its own login. No API key appears in the arguments. The limits are four snapshots, 1 MiB and 4,096 rows each. Only run trusted views. They may query external services.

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
