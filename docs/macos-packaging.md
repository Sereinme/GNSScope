# macOS Application Bundle

From the repository root on macOS, build the Rune desktop app and assemble its
native bundle.

```bash
./scripts/package-macos.sh
```

The script writes `target/release/bundle/osx/GNSScope.app` and embeds
`target/release/gnsscope` as `Contents/MacOS/GNSScope`. The bundle uses the
`org.gnsscope.workbench` identifier, the Rune icon, and the version from
`spikes/rune/Cargo.toml`. Use `--debug` for a bundle under `target/debug` or
`--skip-build` when the binary for the selected profile is current.

## Release disk image

```bash
./scripts/package-macos-release.sh
```

The release script assembles the app and creates and verifies
`target/release/dist/GNSScope-v<version>-macos-<arch>.dmg`. It also accepts
`--skip-build` to reuse the current release binary. The bundle script applies
and verifies an ad-hoc signature. Developer ID signing and Apple notarization
are separate distribution steps.

## Local workbench smoke check

Build the local workbench bundle and run the native rendering checks.

```bash
./scripts/package-rune-macos.sh
python3 -B scripts/check-rune-workbench.py
```

The checker defaults to the executable inside `artifacts/GNSScope Workbench.app`
and accepts `--binary <path>` to select a different Rune executable. It uses
disposable SQLite libraries under `target/` and exercises rendering, controls,
and replay with built-in examples. See the [roadmap](roadmap.md) for recorded-IQ
and release verification.
