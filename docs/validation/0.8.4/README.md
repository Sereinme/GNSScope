# GNSScope v0.8.4 validation · 正式版与候选版验收

[GNSScope v0.8.4](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.4) was published on **25 December 2026 at 08:40 UTC**. All six public packages matched the tagged build and passed provenance verification. The four platforms passed 66 smoke checks and four upgrades from 0.8.0.

[Public downloads](#public-release--正式发布) · [Receiver results](#receiver-results--接收机验证) · [Candidate packages](#cross-platform-candidate--跨平台候选包) · [Local checks](#local-checks--本机构建) · [Upgrade and recovery](#upgrade-and-recovery--升级与回退)

**健康 L5 长实录验证已延期，由 [#33](https://github.com/Sereinme/GNSScope/issues/33) 继续跟踪。** 现有天空实录的六颗卫星均广播 L5 不健康，严格模式无解。研究和 L1 参考模式均于 26.8 秒首解，随后各获得 167 个连续五星解。[抽查的 15 份 DLR 文件](l5.md#broadcast-health-checks--广播健康位复核)共含 5,017 条 GPS CNAV 记录，L5 健康位均为 1。实测定位精度仍待带独立真值、健康广播和完整星历的 5–15 分钟天空实录验证。

## Public release · 正式发布

The annotated tag `v0.8.4` points to [1a1533d](https://github.com/Sereinme/GNSScope/commit/1a1533d6b8e77c254a4c2a20380dd1c5736217b8). All six jobs in the [tag workflow](https://github.com/Sereinme/GNSScope/actions/runs/51754053442/attempts/1) passed on the first attempt. The public release (ID `497116540`) was marked Latest. Its title, bilingual [notes](../../releases/v0.8.4.md) and 41 links were checked at publication. [#245](https://github.com/Sereinme/GNSScope/issues/245) records the final checks.

| Build and test job | Public packages | Smoke checks | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51754053442/job/159993509518) | DMG | 11 | Exchanged a temporary app, restarted and verified About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51754053442/job/159993509472) | DMG | 11 | Repeated the exchange and restart on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51754053442/job/159993509521) | Installer and portable ZIP | 22 | Inno Setup upgrade and two launches passed. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51754053442/job/159993509549) | DEB and tar.gz | 22 | APT upgrade and two launches passed. |

### Public checksums · 正式包校验值

公开下载与四份 Actions 归档中的对应文件逐字节一致。下表列出 GitHub 记录的文件长度和本机复算的 SHA-256。六个包的摘要均与 [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/SHA256SUMS) 一致。清单本身为 615 字节，摘要为 `393ef5706715cc6a1170b4f5184a56b9e8a350b1084742741132f4c7c49c8358`。

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| [GNSScope-v0.8.4-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-macos-arm64.dmg) | 24,961,825 | `271c5d49e56772e6daa28fe6dad8a7d12e9f3c486393b67c03ff923e60333884` |
| [GNSScope-v0.8.4-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-macos-x86_64.dmg) | 27,088,224 | `ad729f584263f129e36268edbf5694ba15dee813bc4a2536150d07c902f3aefd` |
| [GNSScope-v0.8.4-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-windows-x86_64-setup.exe) | 15,864,980 | `af9a45cc3aa1c5aeae1569c495b8288781302324962768e5da8100fbebc3d3e9` |
| [GNSScope-v0.8.4-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-windows-x86_64-portable.zip) | 20,089,810 | `8ba102e9ddd2e0757b9f2de0cd4f5532aed64189740be96affab93f6fa650068` |
| [GNSScope-v0.8.4-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-linux-x86_64.deb) | 20,360,568 | `001acf136a466e2c972866a553a2b50c61c8b7f69aebd1daa6716473c236fc47` |
| [GNSScope-v0.8.4-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.4/GNSScope-v0.8.4-linux-x86_64.tar.gz) | 26,391,128 | `de25dbf235cedddf4e3cad7fe0e836be108af6aa4c97d010c2dc28e6853700c3` |

