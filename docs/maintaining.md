# Maintainer checklist

Publication requires explicit authorization.

### Repository audit on 2026-12-18

Verified via GitHub's repository settings, effective rules and Actions APIs. Main initially had no rules. After maintainer approval, [Protect main](https://github.com/leofarfan7/pitlane/rules/29863077) is active on refs/heads/main with no bypass actors, including admins. It implements the rules below with GitHub Actions app 15368. Squash is the sole merge method with PR title as default. Auto-merge and automatic branch deletion are off.

- Private vulnerability reporting, secret scanning, push protection, Dependabot alerts and automated security fixes are enabled. Weekly grouped Cargo and GitHub Actions updates are configured in `.github/dependabot.yml`. Optional non-provider patterns and validity checks were reported disabled.
- All external fork contributors require workflow approval. Default token permissions are read-only and Actions cannot approve PRs. The weekly [RustSec](https://rustsec.org/) check uses cargo-audit against Cargo.lock. Triage failures and update the pinned tool through PRs. Release writes stay in the separate release workflow.
- On [PR #30](https://github.com/leofarfan7/pitlane/pull/30), the [intentional failure](https://github.com/leofarfan7/pitlane/actions/runs/50192968942) left all eight prerequisite jobs green and GitHub reported BLOCKED. After removing the probe, verify successful ci-required and CLEAN merge state on the same PR before manual squash.

Recheck with `gh api repos/leofarfan7/pitlane/rules/branches/main`, `gh pr checks NUMBER --required` and `gh pr view NUMBER --json mergeStateStatus`. If blocked unexpectedly, refresh the base, resolve conversations and inspect the failing job. Restore a missing job name in a PR. If its app identity changed, confirm the new source on a real run and have the maintainer correct the ruleset and repeat both checks. Record any temporary relaxation and its restoration. Verify release environment, tag protection and immutability separately before release.

### Main branch ruleset

Target main explicitly. Set enforcement to Active. Apply to administrators too, without routine bypass. Require a pull request, resolved conversations, linear history, an up-to-date branch and the successful aggregate check `ci-required` from GitHub Actions. Block force pushes and deletion. Leave branch creation and ordinary merge updates available to the maintainer.

Set required approving reviews to **zero** while there is one maintainer. Self-review the final diff and CI results before merging. Outside contributors work from forks and the maintainer decides whether to merge. Once there is a second trusted reviewer, require one independent approval, dismiss stale approvals and assign code owners for release automation and installation scripts. Avoid rules that the sole maintainer cannot satisfy.

Verify a failing PR is blocked and a green PR is mergeable. Inspect effective rules for direct pushes, force pushes and deletion without trying destructive operations. When renaming a required check, add its replacement first, observe it passing, switch the rule, then remove the old job. If a broken rule locks out all merges, document the incident, make the smallest temporary settings adjustment, restore protection and verify it.

### Everyday branch and PR workflow

- Keep main releasable. Use short-lived issue branches from current origin/main. No permanent develop or release branch. Use names such as `fix-27-cancel-waiter`, `docs-31-installation` and `chore-44-release-0-1-0`. Use the same process for urgent fixes.
- Capture the problem, acceptance criteria and compatibility risks in an issue. Use type and priority labels plus a milestone for the intended version. Use draft PRs for incomplete work. Link fixes with a closing keyword.
- Use a conventional PR title suitable for the squash commit. Include rationale, test evidence, platform coverage, user-visible changes, compatibility and rollback considerations. Update relevant docs and the Unreleased changelog. Keep unrelated refactors separate.
- Refresh the branch against main when required, rerun checks and review the final diff. Squash merge manually. Confirm the merged head before local cleanup under AGENTS.md. A merge alone never publishes a release.

### CI and Actions policy

| Trigger | Jobs and purpose |
| --- | --- |
| Every pull_request targeting main and push to main | Formatting, Clippy, locked builds, unit and subprocess integration tests on Linux and macOS, bounded contention stress, package and install smoke checks, compile all four distribution targets |
| Toolchain compatibility | Test declared minimum Rust on Linux and current stable on both systems. Keep the release toolchain pinned and update it via reviewed PR |
| Scheduled and manual | Longer contention and recovery stress, advisory review and platform drift checks. Triage failures as issues |
| Manual release candidate | Rebuild and verify the exact approved main commit, archives, checksums, attestations and clean installs |

Use one stable final job named `ci-required` with explicit dependencies and `if: always()`. Fail unless every mandatory dependency succeeded, including matrix jobs. Never skip the required workflow via path filters. Keep scheduled and publishing jobs out of the PR gate. Cancel superseded PR runs by PR number. Bound job times, cache by OS, toolchain and lockfile, and isolate all Pitlane test state. Keep failure logs useful and free of private paths or secrets.

Default the workflow token to contents read. Pin actions to reviewed full commit SHAs. Run untrusted PRs on disposable GitHub-hosted runners without publishing secrets or write permissions. Require approval for external workflows where appropriate. Never execute fork code in a privileged pull_request_target job. Never promote PR artifacts or caches into a release. Grant write, attestations and identity permissions only to the jobs that need them.

### Release procedure

1. **Prepare.** Choose the next SemVer version. During 0.x, flag incompatible changes prominently and use a minor bump for them. Open a release PR updating Cargo.toml, Cargo.lock, CHANGELOG.md, upgrade notes and affected examples. Review changes since the last stable tag.
2. **Select.** After squash merge and green main CI, record the full commit SHA, version, previous tag and exact notes. Require explicit maintainer approval for this candidate. Reapprove if the candidate changes.
3. **Dispatch.** Run the release workflow manually from main with version and SHA inputs. Restrict its release environment to main. Serialize releases with cancellation disabled. Validate the ref, current main SHA, successful checks, manifest version and unused tag. Reject stale or malformed inputs before any write.
4. **Build.** Use clean runners and locked dependencies. Test archives on matching platforms where available. Record architecture coverage. Produce SHA256SUMS, build provenance and a manifest of filenames, source SHA and toolchain. Verify the packaged CLI, permissions, installation and upgrade behavior.
5. **Publish.** Protect `v*` tags against updates and deletion. Allow initial tag creation by the authorized publisher. Keep publication manual even if a tag is pushed. Create a draft targeting the exact SHA, attach every verified asset and the approved notes, then publish with release immutability enabled. Recheck tag resolution, release state, downloaded checksums and provenance.
6. **Distribute.** Update the Homebrew tap through a separate reviewed change using published hashes. Verify fresh install, upgrade, version, doctor and uninstall. Publish to crates.io only after the package name and credentials are established. Prefer narrowly scoped, short-lived publishing credentials.
7. **Recover.** On failure before publication, inspect any draft and tag before retrying. Never move a tag or overwrite published binaries. For a broken release, document the impact, recommend the previous verified version and ship a corrected patch through the same process. Retry a failed distribution channel against the original verified artifacts.

### Release workflow

`.github/workflows/release.yml` implements steps 3 to 5. Run it from main with **Actions → Release → Run workflow**, or:

```sh
gh workflow run release.yml --ref main -f version=0.1.0 -f sha=<full main SHA>            # dry run
gh workflow run release.yml --ref main -f version=0.1.0 -f sha=<full main SHA> \
  -f notes_sha256=<digest from the dry run summary> -f publish=true
```

- **Validate.** The ref must be main, the SHA the current main head with a successful `ci-required` check, and the version the one in Cargo.toml. Publishing also requires an unused tag and release name, a license file, a non-development version and a `## <version>` section in CHANGELOG.md, which becomes the release notes. The run summary shows the notes and their SHA-256. Publishing requires that digest as `notes_sha256`, so notes that changed after approval are rejected. A dry run accepts the `-dev` version and falls back to the Unreleased notes.
- **Build.** One job per target on the pinned release toolchain (`RELEASE_TOOLCHAIN`, the same version as the CI `package` job). Each runs `scripts/build-dist.sh`: the full test suite where the runner can execute the target, the release build, a check of architecture, static Linux linkage and minimum macOS version, the archive, a smoke test of the packaged binary (including contention and exit status) and an install test with `install.sh`. Intel macOS is cross-compiled and runs under Rosetta on Apple Silicon. Each job records its runner, toolchain and checks.
- **Assemble.** Collects the four archives and `install.sh`, writes and checks `SHA256SUMS`, and writes `MANIFEST.txt` with the source SHA, per-target build records and checksums. The result is the `release-candidate` artifact. A dry run stops here. Download the artifact to test it on clean machines.
- **Publish.** Only with `publish=true`, in the `release` environment. Rechecks checksums, that main has not moved and that the tag is still unused, records build provenance for the archives and `install.sh` and verifies it, then creates a **draft** release targeting the SHA. Review the draft and publish it by hand. GitHub creates the tag on publication.

Before publishing the draft, compare its assets with `SHA256SUMS` and the notes with the approved text, and confirm the target commit. After publishing, download each asset from the release page, verify checksums and provenance as in [installing](install.md), and run the install script on a clean macOS and Linux machine.

If a run fails before the draft exists, fix the cause through a PR and dispatch again with the new main SHA. If it fails after creating the draft, delete the draft, which has no tag yet, and dispatch again. Never edit a draft's assets by hand. A published release is immutable: ship a fix as a new patch version through the same process.

Releases are not code-signed for macOS beyond the linker's ad-hoc signature. See [macOS signing](install.md#macos-signing) for the user-facing impact. Revisit Developer ID signing and notarization when there is demand.

Before the first publication, create the `release` environment limited to the main branch, add yourself as a required reviewer if you want a confirmation step, enable immutable releases and protect `v*` tags. Update `RELEASE_TOOLCHAIN` and the CI `package` toolchain together through a reviewed PR.

### Maintainer references

- [GitHub rulesets and available branch and tag rules](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets)
- [Secure use of GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use)
- [Immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases)
- [Managing draft and published releases](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)
