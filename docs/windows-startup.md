# Measuring startup on Windows

The [six recorded launches](startup.csv) used RustSomnia 0.1.0 at [`4dc9626`](https://github.com/Anerson-Auf/RustSomnia/commit/4dc9626ac77c627b016b598647457cc65bdd5862), built with Rust 1.96.0 for `x86_64-pc-windows-msvc`. The test ran on Windows 11 build 26300 with an AMD Ryzen 9 9950X3D, eight logical processors available and about 62 GiB of RAM visible to Windows.

Run 0 created the database and warmed the file cache. Each of runs 1 through 5 started a new process with the same empty workspace. The README reports the median and range of those five runs.

| CSV field | How it was measured |
| --- | --- |
| `WindowMs` | Time from starting the process until its main window title was `Rustsomnia`. The script waits 2 ms between polls. |
| `IdleMs` | Elapsed time after the titled window is detected and `WaitForInputIdle` returns. |
| `WorkingSetMiB` | Physical memory mapped into the process, including shared pages, sampled five seconds after input idle. |
| `PrivateMiB` | Private committed memory sampled at the same time. It can include pages outside the working set. |

Window detection gives a repeatable startup milestone. First paint and request latency require separate measurements.

## Repeat the run

Close RustSomnia and build the executable from the repository root in PowerShell 7. The script uses a separate database under a new temporary directory. Leave the workspace empty. Close the app after each sample appears.

```powershell
cargo build --release --locked -p insomnia-app
$dir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
foreach ($run in 0..5) {
    ./docs/measure-startup.ps1 -Binary ./target/release/insomnia-app.exe -DataDirectory $dir -Sample $run
    Get-Process -Name insomnia-app -ErrorAction SilentlyContinue | Wait-Process
}
Import-Csv (Join-Path $dir 'results.csv')
```