`gh attestation verify` verified all six downloads against the same six subjects, `refs/tags/v0.8.4`, source commit, [release workflow](https://github.com/Sereinme/GNSScope/blob/1a1533d6b8e77c254a4c2a20380dd1c5736217b8/.github/workflows/release.yml) and GitHub-hosted runners. The [read-only verification procedure](../../qa.md#release-verification) reproduces these checks from a checkout containing the post-release QA tools. The macOS 13+ apps have ad hoc signatures and lack Apple notarization. The Windows packages are unsigned. Linux requires glibc 2.35 or later and Vulkan.

### Stable app and recovery · 正式版复验与回退

On the tagged source, formatting, Clippy, 656 Rust tests and 61 Python tests passed. Cargo ignored 52 tests by default. Of the 41 opt-in receiver tests, 37 passed and four still need the [June 2023 LabSat recording](https://github.com/Sereinme/GNSScope/issues/11). The [QA launcher](../../qa.md) and its additional Python tests were added after publication.

The public arm64 executable had UUID `BC917C3F-4D9A-37B8-827D-37F08CCEDDEE` and SHA-256 `69b45ca80636fa31d30d86b1459202d94488f135abd09ee5a7b18de46bbf09b0`. It passed 543 native renders, 42 palette and layout cases, 13 replay and four workspace scenarios, plus 29 write-failure and 29 integrity checks without skips. Of the 543 renders, 376 were pixel-identical to the local stable build. Remaining differences were confined to times, export paths and their tooltips. All 93 fixed-demo images and all 42 palette images matched.

The packaged app reproduced 251 dynamic L1 C/A fixes, 934 TEX-CUP L2C fixes and 1,405 moving synthetic L5 fixes under each policy. The three short L5 sky runs retained the original broadcast flags. Restart still allowed replay after the `.LS4` copies were taken offline. [Device checks](../../qa.md#device-checks) remain open.

在 Apple silicon 的隔离副本上，0.8.3 更新器经 GitHub 直连和 gh-proxy 下载正式 DMG，两条路径均通过完整性和构建来源验证，单独读取校验清单的回退路径也得到相同摘要。八种语言、主题及窗口组合均能完整显示摘要。模拟新版本启动失败后恢复到 0.8.3，再次升级至 0.8.4 并重启，仍选中 G16、4.100 秒、中文和浅色主题。分别恢复升级前后的 L5 库副本，旧版回到 0.400 秒，新版回到 0.600 秒。两套备份独立保留，详见[备份与回退](../../../GUIDE.zh-CN.md#备份与回退)。

## Receiver results · 接收机验证

| Check | Evidence | Result and scope |
| --- | --- | --- |
| [LabSat 4 import](labsat4.md) | Paired `.LS4` and Int8 `.dat` waveforms across three bands | All 9,683,500,000 complex samples matched. Both layouts gave the same L1 C/A, L2C and L5 outputs, including gaps. The L1 format comparison used a coarse position. |
| [L1 C/A cold start](l1-dynamic.md) | Independent moving simulation without a position prior | Two starting offsets produced 251 consecutive five-satellite fixes from 49 s. The forced-loss run recovered all five channels. Four Raw WLS and four filtered runs met the 25 m, 0.6 m/s and 100 ns limits. A separate simulation with partial spoofing yielded no selected fix and has no labeled trajectory for scoring. |
| [L1 C/A filtered time](l1-dynamic.md#workbench-filters--工作台默认滤波) | Direct `.LS4` import and restart with Hatch and Kalman on | [#236](https://github.com/Sereinme/GNSScope/pull/236) reduced the maximum corrected GPS time error over 251 simulated fixes from 1,493.958 to 19.209 ns. RMS fell from 590.701 to 18.583 ns. Every Raw WLS candidate matched the earlier build. |
| [L2C accuracy](l2c-truth.md) | Five minutes of TEX-CUP vehicle IQ and a separate AsteRx4 on the same antenna | First fix at 54.2 s. All 934 fixes matched position and velocity references. Full-recording coverage was 62.27%. Three measurements per epoch left a 59.2 s gap. 3D RMS errors on solved epochs were 8.730 m and 0.1183 m/s. |
| [L5 sky recording](l5.md#health-policies--健康检查策略) | 59.962557 s, six satellites, 54 CRC-valid frames | All 12 MT10s reported healthy L1 and unhealthy L5. Strict produced zero ranges and fixes. Research and L1 reference each produced 167 consecutive five-satellite position and velocity solutions from 26.8 s. The file lacks independent antenna truth. All 2,700 G28 bits and [552 DLR field comparisons](../../../scripts/l5_cnav.py) matched. |
| [L5 simulations](l5.md) | Five minutes moving, 200 s static and two shorter controls | The moving run first fixed at 19.2 s and yielded 1,405 consecutive six-satellite fixes. After the 500 Hz pilot correction all eight static channels contributed to 790 position and velocity solutions. Static velocity RMS fell from 0.0506 to 0.0342 m/s and position RMS rose from 0.2396 to 0.2599 m. |

The [throughput report](throughput.md) identifies the earlier build and settings for the README timings. A separate rerun compared serial processing, parallel acquisition alone, parallel tracking alone and both together using four workers. Ordered observation, event, PVT and final state digests matched across modes for each recording. CTTC yielded 750 fixes in 810 outputs and LabSat 4 yielded 63 in 99. In a separate CTTC forced-loss test, all three affected satellites returned and positioning resumed at epoch 105 after the loss at epoch 79.

## Cross-platform candidate · 跨平台候选包

The [manual build](https://github.com/Sereinme/GNSScope/actions/runs/51742963083) of `0.8.4-dev.1` passed 66 smoke checks and all four upgrades on 25 December 2026 UTC. The workflow skipped publication. The following checksums, downloaded app and local comparisons describe that candidate.

The workflow built [9136d75](https://github.com/Sereinme/GNSScope/commit/9136d7557e4b66e32836b1b1c0546ac6eb219d24) on `dev/0.8.4` after [#242](https://github.com/Sereinme/GNSScope/pull/242) added the L5 health policies. The [first Intel Mac job](https://github.com/Sereinme/GNSScope/actions/runs/51742963083/job/159958074183) could not connect to GitHub to fetch the pinned `serde_json` revision. We retried only that job, keeping the same commit and lockfile.

| Target | Packages | [Smoke checks](../../../scripts/check-release-smoke.py) | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51742963083/job/159958074110) | Mounted DMG | 11 | Exchanged a temporary app, restarted and checked the new version in About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51742963083/job/159971008184) | Mounted DMG | 11 | Repeated the exchange and restart on Intel. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51742963083/job/159958074170) | Installer and portable ZIP | 22 | Inno Setup upgraded the installed copy. Its executable matched the portable build. Both installer version fields read `0.8.4-dev.1`. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51742963083/job/159958074089) | DEB and tar.gz | 22 | APT upgraded the installed copy on Ubuntu 22.04. Its executable matched both archives. The DEB version was `0.8.4~dev.1`. |

Windows and Linux each passed 12 updater tests. Both restored the saved tracking view on two launches, with G16 at 4.100 s, Chinese labels and the light theme. All packages exercised startup, file drop, settings, update recovery, annotation persistence and CSV export to a Unicode path. These tests ran offscreen. [Physical display scaling](https://github.com/Sereinme/GNSScope/issues/87), [system file dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [Chinese input methods](https://github.com/Sereinme/GNSScope/issues/85) still need device checks.

The arm64 job passed 190 receiver tests, 403 desktop tests and three online checks. After [#238](https://github.com/Sereinme/GNSScope/pull/238), the direct CI test used read-only job access once, solely for the GitHub attestation endpoint for the expected SHA-256. Package downloads, proxy requests and the desktop updater remained anonymous. Both routes verified the public **0.8.3** arm64 DMG and its build provenance. The checksum fallbacks returned the same digest.

### Candidate checksums · 候选包校验值

The four Actions archives matched the sizes and SHA-256 digests recorded by GitHub. The table identifies the six files inside them. 核验公开下载请使用[正式包校验值](#public-checksums--正式包校验值)。

| Candidate file | Bytes | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.4-dev.1-macos-arm64.dmg` | 24,960,880 | `0fa4f1e256411905d9e3dd7115e00efb7db8421adf7e8ae4eb80c9c23f47aa6c` |
| `GNSScope-v0.8.4-dev.1-macos-x86_64.dmg` | 27,029,591 | `00126dfa5af50fd51f7f0003bbcac9187db2e172c46fdec79b5eae2e42c08238` |
| `GNSScope-v0.8.4-dev.1-windows-x86_64-setup.exe` | 15,865,898 | `edd3e41a9f3d91d144aa50caaa92e081e354e25bac48e487380554489962c640` |
| `GNSScope-v0.8.4-dev.1-windows-x86_64-portable.zip` | 20,089,637 | `f82a3ea58d298f8136f2b20eb1f194f65116d2d382d778c192dadd55e05cfaab` |
| `GNSScope-v0.8.4-dev.1-linux-x86_64.deb` | 20,358,134 | `69368985eddd22725bab5a7950e85deb539ffd34ee1ea51f82e736f82c8d4577` |
| `GNSScope-v0.8.4-dev.1-linux-x86_64.tar.gz` | 26,391,951 | `983c6d8f8c845fa4ec671ad8d8a83fe577456a099a3b5d26b4ee08d5bcaade8b` |

Both DMGs passed `hdiutil verify`. Each app passed strict verification of its ad hoc signature, targeted macOS 13.0 and reported `0.8.4` and `0.8.4d1` in the two bundle version fields. Neither app was notarized. Nine of the ten [icon representations](../../../crates/gnsscope/macos/WorkbenchIcon.swift) matched pixel for pixel. In the 1024 × 1024 image, ten pixels differed by one level in a single RGB channel. Alpha matched throughout. The Windows installer and portable executable were unsigned. The ZIP and both Linux packages contained the expected bilingual READMEs, guides and license files. Both Linux packages carried the same desktop entry, icons and executable, with a glibc 2.35 minimum.

### Downloaded arm64 app · 下载版复验

The downloaded executable had UUID `1601C461-11AD-3A26-AB2F-07B794681614` and SHA-256 `fef8489bf67f7fef621ee37cc68b6512faa9db84afc72a6a063fc2c5949b3fee`. The mounted app passed all 11 smoke checks again with outbound IP connections blocked. Its saved snapshot and 960-row CSV matched the [local build](#local-checks--本机构建) byte for byte. We copied the full bundle to a private directory, checked its contents against the mounted app and repeated the following tests on isolated libraries.

| Comparison with the local build | Result |
| --- | --- |
| Native workbench | We checked 261,388 elements and 135,204 accessibility nodes across 543 renders. Geometry and focus matched throughout, with no layout warnings. Of the image pairs, 376 were pixel-identical. Differences in the other 167 stayed within recorded start times, the export path and their tooltips. With the same saved demo, all 93 run and queue images and their element and accessibility trees matched, including 11 time-dependent tooltips. |
| Layout and status | All 42 palette and layout images and 21 L5 policy images matched pixel for pixel. Four of the nine L1 C/A status images were identical. The other five differed only in the displayed start time. |
| Receiver and replay | The 251 dynamic L1 C/A fixes, 934 TEX-CUP L2C fixes, 1,405 moving and 790 static L5 simulation fixes reproduced the local results. The 13 replay and four workspace scenarios passed, as did all four `.LS4` modes. |
| [L5 policies](l5.md#health-policies--健康检查策略) | The three sky runs matched the local CSVs, events and decoded messages. All 552 DLR field comparisons passed. A [packed copy](labsat4.md#full-recordings--全长对照) gave the same results. Both builds agreed on satellite sets and outage windows in the mixed-health and fault simulations. Each build reproduced both comparison reports byte for byte from a copy of the other build's run library. |
| [Healthy L5 simulation](l5.md#results-by-input--各输入的结果) | The downloaded app reproduced all 1,405 six-satellite fixes under each policy. Across 9,000 rows per export, only the policy and research warning fields differed. Replay reproduced each export. The [separate core benchmark](l5.md#processing-cost--处理开销) ran at 4.41–4.52× real time on this input. |
| Exports and recovery | The five experiment CSVs, figures, report and both long reports matched. V01 and V02 retained the same runs, queues and archive files. The [upgrade and rollback](#upgrade-and-recovery--升级与回退) restored the same cursors. All 29 write-failure checks and 29 integrity checks passed again without skips. Each run detached and removed its 12 temporary disk images. |

## Local checks · 本机构建

The local Apple silicon build used the receiver, desktop sources, lockfile and packaging scripts from [384fa55](https://github.com/Sereinme/GNSScope/commit/384fa550b1d14119e31b55edcab3ec015802a525). The [merge into `dev/0.8.4`](https://github.com/Sereinme/GNSScope/commit/9136d7557e4b66e32836b1b1c0546ac6eb219d24) has the same Git tree. The local DMG had SHA-256 `3a0688289fda152c5cfceb6a9f7db5e7221250b1267348dbf66e256fd276f546`. The executable inside had UUID `1D431C10-8924-3158-8F44-52CA16ECF0D8` and SHA-256 `0ec83254ea2d668e29fd83ba55db1e128b1e028e9bab08b2fe8ab615d27f19a1`. Native checks used isolated libraries with outbound IP connections blocked.

| Check | Result |
| --- | --- |
| Build and tests | Formatting, workspace release Clippy with warnings denied and 656 Rust tests passed. All 61 Python tests passed, including the [CNAV reference](../../../scripts/test_l5_cnav.py) and [policy checks](../../../scripts/test_l5_accuracy.py). The test runner used a fixture directory for legacy relative paths to the CTTC IQ and navigation file. Cargo ignored 52 tests by default. Separate runs passed 37 of the 41 opt-in receiver tests. Four require the missing [June 2023 LabSat recording](https://github.com/Sereinme/GNSScope/issues/11). |
| [Online updates](../../../crates/gnsscope/src/updates/tests.rs) | The proxy verified and unpacked the 0.8.3 arm64 DMG. Both checksum fallbacks agreed. The first direct download timed out. Three retries completed the download, then the anonymous attestation lookup returned [`RateLimit` (HTTP 403 or 429)](../../../crates/gnsscope/src/updates/provenance.rs). A separate `gh attestation verify` check tied the same digest to the repository's `v0.8.3` release workflow on a GitHub-hosted runner. |
| [Native workbench](../../../scripts/check-rune-workbench.py) | 543 renders across 16 viewport sizes, including recorded replay, with no layout warnings. An additional 42 palette and boundary cases and nine L1 C/A status renders passed. All four `.LS4` modes opened, processed, replayed after restart and copied to a draft. |
| [Replay](../../../scripts/check-replay-interaction.py) and [workspace](../../../scripts/check-u3-workspace.py) | 13 replay scenarios and four workspace scenarios passed. L1 C/A exported 43,072 rows. A separate LabSat 4 L2C run produced 334 fixes in 549 epochs. Restart without the IQ reproduced the 4,392-row export. |
| [L5 workbench](../../../scripts/check-l5-workbench.py) | All policies waited for MT10 for 798 channel rows. Strict rejected the next 1,002 sky measurements. Both research modes used 835 of those ranges. Their comparison reports rebuilt byte for byte. Twelve additional checks covered the two opt-in settings in English and Chinese at three window sizes. L2C and L5 search settings changed the set of locks on the same samples. Copying the custom settings reproduced each set. |
| [Health and ephemeris controls](l5.md#different-l1-and-l5-flags--分别验证两种健康位) | With mixed health flags, Strict, Research and L1 reference used five, six and four satellites respectively. In the [90 s simulation](l5.md#health-and-ephemeris-faults--健康位与星历故障), all three modes agreed on 115 fixes. The two opt-in modes each added 120 fixes while L5 alone was flagged unhealthy. All three withheld fixes for the 120 epochs with expired ephemerides. |
| Full recordings | The workbench reproduced 934 TEX-CUP L2C fixes and 1,405 moving and 790 static L5 simulation fixes. Direct import of the two 200 s `.LS4` simulations matched the corresponding `.dat` exports, with 700 L2C and 790 L5 fixes. All eight L5 satellites contributed to every position and velocity solution in the 200 s file. |
| [Archive failures](../../../scripts/check-l5-write-failures.py) | 29 write-failure checks and 29 integrity checks passed without skips. The cases used private libraries and disposable disk images. |
| [Experiment exports](../../../scripts/check-u4-export.py) | Five CSV exports covered 11,544 rows. Recomputing the ten-figure report reproduced all 94,579 bytes. Two archive regressions and the full acquisition grid drawing test also passed. |
| [Long exports](../../../scripts/benchmark-comparison-export.py) | Synthetic six-channel archives covered 9,000 and 36,000 epochs. Streaming CSV and JSON matched the full exports byte for byte. Fresh library copies reproduced the 187,466- and 216,839-byte HTML reports without changing the input files. These tests exercise saved results, with no raw IQ processing. |

## Upgrade and recovery · 升级与回退

The [installer tests](../../../crates/gnsscope/src/updates/install.rs) verified unpacking and replacing a disposable 0.8.0 app with the candidate. The automatic installation test separately exchanged the published 0.8.1 and 0.8.2 apps. The [smoke test](../../../scripts/check-release-smoke.py) on a private copy of the published 0.8.3 app preserved the completed run, G16 at 4.100 s, Chinese labels and light theme through upgrade and restart. The [legacy library test](../../../scripts/check-update-library.py) preserved five completed runs and two queued jobs in V01, one run and one queued job in V02, and six L5 archive files in each library. Replay resumed at epoch 2 and reached epochs 300 and 10 respectively.

We saved and reloaded version 5 presets for both research policies with Int8 and native `.LS4` input. The published 0.8.3 app and the [previous candidate](https://github.com/Sereinme/GNSScope/actions/runs/51656958824) each rejected all four presets with `Unsupported preset version`. All eight checks left the preset files unchanged and created no runs.

按[双语指南](../../../GUIDE.zh-CN.md#备份与回退)分开备份两套库。先用 0.8.3 处理 2 秒天空实录，升级后再处理 0.6 秒 `.LS4`。回退时用 0.8.3 打开升级前备份的副本，两次启动均恢复到第 2/10 历元（0.400 秒）。再用候选版打开升级后备份的副本，两条记录均保留，两次启动都回到第 3/3 历元（0.600 秒）。SQLite 完整性与外键检查通过，已完成记录和分段文件的摘要保持一致。两套备份中的六个事件或历元流均通过 `l5_replay --verify`。

### Release notes preview · 更新摘要

An offline test compiled the [0.8.3 updater](https://github.com/Sereinme/GNSScope/blob/v0.8.3/crates/gnsscope/src/updates.rs) and settings view with a simulated stable offer. It selected the expected six package URLs and retained the manual installation path for ZIP and tar.gz. The first three nonempty lines joined into 125 characters. In both languages and themes, the entire summary and all three action buttons fit after scrolling to the bottom at 490 × 400 and 548 × 608 pt. The [public release checks](#public-release--正式发布) repeated the update and recovery checks with the published offer.
