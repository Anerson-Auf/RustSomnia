# Trace RustSec findings

From the repository root, use Python 3.11 or later with Cargo and cargo-audit installed.

```powershell
python docs/dependency-audit.py
python docs/dependency-audit.py --target x86_64-unknown-linux-gnu
cargo tree --locked --workspace --all-features --target all -i rustls-pemfile
```

The report matches package names and versions in the lockfile against the requested target's Cargo tree. It includes build and development dependencies. A match tells you where to investigate. It cannot establish that the affected code runs in a release binary. A missing match still appears in the audit. The script keeps the audit failure status. Use `--offline` with a current advisory cache and cached crates.

## Removing unmaintained dependencies

The exact set depends on the branch. Check every direct parent before changing a feature. Adding another dependency with a similar API leaves existing edges intact.

| Advisory | Why it appears and what to change | Regression checks |
| --- | --- | --- |
| [unsafe-libyaml](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) | Replace all `serde_yaml_ng` readers and writers with the already locked `serde-saphyr`. Check the v5 exporter as well as the importer. | V5 round trip, redaction, schema diagnostics and mock examples |
| [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | GPUI, its scheduler and components need a coordinated date API change. Kafka also uses dates in the app and rskafka. Evaluate `time` for timestamp conversion in each parent. | Calendar and time zones, scheduling, Kafka record timestamps |
| [instant](https://rustsec.org/advisories/RUSTSEC-2024-0384.html) | Move both gpui-base and gpui-component timers to `web-time` or platform clocks. Both dependencies are unconditional. | Animation timers and elapsed time |
| [paste](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | Replace macro use in gpui-component and rav1e, for example with `pastey`. Disabling an image codec alone leaves the component dependency. | Component expansion and image decoding |
| [pin-utils](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | AWS signing pulls in aws-smithy-http and aws-smithy-types. Both declare pin-utils. Replace local pinning with `core::pin::pin!` upstream and remove both dependency declarations. | AWS request signatures, streaming bodies and Kafka IAM |
| [rustls-pemfile](https://rustsec.org/advisories/RUSTSEC-2025-0134.html) | gpui-kit-assets selects gpui-pre-reqwest on the wasm family. That client declares the PEM reader on non-wasm32 targets. Cargo resolves both paths into the lockfile. The client can use `rustls-pki-types` directly. | Native roots and PEM chains, wasm asset build |
| [rustybuzz](https://rustsec.org/advisories/RUSTSEC-2026-0206.html) | Both usvg lines enable text via resvg. Migrate shaping to `harfrust` in both paths. | SVG text, ligatures, right-to-left labels |
| [ttf-parser](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | Migrate fontdb, GPUI and the shaping path together. Evaluate `skrifa` for font access. | Font fallback, variable fonts and SVG rendering |
| [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | Linux portals, notifications and keyring access use ashpd, notify-rust and oo7. All three paths must adopt the integrated names, wire types and macros in zbus 6. Check oo7 for direct zvariant use. | Linux file picker, notifications and keyring round trips |

Re-run the report after each change. Confirm the old node is gone with `cargo tree --locked --workspace --all-features --target all` and check the lockfile diff for unintended changes.
