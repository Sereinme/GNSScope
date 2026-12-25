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
For Cargo version `0.8.4-dev.1`, Finder shows `0.8.4`, the build string
is `0.8.4d1`, and About and the DMG filename retain `0.8.4-dev.1`. Release versions use the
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

Use macOS 13 or later and choose the DMG for Apple silicon (`arm64`) or Intel
(`x86_64`). Compare `shasum -a 256 FILE.dmg` with the corresponding entry in
`SHA256SUMS` from the same release. See the [0.8.4 checksums](validation/0.8.4/README.md#public-checksums--正式包校验值)
and [build provenance](qa.md#release-verification). Mount the
DMG, drag `GNSScope.app` to Applications, and open the copied app from Finder.
Gatekeeper may block a downloaded ad-hoc-signed app. After verifying the source
and checksum, use **System Settings → Privacy & Security → Open Anyway** if macOS
offers it and local policy permits. Keep system-wide Gatekeeper settings enabled.

Run a copied app from a writable parent directory outside `/Volumes`.
Since 0.8.3 the updater accepts renamed bundles such as `GNSScope Workbench.app` after
checking the bundle identifier and executable. Raw binaries, mounted images
and translocated apps cannot update in place. Use **Settings → Updates** for
[verification and recovery](validation/0.8.4/README.md#stable-app-and-recovery--正式版复验与回退). Published
0.8.1 and 0.8.2 builds expect `GNSScope.app` and keep updates in [About](validation/0.8.1/README.md#updates).

The default run library is
`~/Library/Application Support/org.GNSScope.GNSScope/rune-runs.sqlite3`.
The app bundle identifier is `org.gnsscope.workbench`, while the library path comes
from `ProjectDirs`. Replacing the app leaves that directory in place. Opening an
older library may extend its schema. Stop writers, then copy the database, any
remaining `-wal` and `-shm` files and every `<database>.l5-<id>/` tree, including
`epochs/`. Keep [separate backups](../GUIDE.md#back-up-and-roll-back) before
upgrading and before rolling back. Restore each set with its matching app.

## Local workbench smoke check

Build the local workbench bundle and run the native rendering checks.

```bash
./scripts/package-rune-macos.sh
python3 -B scripts/qa.py desktop --binary 'artifacts/GNSScope Workbench.app/Contents/MacOS/GNSScope'
```

The [launcher](qa.md) checks the selected executable and preserves the smoke
and native rendering results under `target/qa/`. For a release bundle use
`--binary target/release/bundle/osx/GNSScope.app/Contents/MacOS/GNSScope`.
For a downloaded DMG, check `hdiutil verify`, mount it read-only and verify
the app signature, architecture and version. Test a disposable copy outside
the mounted volume. Pass `--expect-version` for an older stable build.

The automated text scenarios exercise editing and persistence. Check Finder launch,
system font fallback for Chinese, and native IME composition and candidate
selection separately on macOS. Recorded-IQ checks depend on the corresponding
datasets. Record [device checks](qa.md#device-checks) separately.
