# Windows release checks

## Tagged Windows releases

Push a fresh lightweight `vMAJOR.MINOR.PATCH` tag at the tip of `main` after committing the matching workspace version and lockfile. The Windows release workflow builds with `--locked` and the checked-in public update key. It saves a Windows x64 artifact for 14 days. A separate job attests the installer, ZIP and update and uploads them to an unpublished GitHub release. Keep the DPAPI signing key on the original Windows account.

After the workflow succeeds, finish from a clean checkout of that same commit in PowerShell 7.4 or newer.

    .\packaging\windows\finish-actions.ps1 -Tag "v$version" -Commit (git rev-parse HEAD)

Set `$version` to the workspace version first. This command verifies the three GitHub attestations against the repository, workflow, tag and commit. It runs Doctor, signs the two binaries, scans all five files with Defender and verifies the draft before making it Latest. The local `Release.ps1` launcher automates these steps. Inno Setup is required only for local packaging.

If a run stops, inspect the workflow and draft. Resume the same tag after resolving the cause. The finalizer accepts matching signatures already uploaded. A mismatched file, unexpected asset or moved branch stops publication. Never move an existing release tag. For an independent check, download the installer and run the following command.

    gh attestation verify .\Rustsomnia-$version-windows-x64-setup.exe --repo Anerson-Auf/RustSomnia --source-ref "refs/tags/v$version" --deny-self-hosted-runners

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
