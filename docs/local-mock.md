# Test a client against a local response

Send a request that returns a complete JSON body up to 64 KiB. Press `Ctrl+Shift+P` and choose `Create local mock from response`. The preview keeps field names and one example per array. Strings become empty strings, numbers become zero and booleans become false. Response headers, cookies and the original URL stay out of the mock.

Review the names of all fields. Some APIs put personal data in object keys. Cancel if the names are sensitive. Select `Start mock`, then `Copy URL`. Any local process with the URL can request the preview.

Use a new request with no authentication. The server listens on a random port on 127.0.0.1. Requests must include the generated URL prefix, exactly one matching Host and no Origin. Use HTTP/1.1 with a Content-Length for bodies up to 64 KiB. Choose 500 for a fixed JSON error or +1s to delay each route.

## Routes

Open `Edit local mock routes` to try three routes on one port. Append the route path to the copied URL. Use only synthetic data.

1. GET `/orders?preview=1` returns an empty list with the X-Mock header.
2. POST a JSON object such as `{"total":7}` to `/orders`. The mock assigns a numeric ID.
3. GET `/orders/1` to read the first record. Reset data clears all records and restarts the counter. Stop closes the server and discards all state.

Edit the JSON array before starting. The first matching rule wins. Use GET, POST, PUT, PATCH or DELETE, a path with optional placeholders and an optional map of required query parameters. For fixed responses set `status`, `body` and `headers`. Allowed headers include custom X- names, Retry-After, ETag and Content-Language. The create and read actions share up to 256 records or 1 MiB per session.

To generate routes, paste an OpenAPI document over the example array and select Use OpenAPI examples. It takes the first inline JSON example with a numeric status per operation. Review all values before starting. This action preserves the examples as written. External examples are never fetched.
