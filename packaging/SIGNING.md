# Windows release signing and verification

## Why private test builds are unsigned

Ordinary Windows builds produce an unsigned NSIS installer for testing. Windows can display an unknown publisher when starting Setup. Production signing uses a separate, protected workflow for approved builds. The trusted signing key stays outside the source tree and ordinary CI jobs.

## Build and release paths

For a push, pull request or unsigned manual build, look for the `spaceclarity-windows-x64-setup` artifact in the Windows workflow. Its ZIP wrapper contains the setup executable. The installer sets up the application, editable languages, translation tutorial, example report, offline help, notices and licence files for all Windows accounts.

The verified Actions artifact `spaceclarity-signed-x64-setup` contains a single Authenticode-signed and timestamped setup executable. The installed application is also signed and timestamped. A maintainer can attach the verified installer to a GitHub Release separately.

For a downloadable release, provide the complete corresponding source for that build alongside the binary at no additional charge. Include the build scripts, interface definitions and required dependency sources. The signed binary package alone does not contain that source.

## One-time configuration

1. Protect the default branch, including the installer recipe, the workflows and their verification scripts. Restrict the `windows-signing` environment to that branch, require an independent reviewer and prevent self-approval.
2. Restrict the `spaceclarity-signing` runner group to `.github/workflows/sign-windows.yml` at the protected branch. Provision isolated Windows runners with PowerShell 7, Windows SDK SignTool on PATH, 7-Zip in its standard Program Files directory, NSIS 3.11 or later and an Actions runner supporting Node 24. Keep the packaging tools and their directories under administrator control. Keep this group unavailable to normal CI and pull requests. Leave signing disabled if those restrictions are unavailable.
3. Use a publicly trusted code-signing certificate in the runner account's `CurrentUser\My` store. Its hardware-backed, non-exportable key must support unattended Authenticode and detached CMS signing. Put its 40-character SHA-1 thumbprint in the `windows-signing` environment variable `SIGNING_CERT_SHA1`. SignTool uses this value to select the certificate. File digests use SHA-256.
4. Independently confirm the SHA-256 fingerprint of the publisher's DER certificate. Set the repository Actions variable `RELEASE_SIGNER_SHA256` to those 64 hex characters without separators. Publish the same fingerprint through an authenticated channel separate from the downloads. Update both pins when rotating the certificate. Never put a private key in source, CI variables or artifacts.

## Manual checks and release

**Native Windows checks.** The Windows workflow requires the named registry and access-token tests to pass. To exercise the Windows Shell in an unsigned build, enable `run_recycle_fixture` in the manual workflow. Signed release builds always require this step. On a disposable Windows runner, two tests recycle a synthetic file and an entire synthetic folder. Neither test empties the bin. The step requires a working Recycle Bin and fails if a named check is missing, skipped or unsuccessful. The additional [interactive checks](../docs/WINDOWS-VERIFICATION.md) cover real sign-in, consent and restoration.

**Release.** Dispatch the Windows workflow from the protected default branch and enable `sign_release`. Review the commit before authorising the protected signing job.

The build uploads the tested setup executable. The signer checks its SHA-256 digest, extracts the application and documents with 7-Zip, and compares each file with the original build hashes. It signs and timestamps the application, signs the manifest, then rebuilds Setup using the NSIS recipe from the approved commit and signs and timestamps Setup itself. The signing worker never launches the downloaded installer or its application.

A fresh hosted Windows runner checks the signed installer against the expected publisher, timestamp and hash. It extracts the delivered files, independently verifies the app signature and signed manifest, then tests installation, repair and uninstallation. Only setup executables and the detached checksum attestation pass between jobs as artifacts. The final download contains the verified installer. See the [Windows workflow](../.github/workflows/windows.yml) and [signing workflow](../.github/workflows/sign-windows.yml).

## Verify a downloaded release

On Windows, open the downloaded setup file’s **Properties → Digital Signatures**, select its signature, and open **Details**. Check the signature status and timestamp. Compare the signer’s certificate fingerprint with the value provided by the publisher through an independent channel. In PowerShell 7, these commands display the signature status, signer and SHA-256 fingerprint.

```powershell
$sig = Get-AuthenticodeSignature -LiteralPath '.\SpaceClarity-0.14.6-Windows-x64-Setup.exe'
$sig | Select-Object Status, StatusMessage, SignerCertificate, TimeStamperCertificate
if ($sig.Status -ne 'Valid' -or !$sig.TimeStamperCertificate) { throw 'Expected a valid timestamped signature.' }
$sig.SignerCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256)
```

After verifying Setup, run it and approve the administrator prompt. Open SpaceClarity from Start or the desktop shortcut as your usual Windows account. **About → Open Help** opens the installed offline guide. The licence link opens the local GPLv3 HTML page. Settings, history and saved reports go in `Data\<SID>` under the installation folder. Run `whoami /user` to find the SID for the account running the app.
