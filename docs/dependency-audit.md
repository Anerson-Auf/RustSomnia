# Trace RustSec findings

From the repository root, use Python 3.11 or later with Cargo and cargo-audit installed.

```powershell
python docs/dependency-audit.py
python docs/dependency-audit.py --target x86_64-unknown-linux-gnu
cargo audit --deny warnings
```

The report matches package names and versions in the lockfile against the requested target's Cargo tree. It includes build and development dependencies. A match tells you where to investigate. It cannot establish that the affected code runs in a release binary. A missing match still appears in the audit. The script keeps the audit failure status. Use `--offline` with a current advisory cache and cached crates.

## Removing unmaintained dependencies

The exact set depends on the branch. Run the audit on the combined lockfile, including optional Kafka support. A clean report only covers the checked revision and the advisory database used for that run.

| Advisory | Dependency change | Regression checks |
| --- | --- | --- |
| [unsafe-libyaml](https://rustsec.org/advisories/RUSTSEC-2024-0449.html) | Use serde-saphyr for both YAML readers and writers, including the v5 exporter. | V5 round trip, redaction and schema diagnostics |
| [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | Standalone GPUI and its components use newer time APIs. The optional Kafka feature also needs the Jiff revision of rskafka. | Scheduling and Kafka timestamps before and after the Unix epoch |
| [instant](https://rustsec.org/advisories/RUSTSEC-2024-0384.html) | Update the GPUI components and base together. | Animation timing and reduced motion |
| [paste](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | Forward both component and rav1e macro calls to pastey while the callers require the old package name. | Expand both paste! and item! |
| [pin-utils](https://rustsec.org/advisories/RUSTSEC-2026-0441.html) | Use aws-sigv4 1.7.1 with the matching Smithy HTTP and types dependencies. | Request signing, streaming bodies and Kafka IAM |
| [rustls-pemfile](https://rustsec.org/advisories/RUSTSEC-2025-0134.html) | Upgrade the GPUI asset crate to remove the old client path from the resolved graph. | PEM chains and asset loading |
| [rustybuzz](https://rustsec.org/advisories/RUSTSEC-2026-0206.html) | Update both SVG paths with the GPUI components. | SVG text, ligatures and right-to-left labels |
| [ttf-parser](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | Use Fontations read-fonts for GPUI glyph and color table checks. Route Cosmic Text to fontdb 0.24. That release maintains a small subset of the original metadata parser internally. | Missing glyphs, Cyrillic text, emoji, malformed tables and fallback fonts |
| [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | Use zbus 6 for notifications, keyring access and portal settings. Forward the ashpd 0.13 settings API required by gpui-base to ashpd 0.14. | Linux reduced-motion preferences, file picker, notifications and keyring |

## Check the implementation behind each name

The portal, macro and font changes use private adapters in `compat/` while upstream callers require older APIs. The local package names in Cargo.lock can match the old registry names. Check their source paths and actual dependencies with Cargo. Inspect the adapter code separately because RustSec cannot assess local implementations.

```powershell
cargo tree --locked --workspace --all-features --target all -i zbus
cargo tree --locked --target all -p paste
cargo tree --locked --target all -p ttf-parser
cargo test --manifest-path compat/paste/Cargo.toml
cargo test --manifest-path compat/ttf-parser/Cargo.toml
```

With the adapters applied, expect zbus 6, pastey and read-fonts respectively. The Windows font tests read Segoe UI and Segoe UI Emoji. After upstream updates, remove each patch once all callers accept the new API. Recheck Cargo.lock and run the relevant tests before dropping the adapter.
