# Installing Pitlane

## Package identity

Use [leofarfan7/pitlane](https://github.com/leofarfan7/pitlane) for this Rust project. The Cargo package and executable are both `pitlane`. Registry publication is disabled and outside v0.1.0. The planned formula is `leofarfan7/tap/pitlane` in `leofarfan7/homebrew-tap`. No tap installation is offered yet.

On 2026-12-18 the [Cargo sparse index](https://index.crates.io/pi/tl/pitlane), Homebrew core formula and cask APIs and the proposed public tap repository returned 404. These checks reserve no names. GitHub has other similarly named projects. The [PyPI Formula 1 tool](https://pypi.org/project/pitlane/) also uses `pitlane`.

Check `type -a pitlane` in your working shell, including inside virtual environments. Keep unrelated executables in place. Use a separate install directory and invoke the trusted Rust binary by absolute path with `doctor`. It reports its own path and version, warns if PATH resolves elsewhere and lists other matches without executing them. Use an absolute path in wrappers or adjust the project PATH before adopting the recipes.

## Availability

**No release has been published yet.** Until v0.1.0 is out, [build from source](#build-from-source). The release instructions below describe how published releases will install.

Pitlane is one executable with no runtime dependencies. Releases provide archives for these platforms, named with the version without its `v`, such as `pitlane-0.1.0-darwin-arm64.tar.gz`. Each holds a directory of the same name with the `pitlane` binary, the README and changelog, and the license.

| Platform | Archive | Tested in CI |
| --- | --- | --- |
| macOS on Apple Silicon | `pitlane-<version>-darwin-arm64.tar.gz` | Natively |
| macOS on Intel | `pitlane-<version>-darwin-amd64.tar.gz` | Under Rosetta on Apple Silicon |
| Linux on ARM64 | `pitlane-<version>-linux-arm64.tar.gz` | Natively, static musl build |
| Linux on x86-64 | `pitlane-<version>-linux-amd64.tar.gz` | Natively, static musl build |

The macOS builds need macOS 11 or later on Apple Silicon and 10.12 or later on Intel, the defaults of the Rust toolchain. The Linux builds are statically linked and do not depend on the system C library.

Every participating shell, worktree and agent must run the same Pitlane, and every one of them needs to find it on `PATH`. Run `pitlane doctor` after installing to check which executable your shell finds.

## Install script

### Moving to 0.1.0

If you use Python Pitlane, complete the [coordinated migration](migration.md). The installer refuses a symlink even with `--force`. Keep the old target and link recoverable while switching.

For a Rust preview, stop new launches and let existing jobs finish. Save the previous binary and its install receipt, if present. After publication, use the verified script below with `--version v0.1.0` for a script-managed installation. For a source build, install into a separate directory and update PATH together across consumers. Check `type -a pitlane`, `pitlane --version` and `pitlane doctor` in fresh shells before resuming. To roll back, drain again and restore the saved executable, receipt and PATH together.

### Using the script

The script downloads the archive for your OS and architecture from GitHub Releases. It verifies the archive against the release's `SHA256SUMS`, checks the version the binary reports, and installs it as `~/.local/bin/pitlane`. It needs `curl`, `tar` and `sha256sum` or `shasum`, and never asks for elevated privileges.

Each release includes the script as an asset, covered by `SHA256SUMS` and the provenance attestation. Read it before running it:

```sh
curl -q --proto '=https' -fsSLO https://github.com/leofarfan7/pitlane/releases/latest/download/install.sh
gh attestation verify install.sh --repo leofarfan7/pitlane \
  --signer-workflow leofarfan7/pitlane/.github/workflows/release.yml
less install.sh
sh install.sh
```

Options:

| Option | Effect |
| --- | --- |
| `--version v0.1.0` | Install that release instead of the latest |
| `--dir <dir>` | Install into that directory instead of `~/.local/bin` |
| `--force` | Explicitly override the receipt check for a regular file. Symlinks are always refused |
| `--uninstall` | Remove the `pitlane` that the script installed |

`PITLANE_VERSION` and `PITLANE_INSTALL_DIR` set the same defaults as `--version` and `--dir`.

The script records what it installed in `~/.local/share/pitlane/install-receipt`: the path, the SHA-256 of the binary and the version. It replaces or removes a file only if the file still matches that record. Anything else at the destination, such as another program named `pitlane` or a binary you built yourself, is left alone and the script stops with an explanation. Move the file aside, pick another `--dir`, or pass `--force`.

If the install directory is not on `PATH`, the script prints the line to add to your shell profile. If your shell finds a different `pitlane` first, it warns about that too.

## Manual install

After publication, start in an empty temporary directory. Pick your platform from the table. This example installs into a new version-specific directory and stops on an existing destination. Check provenance before extraction.

```sh
(
  set -eu
  version=0.1.0
  stem=pitlane-$version-darwin-arm64
  base=https://github.com/leofarfan7/pitlane/releases/download/v$version
  curl -q --proto '=https' -fsSLO "$base/$stem.tar.gz"
  curl -q --proto '=https' -fsSLO "$base/SHA256SUMS"
  awk -v file="$stem.tar.gz" '$2 == file { print; n++ } END { exit n != 1 }' SHA256SUMS >selected
  shasum -a 256 -c selected
  gh attestation verify "$stem.tar.gz" --repo leofarfan7/pitlane \
    --signer-workflow leofarfan7/pitlane/.github/workflows/release.yml
  mkdir -p "$HOME/.local/opt"
  dest="$HOME/.local/opt/$stem"
  mkdir "$dest"
  tar -xOzf "$stem.tar.gz" "$stem/pitlane" >"$dest/pitlane"
  chmod 0755 "$dest/pitlane"
  "$dest/pitlane" --version
)
```

Use `sha256sum -c selected` if shasum is unavailable. Put the new directory first on PATH in participating shells, then check `type -a pitlane` and `pitlane doctor`.


### Verify provenance

Each release archive and the install script carry a build provenance attestation from the release workflow. With the GitHub CLI:

```sh
gh attestation verify pitlane-0.1.0-darwin-arm64.tar.gz --repo leofarfan7/pitlane \
  --signer-workflow leofarfan7/pitlane/.github/workflows/release.yml
```

This confirms that the archive was built by this repository's release workflow from the commit named in the attestation.

### What you are trusting

The checksum proves that the archive matches `SHA256SUMS` from the same release. Both come from GitHub Releases over HTTPS, so on their own they protect against corrupted or interrupted downloads, not against a compromised release. The provenance attestation adds a signed record, checked against GitHub's transparency log, that this repository's release workflow built the file. Releases are immutable once published, so their assets cannot be replaced afterwards.

### macOS signing

The linker applies an ad-hoc signature on Apple Silicon. The Intel build is unsigned. Neither build has Developer ID signing or notarization. The GitHub CLI download of a rehearsal archive ran on Apple Silicon. Browser downloads may carry quarantine metadata and trigger Gatekeeper. If macOS blocks execution, keep its protections enabled and build from source or consult your administrator.


Developer ID signing and notarization would remove that step. They require a paid Apple Developer account and signing secrets in the release workflow, so they are deferred until there is demand.

## Upgrade

Wait for active work and queued commands to finish before changing versions. Check the [changelog](../CHANGELOG.md) for compatibility. Re-run the installer with the new tag, or pin the previous verified tag to roll back. After manual installation, switch PATH between version-specific directories. For migration from a different queue, drain it first and update all participating wrappers together. Separate tools or incompatible versions can overlap.


## Uninstall

```sh
sh install.sh --uninstall
```

Use the same `--dir` as at installation. This removes the managed binary and receipt. For a manual installation, remove only the version-specific executable and its PATH entry. Leave lane state and locks in place.

## Build from source

With Rust 1.94 or newer:

```sh
cargo install --locked --git https://github.com/leofarfan7/pitlane
```

Cargo installs into `~/.cargo/bin`. Add `--tag v0.1.0` to build a release once one is published.

## Homebrew

The maintainer confirmed the planned name `leofarfan7/tap/pitlane`. The [tap update](maintaining.md#homebrew-tap) needs separate review after publication. No public formula is available.
