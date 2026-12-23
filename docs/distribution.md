# Fig2Slint distribution

## Install

Choose the portable archive for your OS and CPU. The release workflow builds macOS Apple Silicon and Intel, Windows x64, and Linux x64 and ARM64. Each ZIP contains a portable executable, these instructions, and a CycloneDX SBOM. The FigCraft plugin has its own ZIP.

1. Verify the downloaded ZIP against its `.sha256` sidecar. Use `shasum -a 256 <archive>` on macOS, `sha256sum <archive>` on Linux, or `Get-FileHash <archive> -Algorithm SHA256` in PowerShell. Compare the displayed value with the sidecar.
2. Extract the CLI executable. On macOS or Linux, move it to a user-owned directory on your PATH and set the executable bit if the ZIP extractor removed it. On Windows, place `fig2slint.exe` in a directory included in your user PATH.
3. Run `fig2slint --version`. Direct `.figcraft` export also needs the FigCraft CLI. Put `figcraft-cli` on PATH or set `FIGCRAFT_CLI` to the executable's path. Fig2Slint finds the macOS bundled executable automatically.

For the plugin, extract its entire ZIP into a persistent directory. In FigCraft use **Plugins → Development → Import plugin from manifest…** and select `figcraft-plugin.json`. Keep the compiled WASM and any resources beside the manifest. The native panel uses FigCraft's save dialog for the snapshot destination. Use **Validate** to save a compiler-check snapshot, then run `fig2slint export fig2slint-snapshot.json --validate-only`. The local CLI invokes Slint in temporary storage. It also handles project directory writes, vector extraction, and sync.

## Upgrade and uninstall

To upgrade the CLI, replace the current executable with the one from a verified newer archive. Check the new version before deleting the old download. To upgrade the plugin, extract the newer package and import its manifest in FigCraft. FigCraft identifies upgrades by the stable manifest ID.

To uninstall the CLI, remove the executable from your PATH. To uninstall the plugin, remove Fig2Slint in FigCraft's plugin manager and delete its extracted package if desired. Exported projects and their assets are separate from both installations.

## Build and provenance

Run the **Release build** workflow against `main` or push a version tag on a commit reachable from `main`. The reusable quality workflow runs before package jobs. Each platform job builds its native executable, validates a generated Slint application, and validates again from the extracted archive. The plugin job imports the packaged WASM into FigCraft's host. The provenance job verifies all hashes and attests the archives with GitHub Actions. Download artifacts from the successful workflow run. Verify an attestation with `gh attestation verify <archive> --repo NamelessSaint8/fig2slint`. [GitHub artifact attestations](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations)

macOS tag builds sign with a Developer ID Application certificate and submit to Apple notarization when the following repository secrets are configured together. A partial configuration fails the signing step.

- `APPLE_CERTIFICATE_P12` is the base64-encoded certificate and key.
- `APPLE_CERTIFICATE_PASSWORD` unlocks the P12 file.
- `APPLE_SIGNING_IDENTITY` names the Developer ID Application certificate.
- `APPLE_NOTARY_KEY` is the base64-encoded App Store Connect API private key.
- `APPLE_NOTARY_KEY_ID` and `APPLE_NOTARY_ISSUER` identify that API key.

A successful notarization produces a `-notarized.zip` label. The standalone command-line executable uses Apple's online ticket lookup. The ZIP itself carries no stapled ticket. Windows tag builds use Authenticode when `WINDOWS_CERTIFICATE_PFX` (base64 PFX) and `WINDOWS_CERTIFICATE_PASSWORD` are both configured, and carry a `-signed.zip` label after verification. Unsigned CLI builds carry an `-unsigned.zip` label. GitHub provenance, package checksums, and platform signatures are separate checks. [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

Review the repository license and third-party redistribution obligations before publishing the archives outside the development workflow. [Slint licensing](https://slint.dev/faqs)
