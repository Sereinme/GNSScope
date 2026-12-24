# macOS Application Bundle

From the repository root on macOS, build the Rune desktop app and assemble its
native bundle.

```bash
./scripts/package-macos.sh
```

The script writes `target/release/bundle/osx/GNSScope.app` and embeds
`target/release/gnsscope` as `Contents/MacOS/GNSScope`. The bundle uses the
`org.gnsscope.workbench` identifier, the Rune icon, and the version from
`crates/gnsscope/Cargo.toml`. Use `--debug` for a bundle under `target/debug` or
`--skip-build` when the binary for the selected profile is current.
For Cargo version `0.8.1-dev.1`, Finder shows `0.8.1`, the build string
is `0.8.1d1`, and About and the DMG filename retain `0.8.1-dev.1`. Release versions use the
same numeric string for both bundle keys.

## Release disk image

```bash
./scripts/package-macos-release.sh
```

The release script assembles the app and creates and verifies
`target/release/dist/GNSScope-v<version>-macos-<arch>.dmg`. It also accepts
`--skip-build` to reuse the current release binary. The bundle script applies
and verifies an ad-hoc signature with `codesign --verify --deep --strict`.
Developer ID signing and Apple notarization are separate distribution steps.
Signature verification and `hdiutil verify` check different parts of the package.
First launch from a downloaded DMG requires a separate macOS check.

## Install and open

Choose the DMG for Apple Silicon (`arm64`) or Intel (`x86_64`). If a release
provides `SHA256SUMS`, compare the download with the matching digest. Mount the
DMG, drag `GNSScope.app` to Applications, and open the copied app from Finder.
Gatekeeper may block a downloaded ad-hoc-signed app. After verifying the source
and checksum, use **System Settings → Privacy & Security → Open Anyway** if macOS
offers it and local policy permits. Keep system-wide Gatekeeper settings enabled.

Run a copied app from a writable parent directory outside `/Volumes`. The
0.8.3 preview accepts renamed bundles such as `GNSScope Workbench.app` after
checking the bundle identifier and executable. Raw binaries, mounted images
and translocated apps cannot update in place. Use **Settings → Updates** for
[verification and recovery](validation/0.8.3/README.md#stable-updates). Published
0.8.1 and 0.8.2 builds expect `GNSScope.app` and keep updates in [About](validation/0.8.1/README.md#updates).

The default run library is
`~/Library/Application Support/org.GNSScope.GNSScope/rune-runs.sqlite3`.
The app bundle identifier is `org.gnsscope.workbench`, while the library path comes
from `ProjectDirs`. Replacing the app leaves that directory in place, and opening
it with 0.6.0 can extend the schema. Back up the library while the app is fully
closed, including any remaining SQLite WAL companions. See the
[library and backup instructions](../crates/gnsscope/README.md#解算任务库升级与备份).

## Local workbench smoke check

Build the local workbench bundle and run the native rendering checks.

```bash
./scripts/package-rune-macos.sh
python3 -B scripts/check-rune-workbench.py
```

The checker defaults to the executable inside `artifacts/GNSScope Workbench.app`
and accepts `--binary <path>` to select a different Rune executable. It uses
isolated SQLite libraries and exercises rendering, controls and replay with
built-in examples. Use `--output-dir` with a new or empty directory to retain
screenshots, element trees, scripts and isolated libraries. For release-candidate
checks, use a dedicated subdirectory of `target/rc060/`.

The automated text scenarios exercise editing and persistence. Check Finder launch,
system font fallback for Chinese, and native IME composition and candidate
selection separately on macOS. Recorded-IQ checks depend on the corresponding
datasets. See the [roadmap](roadmap.md) for release verification scope.
