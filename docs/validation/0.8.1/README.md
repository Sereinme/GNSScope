# GNSScope 0.8.1 validation

The local checks compare `0.8.1-dev.1` and `0.8.1` with [v0.8.0](https://github.com/Sereinme/GNSScope/tree/v0.8.0) on an Apple M5 Pro running macOS 27.3 arm64, Rust 1.100.1 and Rune `17fec8d`. Each check used a separate copy of the processing run library. The [receiver report](receiver.md) gives the L5 tracking results, I/Q orientation controls, L2C fault counts and recording limits.

## Updates

For [#169](https://github.com/Sereinme/GNSScope/issues/169), open **Settings → About**. The icon, version, OS, architecture and copy action work offline. **Automatically check for updates** defaults to off. Enabling it requests the latest stable GitHub release once at launch. **Check for updates** also works with that option off. Checks send no IQ data, file paths or processing run history. A new offer shows the tag, a short summary when available, and a link to the full release notes. **Later** returns to Settings. Download and **Quit and install** are separate decisions.

The [updater](../../../crates/gnsscope/src/updates.rs) compares semantic versions and ignores drafts, prereleases and tags with build metadata. A 403 or 429 from the API triggers a lookup through the official `/releases/latest` redirect and the tag's `SHA256SUMS`. The package must match the architecture and installation type. The download checks length, the 256 MiB limit and SHA-256. It retries connection setup once. An interrupted body is discarded. The download has a 900 s request timeout and separate limits for DNS, connecting, response headers and each read of 10, 10, 20 and 30 s respectively.

Installation requires a working GitHub CLI with access to GitHub attestations. GNSScope looks for `gh.exe` under `%ProgramFiles%\GitHub CLI` on Windows and for `gh` under `/opt/homebrew/bin`, `/usr/bin` or `/usr/local/bin` on macOS and Linux. The verifier checks `Sereinme/GNSScope`, `.github/workflows/release.yml`, the exact tag ref and a GitHub-hosted runner. A missing verifier, authentication failure or missing attestation leaves the installed version in place and offers **Official download**. The [release workflow](../../../.github/workflows/release.yml) generates one attestation covering the six package digests and verifies each file against the bundle before publishing the release.

| Installation | Confirmed update | Manual path and verification status |
|---|---|---|
| macOS arm64 or x86_64 | Copy from the DMG, check the code signature, executable, bundle ID and version, then exchange the two app bundles on the same volume. Start the new executable and watch its PID-specific Rune readiness file. | Drag `GNSScope.app` to a writable folder. Mounted images, renamed bundles and bare executables need a manual update. Both Mac jobs test the exchange with the matching 0.8.0 DMG. |
| Windows x86_64 installer | Recognize the Inno Setup uninstall file, recheck the EXE and start Setup. The user can relaunch GNSScope at the end of Setup. | Run the previous or new official installer. CI checks the installed EXE and `unins000.dat`, then starts the app twice after a silent upgrade. |
| Windows x86_64 portable | Offer the portable ZIP. | Extract into a new directory, open the new EXE and keep the previous directory. Package selection was unit tested. |
| Linux x86_64 DEB | Recognize `/usr/bin/gnsscope` and the dpkg package list. Recheck the DEB and pass it to `/usr/bin/xdg-open`. The desktop handles installation and authorization. | If there is no package handler, download the DEB and install it with the system package manager. Reopen GNSScope. CI tests an APT upgrade and restart. |
| Linux x86_64 archive | Offer the `tar.gz`. | Extract into a separate directory and switch the launcher after checking the binary. Package selection was unit tested. |

Finish active and queued analyses, comparisons, file dialogs, exports and replay loads before installing. A failed workspace save blocks exit. Follow the [backup procedure](../../../README.md#back-up-and-roll-back) with all writers closed. Preserve the database, any WAL companions and all L5 archive directories together. Replacing an application does not restore a database backup.

On macOS an early abnormal exit or launch failure triggers an exchange back to the previous app. A normal exit before confirmation or a 30 s timeout keeps the old bundle in a hidden `.gnsscope-update-*/GNSScope.app` beside the installation. In Finder, press `⌘⇧.` to view it. Close both versions before restoring the saved bundle. Windows and Linux retain the staged package in the temporary directory after handing it to the system installer. A successful handoff only confirms that the launcher started.

### What was exercised

- The English and Chinese About tests checked the actions shown for a current version, an offline failure, an offer, a download in progress, verification and a blocked installation. Cancelling a download disabled further cancellation and **Later** preserved the offer. Both live metadata tests passed, including the checksum fallback and a complete download of the official `v0.8.0` arm64 DMG. Its digest was `de6ac4da7753c7c37eb9fcaa79077aed6148bb9abba94412c5d198a289862287`. GitHub returned HTTP 404 for its attestation. That release predates this workflow. A full online installation still requires a newer attested release.
- The development DMG passed `hdiutil verify`, strict signature checks and all ten [packaged smoke scenarios](../../../scripts/check-release-smoke.py). The mounted executable, local bundle and release build shared Mach-O UUID `C6ADE92C-5220-3CB6-BE0A-BE523D72AB68`. The short version was `0.8.1`, bundle build `0.8.1d1` and About showed `v0.8.1-dev.1`.
- A local two-DMG test staged both applications in a temporary directory, exchanged them and read the new About page. A separate instrumented build exercised the actual Rune quit and relaunch path. The successful child signalled readiness. A child forced to exit with status 1 restored the byte-identical previous executable, restarted it and displayed recovery guidance. These local probes exercised installation separately from online authorization.
- The local **0.8.1** arm64 disk image passed the same ten mounted checks, signature and binary comparison. Both bundle version fields were `0.8.1`, and the mounted executable matched the local build UUID `50ED74D5-0650-3CD7-ABF1-E6F6C213FBC6`. Exchanging the 0.8.0 app with the 0.8.1 app in a temporary directory and verifying About passed. These identities refer to local builds. Use the release's `SHA256SUMS` for GitHub downloads.
- [Upgrade and restart](../../../scripts/check-update-library.py) began with the released 0.8.0 app at epoch 2. Both the first launch and restart returned to epoch 2 with each of the two newer builds. The final epoch was then compared against 0.8.0. The six original records, twelve L5 sidecar files, archive bindings, queued entries, Chinese language, light theme, Rose accent and workspace survived. Only the tested update preference changed.
- The Windows and Linux release jobs install a digest-pinned 0.8.0 package and save a simulated G16 Tracking view at 4.100 s. They upgrade the same installation and compare the saved run, cursor, PRN, language and theme on first launch and restart. About must show the new build. The jobs cover Inno Setup and APT. The interactive Windows installer and desktop-specific Linux package prompts require a separate manual check.

| Archive | Records | Simulated queue entries | Restored epoch | Last epoch |
|---|---:|---:|---:|---:|
| V01 | 5 | 2 | 2 | 300 |
| V02 | 1 | 1 | 2 | 10 |

Use a new output directory for each run. `OLD_APP` and `NEW_APP` are executable paths. `LIBRARY` is a checkpointed fixture with an L5 run selected and its sidecars present. The two DMG tests operate only in temporary directories.

```sh
python3 -B scripts/check-update-library.py --previous "$OLD_APP" --binary "$NEW_APP" \
  --library "$LIBRARY" --out target/upgrade-081
GNSSCOPE_TEST_DMG="$OLD_DMG" GNSSCOPE_CANDIDATE_DMG="$NEW_DMG" \
  cargo test --release --locked -p gnsscope -- packaged_exchange_restarts unpack_verified_fixture \
  --ignored --test-threads=1
```

## Overview and replay

The [Overview benchmark](../../../scripts/benchmark-overview.py) for [#13](https://github.com/Sereinme/GNSScope/issues/13) and [#14](https://github.com/Sereinme/GNSScope/issues/14) alternates the first build in each pair. It uses 1568 × 900 at 1× and 60 fps, with 301 frames for static and playback, 541 for background analysis and 2,041 for rapid switching. The 199,979,008-byte fixture contains four independent copies of a 49,653,762-byte L1 snapshot with 1,346 epochs and 36 acquisition matrices, plus a demo run. Each process gets a private copy.

| Scene | 0.8.0 median P95 (ms) | 0.8.1 median P95 (ms) | Change | Worst 0.8.1 frame (ms) |
|---|---:|---:|---:|---:|
| Static | 7.405 | 7.121 | −3.8% | 27.586 |
| Playback | 14.795 | 12.790 | −13.6% | 31.348 |
| Playback during background analysis | 11.249 | 6.831 | −39.3% | 33.248 |
| Rapid switches across commit, one pair | 10.354 | 5.645 | −45.5% | 22.054 |

The five consecutive background P95s were **6.738, 6.373, 6.919, 6.831 and 7.211 ms**. Each met the 12 ms gate and all frame maxima stayed below 100 ms. The static and playback gate allows up to 10% regression in the median P95. Static ended at 109.662 s and playback at 3.513 s in both builds in all five pairs.

An earlier development build (`a9abf05993cf…`) failed the playback gate by 28.4% (8.775 → 11.265 ms). Its baseline P95s were 8.694, 8.752, 8.775, 17.138 and 16.403 ms. The corresponding development values were 4.956, 4.882, 11.265, 15.262 and 12.594 ms. Both builds slowed during the series. The cause is unresolved. The last development build (`c64e41a47712…`) passed a separate series (15.850 → 14.896 ms). The table reports a fresh release run with identical baseline, IQ and seed hashes, the same thresholds and checks of playback state and cursor position.

The [baseline flame graph](overview-baseline.svg) and [development flame graph](overview-candidate.svg) come from separate eight-second `sample` captures at 2 ms intervals. Counts are inclusive and include waits. Main-thread `triangulate` samples fell from 312 of 2,528 to zero of 2,452 after replacing polygon filling with triangles along each trace. `measure_commit` had 106 and 134 samples. Acquisition matrix decode appeared on the replay worker with 80 and 93 samples, and none on the main thread. Snapshot packing and SQLite commit took 52.139 and 116.190 ms on the candidate worker. The final UI callback took 0.003 ms in this run.

### Switching around the background commit

Eleven bursts requested three runs 50 ms apart. The previous tab and Overview remained accessible while loading. All 22 superseded loads were cancelled. The eleven last requests were applied in order, alternating between runs 4 and 2 and ending on run 4. The new background run committed as run 6 between the fifth and sixth bursts. The worker took 60.764 ms to pack the snapshot and 132.587 ms to commit. The UI callback took 0.002 ms. The original five records were unchanged and the saved workspace selected run 4.

| 0.8.1 stage during bursts | Samples | Median (ms) | Maximum (ms) |
|---|---:|---:|---:|
| SQLite query | 33 | 10.689 | 15.954 |
| Decode completed | 11 | 147.825 | 172.126 |
| Validate | 11 | 0.030 | 0.045 |
| Apply | 11 | 1.728 | 3.121 |
| Request to first loading view construction | 33 | 2.235 | 5.680 |

The table excludes startup and the initial switch to run 2. Frame CPU, first view construction and screen presentation measure different work. A locked-session trial failed with `display link creation failed: -6661`, 33 `replaced` events and no valid Metal presentation timestamps. Its percentiles are undefined.

On an active display, the **0.8.1** binary (`72d0d45b3c76…`) supplied a Metal presentation timestamp for the warm-up and all 33 requests across eleven bursts. The table below measures elapsed time from the request handler to the first visible loading frame, excluding warm-up. Run 6 committed between bursts four and five. Only the final selection from each burst was applied.

| Native 0.8.1 presentation | Requests | Median (ms) | P95 (ms) | Maximum (ms) |
|---|---:|---:|---:|---:|
| Before commit | 12 | 40.588 | 51.118 | 51.118 |
| After commit | 21 | 40.574 | 41.513 | 50.334 |
| All bursts | 33 | 40.579 | 50.334 | 51.118 |

Use the frozen L1 and demo libraries and the LabSat 4 L1 IQ file specified by [benchmark-history.py](../../../scripts/benchmark-history.py). `BASELINE` is the optimized v0.8.0 binary. The second invocation needs an unlocked macOS display.

```sh
python3 -B scripts/benchmark-overview.py --baseline "$BASELINE" --candidate target/release/gnsscope \
  --out target/overview-081
python3 -B scripts/benchmark-overview.py --baseline "$BASELINE" --candidate target/release/gnsscope \
  --scenes presentation --out target/presentation-081
```

## Research exports

The [comparison export benchmark](../../../scripts/benchmark-comparison-export.py) for [#56](https://github.com/Sereinme/GNSScope/issues/56) builds synthetic indexed L5 archives for six channels at 5 epochs/s. C/N₀ is missing every 257th epoch and peaks at 75 dB-Hz at epoch 1,999. The output is 2,400 × 1,500 at 300 dpi. Each cell represents one fresh release test process. macOS `/usr/bin/time -l` measures peak RSS for the whole process. The export timer starts after the common report is available. CSV includes flush and sync. Other formats encode to memory before writing the test artifact.

| Format | 30 min peak MiB | 30 min ms | 2 h peak MiB | 2 h ms |
|---|---:|---:|---:|---:|
| JSON full-document reference | 23.70 | 199.871 | 53.41 | 790.980 |
| JSON streaming | 10.80 | 195.460 | 10.88 | 783.874 |
| SVG | 12.36 | 197.174 | 12.58 | 786.984 |
| PDF | 12.36 | 197.755 | 12.59 | 802.618 |
| PNG | 28.38 | 417.799 | 28.12 | 857.341 |
| CSV full-document reference | 23.62 | 225.427 | 53.22 | 900.739 |
| CSV streaming | 10.55 | 430.217 | 10.80 | 1,712.404 |

JSON and CSV each matched the full-document reference byte for byte at both durations. An independent pass recomputed all 54,000 and 216,000 channel inputs, including missing values. CSV scans the window twice to keep all 9,000 or 36,000 trace rows before the channel rows. This preserves ordering at the cost of extra read time. JSON scans once. All formats still scan the selected window.

The SVGs contained 4,589 and 5,417 vertices in 36 and 141 segments. Each bucket can retain up to six distinct points in order. Missing intervals separate segments. The original measurements remain available in CSV. The recorded V01 checks also compared JSON and CSV on the entire recording, 3–5 s, the final two seconds and the short final epoch alone. Separate tests covered cancellation, simulated storage exhaustion, cleanup after a failed rename, successful replacement and preservation of a previous file on failure.

```sh
python3 -B scripts/benchmark-comparison-export.py --out target/comparison-081
```

## Desktop regression coverage

The macOS 0.8.1 release test suite passed 328 tests with nine opt-in tests excluded by default. The [Rune suite](../../../scripts/check-rune-workbench.py) passed 283 rendering checks, including English and Chinese settings and the minimum 490 × 400 About window. All twelve [replay interactions](../../../scripts/check-replay-interaction.py) and the [workspace check](../../../scripts/check-u3-workspace.py) passed. The [research UI check](../../../scripts/check-u4-export.py) verified 770 C/N₀ rows, 770 residual rows, 385 height rows, 538 trajectory rows and 9,081 RMS rows. The Python suite passed 37 tests. Formatting and release Clippy with warnings denied passed across the workspace. `actionlint` 1.7.12 passed on the release workflow. See [tagged workflow runs](https://github.com/Sereinme/GNSScope/actions/workflows/release.yml?query=branch%3Av0.8.1) for native package results.
