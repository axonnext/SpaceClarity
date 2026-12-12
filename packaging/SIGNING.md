# Windows release signing and verification

## Why private test builds are unsigned

Ordinary Windows builds produce an unsigned NSIS installer for testing. Windows can display an unknown publisher when starting Setup. Production signing uses a separate, protected workflow for approved builds. The trusted signing key stays outside the source tree and ordinary CI jobs.

## Build and release paths

For a push, pull request or unsigned manual build, look for the `spaceclarity-windows-x64-setup` artifact in the Windows workflow. Its ZIP wrapper contains the setup executable. The installer sets up the application, editable languages, translation tutorial, example report, offline help, notices and licence files for all Windows accounts.

The verified Actions artifact `spaceclarity-signed-x64-setup` contains a single Authenticode-signed and timestamped setup executable. The installed application and temporary native setup helper are also signed and timestamped. A maintainer can attach the verified installer to a GitHub Release separately.

For a downloadable release, provide the complete corresponding source for that build alongside the binary at no additional charge. Include the build scripts, interface definitions and required dependency sources. The signed binary package alone does not contain that source.

## Prepare the native x64 compiler

From the repository root, run `./tests/check-release-inputs.ps1` in PowerShell 7 before submitting a source update. It checks the installer recipe, native helper, both workflows, their scripts and malformed release fixtures.

The Windows build uses NSIS 3.13 with the `amd64-unicode` target. The standard Windows distribution needs additional x64 resources. With 7-Zip in its standard Program Files directory, prepare an isolated compiler with the same steps as CI.

```powershell
$compiler = ./.github/workflows/prepare-nsis.ps1
./installer/build.ps1 -CompilerPath $compiler
```

Run `cargo build --release --locked` first. The packaging script compiles the helper using the x64 MSVC Rust toolchain. It checks the PE machine type of the application, native helper, NSIS stubs, required plug-ins and finished installer. Missing or 32-bit components stop the build.

The [compiler preparation script](../.github/workflows/prepare-nsis.ps1) verifies SHA-256 digests before extracting the NSIS 3.13 Windows distribution from Chocolatey and the matching Windows x64 stubs and plug-ins from Debian’s `nsis-common` package. Debian’s main archive removes a package version once a newer one replaces it, so the script then downloads the same file from its permanent copy on `snapshot.debian.org`. Neither package installer runs. To prepare a signing machine offline, supply a new administrator-controlled directory with `-Destination` and a folder containing `nsis.install.3.13.0.nupkg` and `nsis-common_3.13-1_all.deb` with `-PackageDirectory`. Keep copies of both packages under the project’s control for this purpose. The script checks the same digests whichever source you use. Put the directory containing the returned `makensis.exe` first on the signing runner’s PATH. Keep compiler provisioning separate from the protected signing job.

## One-time configuration

1. Protect the default branch, including the installer recipe, the workflows and their verification scripts. Restrict the `windows-signing` environment to that branch, require an independent reviewer and prevent self-approval.
2. Restrict the `spaceclarity-signing` runner group to `.github/workflows/sign-windows.yml` at the protected branch. Provision isolated Windows runners with PowerShell 7, Windows SDK SignTool on PATH, 7-Zip in its standard Program Files directory, the native x64 NSIS 3.13 toolchain described above and an Actions runner supporting Node 24. Keep the packaging tools and their directories under administrator control. Keep this group unavailable to normal CI and pull requests. Leave signing disabled if those restrictions are unavailable.
3. Use a publicly trusted code-signing certificate in the runner account's `CurrentUser\My` store. Its hardware-backed, non-exportable key must support unattended Authenticode and detached CMS signing. Put its 40-character SHA-1 thumbprint in the `windows-signing` environment variable `SIGNING_CERT_SHA1`. SignTool uses this value to select the certificate. File digests use SHA-256.
4. Independently confirm the SHA-256 fingerprint of the publisher's DER certificate. Set the repository Actions variable `RELEASE_SIGNER_SHA256` to those 64 hex characters without separators. Publish the same fingerprint through an authenticated channel separate from the downloads. Update both pins when rotating the certificate. Never put a private key in source, CI variables or artifacts.

## Manual checks and release

**Native Windows checks.** The Windows workflow requires the named registry and access-token tests to pass. To exercise the Windows Shell in an unsigned build, enable `run_recycle_fixture` in the manual workflow. Signed release builds always require this step. On a disposable Windows runner, two tests recycle a synthetic file and an entire synthetic folder. Neither test empties the bin. The step requires a working Recycle Bin and fails if a named check is missing, skipped or unsuccessful. The additional [interactive checks](../docs/WINDOWS-VERIFICATION.md) cover real sign-in, consent and restoration.

**Release.** Dispatch the Windows workflow from the protected default branch and enable `sign_release`. Review the commit before authorising the protected signing job.

The build uploads the tested setup executable. The signer checks its SHA-256 digest, extracts the application, native setup helper and documents with 7-Zip, and compares each file with the original build hashes. It signs and timestamps the application and setup helper, signs the manifest, then rebuilds Setup using the NSIS recipe from the approved commit and signs and timestamps Setup itself. The signing worker never launches the downloaded installer or its application.

A fresh hosted Windows runner checks the signed installer against the expected publisher, timestamp and hash. It extracts the delivered files, independently verifies both executable signatures and the signed manifest, then tests installation, repair and uninstallation. Only setup executables and the detached checksum attestation pass between jobs as artifacts. The final download contains the verified installer. See the [Windows workflow](../.github/workflows/windows.yml) and [signing workflow](../.github/workflows/sign-windows.yml).

## Verify a downloaded release

On Windows, open the downloaded setup file’s **Properties → Digital Signatures**, select its signature, and open **Details**. Check the signature status and timestamp. Compare the signer’s certificate fingerprint with the value provided by the publisher through an independent channel. In PowerShell 7, these commands display the signature status, signer and SHA-256 fingerprint.

```powershell
$sig = Get-AuthenticodeSignature -LiteralPath '.\SpaceClarity-0.14.9-Windows-x64-Setup.exe'
$sig | Select-Object Status, StatusMessage, SignerCertificate, TimeStamperCertificate
if ($sig.Status -ne 'Valid' -or !$sig.TimeStamperCertificate) { throw 'Expected a valid timestamped signature.' }
$sig.SignerCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256)
```

After verifying Setup, run it and approve the administrator prompt. Open SpaceClarity from Start or the desktop shortcut as your usual Windows account. **About → Open Help** opens the installed offline guide. The licence link opens the local GPLv3 HTML page. Settings, history and saved reports remain in the current account’s private folder under `Data` in the installation directory.
