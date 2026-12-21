# Windows release checks

Run these commands in PowerShell 7.4 or later from the repository root.

    .\packaging\windows\release.ps1
    .\packaging\windows\release.ps1 -Doctor

The first command previews the next version. The second checks the signing key file, Inno Setup, Microsoft Defender, GitHub access, the release commit and the Windows executable. Run it after building and pushing the intended version. An already published version on a different commit will fail the Git check.

Use `-Publish` only on the release machine. It signs the installer and update, hashes the five final files, then scans each one with [Microsoft Defender](https://learn.microsoft.com/en-us/defender-endpoint/command-line-arguments-microsoft-defender-antivirus). A failed scan, missing file or changed digest stops the upload. The script holds the files open for reading during upload and checks the sizes and SHA-256 digests reported by GitHub. A failed final check can leave a public release. Inspect the tag and files before announcing or retrying it.

If a detection occurs, pause distribution. Record the file name, SHA-256, detection and security intelligence version. Check the build machine, source commit and signed files. If a false positive is likely, submit the exact file to [Microsoft for review](https://www.microsoft.com/en-us/wdsi/filesubmission).

## Test without publishing

    .\packaging\windows\tests\release-assets.ps1
    .\packaging\windows\tests\release-assets.ps1 -LiveScan

The first command runs offline with simulated failures. The second uses the installed Defender engine on five harmless temporary files. Both simulate the GitHub upload.
