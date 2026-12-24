# GNSScope 0.8.4 validation · 候选版验收

The [manual build](https://github.com/Sereinme/GNSScope/actions/runs/51656958824) of `0.8.4-dev.1` passed **66 smoke checks across six packages** on 24 December 2026 UTC. All four targets passed the upgrade from 0.8.0. The workflow skipped publication. The [bilingual release notes](../../releases/v0.8.4.md) and their download links target the future stable tag.

[Receiver results](#receiver-results--接收机验证) · [Candidate packages](#cross-platform-candidate--跨平台候选包) · [Local checks](#local-checks--本机构建) · [Upgrade and recovery](#upgrade-and-recovery--升级与回退)

**发布前仍需完成 [#33](https://github.com/Sereinme/GNSScope/issues/33)。** 现有 GPS L5 天空实录中的六颗卫星均广播不健康状态，与同日广播星历一致。[抽查的 12 份 DLR 文件](l5.md#broadcast-health-checks--广播健康位复核)共含 4,059 条 GPS CNAV 记录，L5 健康位均为 1。五分钟仿真可验证连续处理与逐星入解情况，实测定位精度仍待带独立真值、健康广播和完整星历的 5–15 分钟天空实录验证。

## Receiver results · 接收机验证

| Check | Evidence | Result and scope |
| --- | --- | --- |
| [LabSat 4 import](labsat4.md) | Paired `.LS4` and Int8 `.dat` waveforms across three bands | All 9,683,500,000 complex samples matched. Both layouts gave the same L1 C/A, L2C and L5 outputs, including gaps. The L1 format comparison used a coarse position. |
| [L1 C/A cold start](l1-dynamic.md) | Independent moving simulation without a position prior | Two starting offsets produced 251 consecutive five-satellite fixes from 49 s. The forced-loss run recovered all five channels. Four Raw WLS and four filtered runs met the 25 m, 0.6 m/s and 100 ns limits. A separate simulation with partial spoofing yielded no selected fix and has no labeled trajectory for scoring. |
| [L1 C/A filtered time](l1-dynamic.md#workbench-filters--工作台默认滤波) | Direct `.LS4` import and restart with Hatch and Kalman on | [#236](https://github.com/Sereinme/GNSScope/pull/236) reduced the maximum corrected GPS time error over 251 simulated fixes from 1,493.958 to 19.209 ns. RMS fell from 590.701 to 18.583 ns. Every Raw WLS candidate matched the earlier build. |
| [L2C accuracy](l2c-truth.md) | Five minutes of TEX-CUP vehicle IQ and a separate AsteRx4 on the same antenna | First fix at 54.2 s. All 934 fixes matched position and velocity references. Full-recording coverage was 62.27%. Three measurements per epoch left a 59.2 s gap. 3D RMS errors on solved epochs were 8.730 m and 0.1183 m/s. |
| [L5 sky recording](l5.md) | 59.962557 s, six satellites, 54 CRC-valid frames | Bit 54 was set in all 12 MT10s. No qualified pseudoranges, positions or velocities in 300 epochs. All 2,700 G28 reference bits matched. A [separate check](../../../scripts/l5_cnav.py) against the daily DLR file matched all 552 field comparisons across the six PRNs. |
| [L5 simulations](l5.md) | Five minutes moving, 200 s static and two shorter controls | The moving run first fixed at 19.2 s and yielded 1,405 consecutive six-satellite fixes. After the 500 Hz pilot correction all eight static channels contributed to 790 position and velocity solutions. Static velocity RMS fell from 0.0506 to 0.0342 m/s and position RMS rose from 0.2396 to 0.2599 m. |

The [throughput report](throughput.md) identifies the earlier build and settings for the README timings. A separate rerun compared serial processing, parallel acquisition alone, parallel tracking alone and both together using four workers. Ordered observation, event, PVT and final state digests matched across modes for each recording. CTTC yielded 750 fixes in 810 outputs and LabSat 4 yielded 63 in 99. In a separate CTTC forced-loss test, all three affected satellites returned and positioning resumed at epoch 105 after the loss at epoch 79.

## Cross-platform candidate · 跨平台候选包

The workflow built [6564654](https://github.com/Sereinme/GNSScope/commit/65646545efc0a8f41f1c499bf6dbf523b37b59e0). The [merge into `dev/0.8.4`](https://github.com/Sereinme/GNSScope/commit/a69408e7fbb5af79485e724ff0ce5e4ff9a336a2) has the same Git tree. [The next merge](https://github.com/Sereinme/GNSScope/commit/50c82401d80a02f6474c97fa0131ed54db87ee02) added only the offline CNAV comparison, its tests and the L5 report.

| Target | Packages | [Smoke checks](../../../scripts/check-release-smoke.py) | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51656958824/job/159676733905) | Mounted DMG | 11 | Exchanged a temporary app, restarted and checked the new version in About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51656958824/job/159676733899) | Mounted DMG | 11 | Repeated the exchange and restart on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51656958824/job/159676733826) | Installer and portable ZIP | 22 | Inno Setup upgraded the installed copy. Its executable matched the portable build. Both installer version fields read `0.8.4-dev.1`. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51656958824/job/159676733842) | DEB and tar.gz | 22 | APT upgraded the installed copy on Ubuntu 22.04. Its executable matched both archives. The DEB version was `0.8.4~dev.1`. |

Windows and Linux each passed 12 updater tests. Both restored the saved tracking view on two launches, with G16 at 4.100 s, Chinese labels and the light theme. All packages exercised startup, file drop, settings, update recovery, annotation persistence and CSV export to a Unicode path. These tests ran offscreen. [Physical display scaling](https://github.com/Sereinme/GNSScope/issues/87), [system file dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [Chinese input methods](https://github.com/Sereinme/GNSScope/issues/85) still need device checks.

The arm64 job passed 190 receiver tests, 399 desktop tests and three online checks. GitHub had rate-limited the direct attestation lookup in the [first](https://github.com/Sereinme/GNSScope/actions/runs/51649827255/job/159652915047) and [second](https://github.com/Sereinme/GNSScope/actions/runs/51654725829/job/159669345480) builds. After [#238](https://github.com/Sereinme/GNSScope/pull/238), the direct test used read-only job access once, solely for the GitHub attestation endpoint for the expected SHA-256. Package downloads, proxy requests and the desktop updater remained anonymous. Both routes verified the public **0.8.3** arm64 DMG and its build provenance. The checksum fallbacks returned the same digest.

### Candidate checksums · 候选包校验值

The four Actions archives matched the sizes and SHA-256 digests recorded by GitHub. The table identifies the six files inside them. 正式版发布后，请使用对应版本的 `SHA256SUMS` 和构建来源证明核验公开下载包。

| Candidate file | Bytes | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.4-dev.1-macos-arm64.dmg` | 24,958,633 | `c158d925779e17ce72dbae73b5fba1c49a32383d362ed961ca428f7190f23118` |
| `GNSScope-v0.8.4-dev.1-macos-x86_64.dmg` | 27,089,153 | `dd2a0c576789dbec42d1dd5983ed070fe86cab83051f09c8381e66c2cd70a871` |
| `GNSScope-v0.8.4-dev.1-windows-x86_64-setup.exe` | 15,863,931 | `ee385ac381488b871dffeeb29e1ae9fdbe550136143adc91e022efa815c7b285` |
| `GNSScope-v0.8.4-dev.1-windows-x86_64-portable.zip` | 20,073,032 | `9de718ce6868780eb41a78a6efeb73560eb7050aba05b2c4d9d5e301352114c9` |
| `GNSScope-v0.8.4-dev.1-linux-x86_64.deb` | 20,283,870 | `36e04436aeddcc589e8c4286a63e1f035f4a610bdf45fd92ad3e7dac222a1456` |
| `GNSScope-v0.8.4-dev.1-linux-x86_64.tar.gz` | 26,374,346 | `3ca87157d2b5813fffe1f7a3a433ac92d4bc24fe45a03374c42c48f58f37f548` |

Both DMGs passed `hdiutil verify`. Each app passed strict verification of its ad hoc signature, targeted macOS 13.0 and reported `0.8.4` and `0.8.4d1` in the two bundle version fields. Neither app was notarized. Nine of the ten [icon representations](../../../crates/gnsscope/macos/WorkbenchIcon.swift) matched pixel for pixel. In the 1024 × 1024 image, ten pixels differed by one level in a single RGB channel. Alpha matched throughout. The Windows installer and portable executable were unsigned. The ZIP and both Linux packages contained the expected bilingual READMEs, guides and license files. Both Linux packages carried the same desktop entry, icons and executable, with a glibc 2.35 minimum.

### Downloaded arm64 app · 下载版复验

The downloaded executable had UUID `EF786C22-9AF1-3A30-BF4C-5F8E097BEC31` and SHA-256 `8426e78931bd86f8c4cb418ff4fae53cb3b49dffcfb6556eaa9feb93e26ba177`. The mounted app passed all 11 smoke checks again with outbound IP connections blocked. Its saved snapshot and 960-row CSV matched the [local build](#local-checks--本机构建) byte for byte. We copied the full bundle to a private directory, checked its contents against the mounted app and repeated the following tests on isolated libraries.

| Comparison with the local build | Result |
| --- | --- |
| Native workbench | Across 543 renders, all 261,338 elements matched in geometry and focus. There were no layout warnings. Of these image pairs, 376 were pixel-identical. Differences in the other 167 stayed within recorded start times, the export path and their tooltips. With the same saved demo, all 93 run and queue images and their element and accessibility trees matched, including 11 time-dependent tooltips. |
| Layout and status | All 42 palette and layout images matched. Four of the nine L1 C/A status images were identical. The other five differed only in the displayed start time. |
| Receiver and replay | The 251 dynamic L1 C/A fixes, 934 TEX-CUP L2C fixes, 1,405 moving and 790 static L5 simulation fixes reproduced the local results. All 552 DLR field comparisons passed on the sky recording. The 13 replay and four workspace scenarios passed, as did all four `.LS4` modes. |
| Exports and recovery | The five experiment CSVs, figures, report and both long reports matched. V01 and V02 retained the same runs, queues and archive files. The [upgrade and rollback](#upgrade-and-recovery--升级与回退) restored the same cursors. All 29 write-failure checks and 29 integrity checks passed again without skips. Each run detached and removed its 12 temporary disk images. |

## Local checks · 本机构建

The local Apple silicon build used the receiver, desktop sources, lockfile and packaging scripts from [60aaea0](https://github.com/Sereinme/GNSScope/commit/60aaea0bb6fbc17296c84b60a0419c5465208a0d). Its tree matched [334055e](https://github.com/Sereinme/GNSScope/commit/334055e33afb5e5a6209d5a85026dddb6e657ac9). The [only changes for the next workflow](https://github.com/Sereinme/GNSScope/pull/238/files) were in the workflow and the updater tests. The local DMG had SHA-256 `2195e96e72c8fcad8cb28b26c74ba5ca2fa3b932ae87cfe596d213967384216b`. The executable inside had UUID `33CE36DE-3865-33CB-9C51-ABC313F61FFA` and SHA-256 `e78ed519e2d910a63af8f1a4c6ada2b32134e3da3777b35009430ad070d51697`. Native checks used isolated libraries with outbound IP connections blocked.

| Check | Result |
| --- | --- |
| Build and tests | Formatting, workspace release Clippy with warnings denied and 650 Rust tests passed. The Python suite passed 60 tests including the six [CNAV reference tests](../../../scripts/test_l5_cnav.py) added in [#239](https://github.com/Sereinme/GNSScope/pull/239). The test runner used a fixture directory for legacy relative paths to the CTTC IQ and navigation file. Cargo ignored 50 tests by default. Separate runs passed 35 of the 39 opt-in receiver tests. Four require the missing [June 2023 LabSat recording](https://github.com/Sereinme/GNSScope/issues/11). |
| [Online updates](../../../crates/gnsscope/src/updates/tests.rs) | All three local checks passed. Both the direct and proxy routes downloaded the public 0.8.3 arm64 DMG, checked its SHA-256 and verified its build attestation before unpacking it. Both checksum fallbacks agreed. |
| [Native workbench](../../../scripts/check-rune-workbench.py) | 543 renders across 16 viewport sizes, including recorded replay, with no layout warnings. An additional 42 palette and boundary cases and nine L1 C/A status renders passed. All four `.LS4` modes opened, processed, replayed after restart and copied to a draft. |
| [Replay](../../../scripts/check-replay-interaction.py) and [workspace](../../../scripts/check-u3-workspace.py) | 13 replay scenarios and four workspace scenarios passed. L1 C/A exported 43,072 rows. A separate LabSat 4 L2C run produced 334 fixes in 549 epochs. Restart without the IQ reproduced the 4,392-row export. |
| [L5 workbench](../../../scripts/check-l5-workbench.py) | The sky recording reproduced 798 rows waiting for MT10 and 1,002 unhealthy rows. The 90 s simulation produced 115 fixes, with none in either 120-epoch fault window. L2C and L5 search settings changed the set of locks on the same samples. Copying the custom settings reproduced each set. |
| Full recordings | The workbench reproduced 934 TEX-CUP L2C fixes and 1,405 moving and 790 static L5 simulation fixes. Direct import of the two 200 s `.LS4` simulations matched the corresponding `.dat` exports, with 700 L2C and 790 L5 fixes. All eight L5 satellites contributed to every position and velocity solution in the 200 s file. |
| [Archive failures](../../../scripts/check-l5-write-failures.py) | 29 write-failure checks and 29 integrity checks passed without skips. The cases used private libraries and disposable disk images. |
| [Experiment exports](../../../scripts/check-u4-export.py) | Five CSV exports covered 11,544 rows. Recomputing the ten-figure report reproduced all 94,579 bytes. Two archive regressions and the full acquisition grid drawing test also passed. |
| [Long exports](../../../scripts/benchmark-comparison-export.py) | Synthetic six-channel archives covered 9,000 and 36,000 epochs. Streaming CSV and JSON matched the full exports byte for byte. Fresh library copies reproduced the 187,466- and 216,839-byte HTML reports without changing the input files. These tests exercise saved results, with no raw IQ processing. |

## Upgrade and recovery · 升级与回退

The [installer tests](../../../crates/gnsscope/src/updates/install.rs) verified unpacking and replacing a disposable 0.8.0 app with the candidate. The automatic installation test separately exchanged the published 0.8.1 and 0.8.2 apps. The [smoke test](../../../scripts/check-release-smoke.py) on a private copy of the published 0.8.3 app preserved the completed run, G16 at 4.100 s, Chinese labels and light theme through upgrade and restart. The [legacy library test](../../../scripts/check-update-library.py) preserved five completed runs and two queued jobs in V01, one run and one queued job in V02, and six L5 archive files in each library. Replay resumed at epoch 2 and reached epochs 300 and 10 respectively.

按[双语指南](../../../GUIDE.zh-CN.md#备份与回退)分开备份两套库。先用 0.8.3 处理 2 秒天空实录，升级后再处理 0.6 秒 `.LS4`。回退时用 0.8.3 打开升级前备份的副本，两次启动均恢复到第 2/10 历元（0.400 秒）。再用候选版打开升级后备份的副本，两条记录均保留，两次启动都回到第 3/3 历元（0.600 秒）。SQLite 完整性与外键检查通过，已完成记录和分段文件的摘要保持一致。两套备份中的六个事件或历元流均通过 `l5_replay --verify`。

### Release notes preview · 更新摘要

An offline test compiled the [0.8.3 updater](https://github.com/Sereinme/GNSScope/blob/v0.8.3/crates/gnsscope/src/updates.rs) and settings view with a simulated stable offer. It selected the expected six package URLs and retained the manual installation path for ZIP and tar.gz. The first three nonempty lines joined into 125 characters. In both languages and themes, the entire summary and all three action buttons fit after scrolling to the bottom at 490 × 400 and 548 × 608 pt. The [workflow](../../../.github/workflows/release.yml) sets the title to `GNSScope v0.8.4` for that tag. The tag, downloads, public checksums and attestations require separate verification at publication.
