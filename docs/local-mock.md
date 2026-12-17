# Test a client against a local response

Send a request that returns a complete JSON body up to 64 KiB. Press `Ctrl+Shift+P` and choose `Create local mock from response`. The preview keeps field names and one example per array. Strings become empty strings, numbers become zero and booleans become false. Response headers, cookies and the original URL stay out of the mock.

Review the names of all fields. Some APIs put personal data in object keys. Cancel if the names are sensitive. Select `Start mock`, then `Copy URL`. Any local process with the URL can request the preview.

Use a new GET request with no authentication. The route listens on a random port on 127.0.0.1 and accepts HTTP/1.1 at the generated path. Requests with an Origin header are rejected. The default response is 200 with the preview. Switch to 500 for a fixed JSON error or choose `200 + 1s` for a slow success.

Select `Stop` to close the route. Switching workspaces or closing the app also stops it.
