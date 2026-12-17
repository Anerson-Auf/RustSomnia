# Windows desktop startup comparison

[Raw samples](windows-clients.csv) include a warm-up pair and five measured pairs. The order alternated between pairs. Each launch used a new local profile, with no imported requests or signed-in account. Both clients ran on the same Windows 11 x64 machine, build 26300, with an AMD Ryzen 9 9950X3D.

## Builds

- [RustSomnia 0.2.5](https://github.com/Anerson-Auf/RustSomnia/commit/7e871434dfe35a227005e2b2dff5fba450949bce), built with Rust 1.96.0 using `cargo build --release --locked -p insomnia-app`.
- [Insomnia 13.5.0](https://github.com/Kong/insomnia/releases/tag/core%4013.5.0), signed Windows desktop binary from `Insomnia.Core-13.5.0.exe`. The package was extracted without installing. Timing starts at the packaged launcher and includes its children. The installer SHA-256 was `492ea782ead45767fdfa33dba02f23ba5dd9f57ccf241eeafa019a49adcd2388`.

## Measurement procedure

1. Close both clients. Use a disposable Windows profile. Insomnia can register its URL handler on startup.
2. For every launch, create fresh profile, temporary and application data directories. Point `INSOMNIA_NATIVE_DB_PATH` at a new SQLite file and `INSOMNIA_DATA_PATH` at an empty directory. Use the same directory for Insomnia’s `--user-data-dir`.
3. Set the HTTP and HTTPS proxies to an unused loopback port. Pass `--disable-background-networking` and the same proxy via `--proxy-server` to Insomnia. Leave both clients at their default opening screens.
4. Use a new inactive Windows desktop per launch. Start a monotonic timer immediately before creating the process suspended. Assign the process to a Windows job and resume it. Poll windows on that desktop every 2 ms. Record `WindowMs` when a visible window belonging to the job reaches at least 600 by 400 pixels. Record `IdleMs` when `WaitForInputIdle` returns for the window owner.
5. Five seconds later, verify that the application window is still present and its title identifies the expected client. Count the processes in the job and sum their working sets and private bytes. Divide bytes by 1,048,576 to report MiB. Stop the test job and wait two seconds before the next launch.
6. Discard run 0 for each client. Sort runs 1 through 5 separately for each metric and take the middle value.

| Metric | RustSomnia median (range) | Insomnia median (range) |
| --- | ---: | ---: |
| Window detected, ms | 178.8 (166.1 to 202.5) | 1,439.1 (1,173.0 to 1,502.5) |
| Input idle, ms | 178.8 (166.2 to 202.5) | 1,439.3 (1,173.1 to 1,502.5) |
| Processes | 1 (1 to 1) | 7 (7 to 7) |
| Working set, MiB | 72.71 (72.61 to 72.84) | 1,039.04 (1,034.92 to 1,040.84) |
| Private bytes, MiB | 133.50 (133.38 to 133.82) | 881.84 (878.36 to 882.40) |

The two applications show different initial screens. Window detection can precede usable controls. Summed working sets may count shared pages more than once. Private bytes measure committed private memory, some of which may be outside physical RAM. Loaded collections, network latency and returning users need separate measurements.

The [older RustSomnia-only test](windows-startup.md) reused a workspace and detected the window by title. Its figures use a different procedure.
