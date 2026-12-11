# Actionable Issues Found

## 1. Missing CI build gate in documentation
- **Location**: AGENTS.md (lines 49-60) and CONTRIBUTING.md (lines 80-88)
- **Issue**: Documented command list omits `cargo build --workspace --all-targets --locked`, which CI explicitly runs.
- **Evidence**: CI config [ci.yml#L86](C:\Users\Nikita\Documents\Projects\floe\desktop\.github\workflows\ci.yml#L86) runs the missing command; docs present incomplete checklist.
- **Status**: verified
- **Fix**: ✅ Fixed in commit 2f77427 — added `cargo build --workspace --all-targets --locked` to both command lists. CI's build step uses the same command (ci.yml line 87).

## 2. MSI versioning for prerelease installations
- **Location**: package.py (lines 90, 270-282) and floe.wxs (line 9)
- **Issue**: `numeric_version()` strips prerelease suffixes, causing RC and final MSI to share version. WiX `MajorUpgrade` relies on product version for upgrades, so same version may not replace RC installation correctly.
- **Evidence**: Docs state newer MSI replaces older, but same version prevents proper upgrade path; package.yml only tests clean install/uninstall, not upgrade scenarios.
- **Status**: not verified (requires Windows upgrade testing)
- **Fix**: Ensure MSI version increments for prerelease (e.g., keep prerelease in version) or adjust WiX logic to handle same-version upgrades.

## 3. CRLF line ending enforcement
- **Location**: scripts/ffmpeg.sh, ci/*.sh
- **Issue**: Scripts historically used CRLF line endings, causing Bash parsing errors on Windows checkouts.
- **Evidence**: Git attributes showed mixed CRLF/LF; manual conversion to LF resolved failures.
- **Status**: verified
- **Fix**: Added `.gitattributes` enforcing `text eol=lf` for scripts and normalized line endings.

## 4. FFmpeg build reliability in CI
- **Location**: scripts/ffmpeg.sh (Linux and Windows builds)
- **Issue**: CI test failures indicate ffmpeg/ffprobe not found during capture tests, suggesting build step may not produce functional binaries on some platforms.
- **Evidence**: Test output shows "program not found" errors despite script claiming successful build; Linux CI passes but Windows-specific tests fail.
- **Status**: not verified (requires analysis of build logs)
- **Fix**: Add explicit verification that built binaries execute (e.g., `ffmpeg -version`) and ensure all required dependencies are installed in CI.

## 5. Take format stability claim
- **Location**: ARCHITECTURE.md (lines 73-74) and AGENTS.md (section "Rules")
- **Issue**: Documentation states takes are never rewritten, but test failures suggest potential instability in take handling.
- **Evidence**: Multiple export tests fail due to missing ffmpeg, but underlying take format changes could compound issues.
- **Status**: not verified (correlated with ffmpeg availability)
- **Fix**: Ensure take format remains backward compatible; add regression tests for take loading without ffmpeg if feasible.

## 6. Checksum maintenance for Windows FFmpeg
- **Location**: scripts/ffmpeg.sh (lines 19-20)
- **Issue**: Static SHA256 for Windows ZIP may become outdated if upstream project updates the archive.
- **Evidence**: Script uses hardcoded hash; no mechanism to update automatically.
- **Status**: not verified (requires checking upstream changes)
- **Fix**: Automate checksum verification process or document manual update procedure.