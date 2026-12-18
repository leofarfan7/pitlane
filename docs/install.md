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

The script downloads the archive for your OS and architecture from GitHub Releases. It verifies the archive against the release's `SHA256SUMS`, checks the version the binary reports, and installs it as `~/.local/bin/pitlane`. It needs `curl`, `tar` and `sha256sum` or `shasum`, and never asks for elevated privileges.

Each release includes the script as an asset, covered by `SHA256SUMS` and the provenance attestation. Read it before running it:

```sh
curl -fsSLO https://github.com/leofarfan7/pitlane/releases/latest/download/install.sh
less install.sh
sh install.sh
```

Options:

| Option | Effect |
| --- | --- |
| `--version v0.1.0` | Install that release instead of the latest |
| `--dir <dir>` | Install into that directory instead of `~/.local/bin` |
| `--force` | Replace a `pitlane` that the script did not install |
| `--uninstall` | Remove the `pitlane` that the script installed |

`PITLANE_VERSION` and `PITLANE_INSTALL_DIR` set the same defaults as `--version` and `--dir`.

The script records what it installed in `~/.local/share/pitlane/install-receipt`: the path, the SHA-256 of the binary and the version. It replaces or removes a file only if the file still matches that record. Anything else at the destination, such as another program named `pitlane` or a binary you built yourself, is left alone and the script stops with an explanation. Move the file aside, pick another `--dir`, or pass `--force`.

If the install directory is not on `PATH`, the script prints the line to add to your shell profile. If your shell finds a different `pitlane` first, it warns about that too.

## Manual install

Download the archive for your platform and `SHA256SUMS` from the release page, then verify and install:

```sh
version=0.1.0
stem=pitlane-$version-darwin-arm64
base=https://github.com/leofarfan7/pitlane/releases/download/v$version
curl -fsSLO "$base/$stem.tar.gz"
curl -fsSLO "$base/SHA256SUMS"
grep " $stem.tar.gz\$" SHA256SUMS | shasum -a 256 -c -   # sha256sum -c - on Linux
tar -xzf "$stem.tar.gz"
mkdir -p ~/.local/bin
cp "$stem/pitlane" ~/.local/bin/pitlane
pitlane --version
```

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

The Apple Silicon binary carries the ad-hoc signature that the linker applies, which Apple Silicon requires. The Intel binary is unsigned. Neither has a Developer ID signature or Apple notarization. Downloads made with `curl`, as the install script and the commands above do, are not quarantined, so macOS runs the binary without a prompt. An archive downloaded with a browser is quarantined, and Gatekeeper refuses to open the extracted binary. After verifying the checksum, clear the quarantine flag:

```sh
xattr -d com.apple.quarantine ~/.local/bin/pitlane
```

Developer ID signing and notarization would remove that step. They require a paid Apple Developer account and signing secrets in the release workflow, so they are deferred until there is demand.

## Upgrade

Run the install script again, with `--version` to pick a release. It replaces only a binary that it installed itself. After a manual install, replace the file the same way you installed it.

Upgrading while commands run is safe. A running `pitlane run` keeps using the binary it started with, and old and new versions coordinate through the same lock files. Check the [changelog](../CHANGELOG.md) for compatibility notes, and avoid mixing versions across a change that the changelog marks as incompatible.

## Uninstall

```sh
sh install.sh --uninstall
```

This removes the binary that the script installed and its receipt. It leaves lane state in `~/.local/state/pitlane` in place. Remove that directory yourself once no `pitlane run` is active. It holds only lock files and short status records.

## Build from source

With Rust 1.94 or newer:

```sh
cargo install --locked --git https://github.com/leofarfan7/pitlane
```

Cargo installs into `~/.cargo/bin`. Add `--tag v0.1.0` to build a release once one is published.

## Homebrew

A Homebrew tap is planned after the first release.
