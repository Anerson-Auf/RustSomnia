# Response checks

Request Runner builds one `insomnia_plugin_host::Checks` per run and shares it with workers and retries. The first failing check supplies a short label for the results list. Exports keep the existing success flag.

To add a check, implement `ResponseCheck` and register it with `checks.add(...)` when building the plan. For example, a check for endpoints that should return no body can enforce the status code.

```rust
use insomnia_plugin_api::{ResponseCheck, ResponseMeta};

struct RequireNoContent;

impl ResponseCheck for RequireNoContent {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
        (response.status != 204).then_some("Expected 204 No Content")
    }
}
```

Checks receive a status and an optional media type without parameters. The host passes no URLs, credentials, other headers or payloads. Register only trusted, compiled-in code. It runs in the application process without a sandbox.
