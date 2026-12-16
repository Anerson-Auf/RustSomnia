[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$DataDirectory,
    [int]$Sample = 1
)
$ErrorActionPreference = 'Stop'
if (Get-Process -Name insomnia-app,Rustsomnia -ErrorAction SilentlyContinue) {
    throw 'Close Rustsomnia before measuring.'
}
$bin = (Resolve-Path -LiteralPath $Binary).Path
$dir = (New-Item -ItemType Directory -Force -Path $DataDirectory).FullName
$info = [Diagnostics.ProcessStartInfo]::new($bin)
$info.UseShellExecute = $false
$info.WorkingDirectory = $dir
$info.Environment['INSOMNIA_NATIVE_DB_PATH'] = (Join-Path $dir 'benchmark.sqlite3')
$watch = [Diagnostics.Stopwatch]::StartNew()
$process = [Diagnostics.Process]::Start($info)
try {
    do {
        $process.Refresh()
        if ($process.HasExited) { throw "Early exit $($process.ExitCode)" }
        if ($watch.Elapsed.TotalSeconds -gt 20) { throw 'Timed out before window title' }
        if ($process.MainWindowTitle -eq 'Rustsomnia') {break}
        [Threading.Thread]::Sleep(2)
    } while ($true)
    $window = $watch.Elapsed.TotalMilliseconds
    if (!$process.WaitForInputIdle(10000)) { throw 'Application did not reach input idle' }
    $idle = $watch.Elapsed.TotalMilliseconds
    [Threading.Thread]::Sleep(5000)
    $process.Refresh()
    if ($process.HasExited) { throw "Early exit $($process.ExitCode)" }
    $result = [PSCustomObject]@{
        Run = $Sample
        WindowMs = [math]::Round($window,1)
        IdleMs = [math]::Round($idle,1)
        WorkingSetMiB = [math]::Round($process.WorkingSet64 / 1MB,2)
        PrivateMiB = [math]::Round($process.PrivateMemorySize64 / 1MB,2)
    }
    $result | Export-Csv -NoTypeInformation -Append -LiteralPath (Join-Path $dir 'results.csv')
    $result | ConvertTo-Json -Compress
} finally {
    $process.Dispose()
}
