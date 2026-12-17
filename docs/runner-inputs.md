# Run requests with test data

Prepare a UTF-8 CSV with a header row or a JSON array with the same keys in each object.

```csv
sku,quantity
PEN-04,2
NB-12,1
```

```json
[{"sku":"PEN-04","quantity":2},{"sku":"NB-12","quantity":1}]
```

1. Open Runner and choose CSV / JSON. Use the arrows to inspect each column and row. Reveal shows the current cell only.
2. Map each column to a unique variable name. For instance, change `product code` to `sku`. Reference it as `{{row.sku}}` in the saved request. Substitution is literal. Check the data and apply any encoding required by your endpoint.
3. Review the selected requests and iteration count. With two requests, two rows and three iterations, Runner will schedule twelve requests. Choose concurrency 1 for strict order. Writes and production runs still use the existing confirmation.
4. Results include the input row number. Retry failed uses the original row for each failed request, including after another retry. It never schedules a successful request as part of that retry.

Data stays with the current Runner. Closing the idle Runner drops the file data. Row values are marked secret, do not overwrite ordinary unprefixed environment variables and are omitted from CSV and JSON reports. A server may echo them in its response.

Use at most 4 MiB, 10,000 rows, 64 columns, 100,000 cells and 16 KiB per value. JSON values must be strings, numbers or booleans. Keep input variables out of the server address. The existing limit of 10,000 requests applies to the whole run.
