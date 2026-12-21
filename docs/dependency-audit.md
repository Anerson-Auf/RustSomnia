# Trace RustSec findings

From the repository root, use Python 3.11 or later with Cargo and cargo-audit installed.

```powershell
python docs/dependency-audit.py
python docs/dependency-audit.py --target x86_64-unknown-linux-gnu
cargo audit --deny warnings
```

The report matches package names and versions in the lockfile against the requested target's Cargo tree. It includes build and development dependencies. A match tells you where to investigate. It cannot establish that the affected code runs in a release binary. A missing match still appears in the audit. The script keeps the audit failure status. Use `--offline` with a current advisory cache and cached crates.

## Removing unmaintained dependencies

Run the audit on the combined lockfile, including optional Kafka support. A clean report only covers the checked revision and the advisory database used for that run.

| Advisory | Dependency change | Regression checks |
| --- | --- | --- |
| [unsafe-libyaml](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) | Use serde-saphyr for both YAML readers and writers, including the v5 exporter. | V5 round trip, redaction and schema diagnostics |
| [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | Use the Jiff-based [Kafka driver](kafka.md) for the optional runner. | Signed milliseconds around the Unix epoch and at both Jiff limits |
| [instant](https://rustsec.org/advisories/RUSTSEC-2024-0384.html) | Update the GPUI components and base together. | Animation timing and reduced motion |
| [paste](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | Forward both component and rav1e macro calls to pastey while the callers require the old package name. | Expand both paste! and item! |
| [pin-utils](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | Use aws-sigv4 1.7.1 with the matching Smithy HTTP and types dependencies. | Request signing, streaming bodies and Kafka IAM |
| [rustls-pemfile](https://rustsec.org/advisories/RUSTSEC-2025-0134.html) | Upgrade the GPUI asset crate to remove the old client path from the resolved graph. | PEM chains and asset loading |
| [rustybuzz](https://rustsec.org/advisories/RUSTSEC-2026-0206.html) | Update both SVG paths with the GPUI components. | SVG text, ligatures and right-to-left labels |
| [ttf-parser](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | Use Fontations read-fonts for GPUI glyph and color table checks. Route Cosmic Text to fontdb 0.24. That release maintains a small subset of the original metadata parser internally. | Missing glyphs, Cyrillic text, emoji, malformed tables and fallback fonts |
| [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | gpui-base 1.1 uses ashpd 0.14 directly and shares zbus 6 with notifications and keyring access. | Linux reduced-motion preferences, file picker, notifications and keyring |

## Check dependency sources

The three unpublished workspace packages in `compat/` replace the implementations of [paste 1.0.15](https://crates.io/crates/paste/1.0.15), [ttf-parser 0.25.1](https://crates.io/crates/ttf-parser/0.25.1) and [fontdb 0.23.0](https://crates.io/crates/fontdb/0.23.0). Their versions identify the upstream APIs and the release archives for source comparison. Each patch implements only the subset RustSomnia needs. Review the local code separately because RustSec checks the registry dependencies.

The three local packages should resolve to pastey 0.2.3, read-fonts 0.47 and fontdb 0.24 respectively. Remove each patch when all its callers accept the new API. The Windows font tests use Segoe UI and Segoe UI Emoji.

```powershell
cargo tree --locked --workspace --all-features --target all -i ashpd
cargo tree --locked --workspace --all-features --target all -i jitpomi-rskafka
cargo tree --locked --target all -p paste -p ttf-parser -p fontdb@0.23.0 --depth 1
cargo test --locked -p paste -p ttf-parser -p fontdb@0.23.0
cargo test --locked -p insomnia-app --features kafka --bin rustsomnia-run --test kafka
```
