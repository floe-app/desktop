# Integrating with the existing Tauri repository

**This is a standalone native implementation, not a rewrite of the original Git history.** The original private tree was not available to inspect. No legacy project files, old recordings, CI secrets, signing settings, bundle IDs or update channels have been copied, migrated or deleted. The native build has no Node, WebView or Tauri runtime dependency.

## First, run it independently

The handoff zip includes this source tree and `floe-native.bundle`, a local Git bundle containing the conventional commits. From its extracted directory, `git clone -b feat/native-studio ./floe-native.bundle floe-native-checkout` produces an independent checkout. No credentials are needed for this step.

## Then integrate on an ordinary feature branch

Start in a clean clone of `floe-app/desktop` on its actual integration branch. Use a new branch name, and point the bundle path to your extracted file. These PowerShell commands use local Git only:

```powershell
git status --short
git switch -c migration/native-studio
git fetch C:/path/to/floe-native.bundle refs/heads/feat/native-studio:refs/heads/import/floe-native
$series = @(git rev-list --reverse import/floe-native)
git cherry-pick $series
```

This replays the local conventional commits *on top of your branch*. If Git reports an add/add conflict (for example README, Cargo workspace, `.gitignore` or workflow), inspect both versions and resolve it explicitly; then `git add <resolved-files>` and `git cherry-pick --continue`. `git cherry-pick --abort` abandons the series. Do not replace `.git`, force-push default branches, or merge unrelated histories just to make the diff apply.

1. Keep the existing Tauri tree while running the Windows acceptance test. Inventory any old IPC commands, file formats, preferences, signing and updater setup. Preserve existing app data; this alpha has its own versioned take format, not a converter.
2. Review existing `.github/workflows` **before** pushing a tag. There must not be a legacy workflow trying to publish the same release. Check the project's existing license/notice and distribution policy before publishing binaries. This handoff does not assign a new license to the entire project.
3. Only after verifying parity for the features you need, remove the superseded Tauri entry points, frontend build and old dependencies in a separate, reviewable commit (e.g. `build: retire legacy Tauri desktop shell`). Run native CI and review the full diff before merging.
4. Follow `docs/RELEASE.md` for maintainer-run publishing. The handoff itself does not publish a release to GitHub.
