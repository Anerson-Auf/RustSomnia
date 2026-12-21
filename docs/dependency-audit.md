# Trace RustSec findings

From the repository root, use Python 3.11 or later with Cargo and cargo-audit installed.

```powershell
python docs/dependency-audit.py
python docs/dependency-audit.py --target x86_64-unknown-linux-gnu
cargo audit --deny warnings
```

The report matches package names and versions in the lockfile against the requested target's Cargo tree. It includes build and development dependencies. A match tells you where to investigate. It cannot establish that the affected code runs in a release binary. A missing match still appears in the audit. The script keeps the audit failure status. Use `--offline` with a current advisory cache and cached crates.

## Tracking unmaintained dependencies

The lockfile includes optional Kafka support. The registry releases currently bring in three packages that RustSec marks as unmaintained. `cargo audit --deny warnings` reports these even when it finds no known vulnerabilities.

| Advisory | Callers | Regression checks |
| --- | --- | --- |
| [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | The optional Kafka runner converts Jiff timestamps to the UTC type used by rskafka 0.6.0. | Signed milliseconds around the Unix epoch and at both Jiff limits |
| [paste](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | gpui-component and rav1e require paste 1.0. | Build the UI and image codecs |
| [ttf-parser](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | GPUI, its WGPU renderer and fontdb 0.23 use ttf-parser 0.25. | Check glyph lookup, color fonts and fallback fonts |

## Previous dependency changes

| Advisory | Dependency change | Regression checks |
| --- | --- | --- |
| [unsafe-libyaml](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) | Use serde-saphyr for both YAML readers and writers, including the v5 exporter. | V5 round trip, redaction and schema diagnostics |
| [instant](https://rustsec.org/advisories/RUSTSEC-2024-0384.html) | Update the GPUI components and base together. | Animation timing and reduced motion |
| [pin-utils](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | Use aws-sigv4 1.7.1 with the matching Smithy HTTP and types dependencies. | Request signing, streaming bodies and Kafka IAM |
| [rustls-pemfile](https://rustsec.org/advisories/RUSTSEC-2025-0134.html) | Upgrade the GPUI asset crate to remove the old client path from the resolved graph. | PEM chains and asset loading |
| [rustybuzz](https://rustsec.org/advisories/RUSTSEC-2026-0206.html) | Update both SVG paths with the GPUI components. | SVG text, ligatures and right-to-left labels |
| [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | gpui-base 1.1 uses ashpd 0.14 directly and shares zbus 6 with notifications and keyring access. | Linux reduced-motion preferences, file picker, notifications and keyring |

## Check dependency sources

Run these checks across all targets to include the Linux portal and optional Kafka client. Cargo.lock records a crates.io source and checksum for every package outside the workspace.

```powershell
cargo tree --locked --workspace --all-features --target all -i ashpd
cargo tree --locked --workspace --all-features --target all -i chrono
cargo tree --locked --workspace --all-features --target all -i paste
cargo tree --locked --workspace --all-features --target all -i ttf-parser
cargo test --locked -p insomnia-app --features kafka --bin rustsomnia-run --test kafka
```
