# Send once with credentials

Open the HTTP request, check its URL, headers, parameters and body, and remove any existing authentication. Choose `Send once with Digest, NTLM, AWS or OAuth 1.0` from `Ctrl+Shift+P`. The dialog takes a snapshot of the resolved request. Select a scheme, enter the credentials and confirm the method and server. Close the dialog before changing the request.

- Digest negotiates a server challenge through libcurl. Available algorithms depend on the platform.
- NTLM uses WinHTTP on Windows with an explicit username and password. Use a domain-qualified name if required.
- AWS Signature V4 takes an access key ID, secret, region and service name. Temporary credentials also need a session token.
- OAuth 1.0 signs with HMAC-SHA1. Supply the consumer and token pairs. Query and form fields participate in the signature.

The dialog connects directly over HTTPS. For development it also accepts HTTP on a literal loopback IP. Use dummy data there. The dialog bypasses workspace proxies, custom certificates, cookies and history, and stops on redirects. A server may echo credentials in its response. Close the dialog to clear the form and result.

The body may be text, JSON or a URL-encoded form. Input and output bodies are limited to 1 MiB. Responses must be UTF-8. An authentication handshake may perform more than one HTTP exchange. Cancel requests a local stop. It cannot undo work already accepted by a server.
