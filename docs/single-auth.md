# Send once with credentials

Open the HTTP request, check its URL, headers, parameters and body, and remove any existing authentication. Choose `Send once with Digest, NTLM, AWS or OAuth 1.0` from `Ctrl+Shift+P`. The dialog takes a snapshot of the resolved request. Select a scheme, enter the credentials and confirm the method and server. Close the dialog before changing the request.

- Digest prefers SHA-256 or SHA-512-256 over legacy MD5. It never falls back to Basic. For methods other than GET and HEAD, RustSomnia asks the same URL for a Digest challenge with a bodyless HEAD first. The endpoint must return a 401 challenge to HEAD. Only then is the original request sent, once. A second 401 ends the exchange.
- NTLM uses WinHTTP on Windows with an explicit username and password. Enter a domain-qualified name such as `EXAMPLE\fixture` when required. A final 401 ends the attempt. Check the credentials before sending again.
- AWS Signature V4 takes an access key ID, secret, region and service name. Temporary credentials also need a session token. Use the service name `s3` for S3 object keys. The signer preserves repeated slashes and includes the SHA-256 payload hash.
- OAuth 1.0 signs with HMAC-SHA1. Supply the consumer and token pairs. Query and form fields participate in the signature.

The dialog connects directly over HTTPS. For development it also accepts HTTP on a literal loopback IP. Use dummy data there. The dialog bypasses workspace proxies, custom certificates, cookies and history, and stops on redirects. A server may echo credentials in its response. Close the dialog to clear the form and result.

The body may be text, JSON or a URL-encoded form. Input and output bodies are limited to 1 MiB. Responses must be UTF-8. An authentication handshake may perform more than one HTTP exchange. Cancel requests a local stop. It cannot undo work already accepted by a server.

## Check the NTLM exchange on Windows

The regular Windows tests cover a final 401 and an initial NTLM negotiation. For the complete exchange, use a Python virtual environment with `pyspnego` installed. Set `RUSTSOMNIA_TEST_PYTHON` to its Python executable or activate the environment. From the repository root run `cargo test --locked -p insomnia-advanced-auth --test ntlm -- --ignored`.

The test starts an HTTP server on an ephemeral loopback port and creates a disposable account in a temporary directory. It checks successful authentication, one rejection for an incorrect password, a redirect and a JSON POST. It requires no domain account.
