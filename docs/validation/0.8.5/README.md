# GNSScope v0.8.5 validation · 发行验收

[Release notes / 发行说明](../../releases/v0.8.5.md) · [Release workflow](../../../.github/workflows/release.yml) · [Reproduction / 复现](../../qa.md) · [Previous release](../0.8.4/README.md)

## Scope · 验证范围

The [0.8.5 release PR](https://github.com/Sereinme/GNSScope/pull/253) covers in-app updates, independent L2C and L5 quality limits, and the Rune workbench. The [release checklist](../../releases/README.md) separates the manually dispatched build from the tag build. For public downloads, use the [checksum list](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/SHA256SUMS) from the same release.

本文记录[正式包校验值](#public-checksums--正式包校验值)、[旧版升级与回退](#stable-app-and-recovery--正式版复验与回退)及[验证边界](#limitations--验证边界)。[发行任务 #272](https://github.com/Sereinme/GNSScope/issues/272) 跟踪本次验收。[标签中的报告](https://github.com/Sereinme/GNSScope/blob/v0.8.5/docs/validation/0.8.5/README.md)保留发布前的结果。

## Public release · 正式发布

GitHub published [GNSScope v0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) at `2026-12-25T19:33:49Z` and marked it Latest (release `497655248`). The annotated tag points to [the merge of #253](https://github.com/Sereinme/GNSScope/commit/903006694c92649ca19e0b57dfd588ba860e3a83). Only this validation report changed between the candidate and the tag. All six jobs passed in [workflow attempt 1](https://github.com/Sereinme/GNSScope/actions/runs/51834659358/attempts/1). We checked the public title, the [bilingual notes](../../releases/v0.8.5.md) and all 37 links, covering 23 distinct destinations.

| Target | Packages | Smoke checks | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51834659358/job/160251326601) | DMG | 11 | Replaced an isolated app, restarted and checked About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51834659358/job/160251326616) | DMG | 11 | Repeated the exchange on an Intel Mac. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51834659358/job/160251326668) | Installer and ZIP | 22 | Upgraded with Inno Setup and verified two launches. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51834659358/job/160251326590) | DEB and tar.gz | 22 | Upgraded with APT on Ubuntu 22.04 and verified two launches. |

### Public checksums · 正式包校验值

六个公开下载均与正式工作流四份归档中的对应文件逐字节一致。本机复算的 SHA-256 与 GitHub 记录和 [SHA256SUMS](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/SHA256SUMS) 一致。清单本身为 615 字节，SHA-256 为 `9b00a322b280776eca6bfb2dcbcedec9715e85e29709c6f01198ff182eead85d`。

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| [GNSScope-v0.8.5-macos-arm64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-macos-arm64.dmg) | 24,946,865 | `c0f0e720e047103350585ad4d4d86ced7d219ba0327137b201286560928146c6` |
| [GNSScope-v0.8.5-macos-x86_64.dmg](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-macos-x86_64.dmg) | 27,048,522 | `046d105d5f86165804f8577601842e4d2789aecb89a6fd7b5300fb0ea9b1c9cb` |
| [GNSScope-v0.8.5-windows-x86_64-setup.exe](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-windows-x86_64-setup.exe) | 15,879,733 | `ab5d4c38707cfdf712eccc9bf11d51175be105a77b7050a8a4efc0039c90684f` |
| [GNSScope-v0.8.5-windows-x86_64-portable.zip](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-windows-x86_64-portable.zip) | 20,083,255 | `f6b62d6a17c454915578eaf99b6a310631e59e7e0147e7bbee7118caf548e506` |
| [GNSScope-v0.8.5-linux-x86_64.deb](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-linux-x86_64.deb) | 20,353,704 | `c38350a6ef748308956b4f21c78a5f5cf3052432f7e09cf055b2b534565223f1` |
| [GNSScope-v0.8.5-linux-x86_64.tar.gz](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/GNSScope-v0.8.5-linux-x86_64.tar.gz) | 26,378,911 | `4a53a5a341bb0db13e92cb25bd1ee230f1ef6693004a572b7237ca7d9e36fd11` |

The [read-only verifier](../../qa.md#release-verification) ran `gh attestation verify` on every package. Each verification covered the same six files, `refs/tags/v0.8.5`, commit `903006694c92649ca19e0b57dfd588ba860e3a83`, the [release workflow](https://github.com/Sereinme/GNSScope/blob/903006694c92649ca19e0b57dfd588ba860e3a83/.github/workflows/release.yml) and a GitHub-hosted runner. The macOS 13+ apps passed ad hoc signature checks and lack Apple notarization. Both Windows packages are unsigned. Linux requires glibc 2.35 or later and Vulkan.

The macOS and Linux executables matched the candidate. The two Windows portable executables differed in 24 bytes, all within PE timestamps and the CodeView identifier. Each Windows installer delivered the same executable as its matching ZIP. Use the public checksums above for downloads.

### Stable app and recovery · 正式版复验与回退

Formatting, Clippy, 670 Rust workspace tests and 100 Python tests passed on the tagged source. Python skipped none. Cargo ignored 52 tests by default. The [separate candidate checks](#local-checks--本机构建) covered 48 of them. Four still require the June 2023 recording.

The public Apple silicon executable had UUID `D30CFC17-94F6-3156-BE80-0CA45F563F3E` and SHA-256 `b186be127786260d2d3bff3343cf8a6c48e25b3a59cf3afc6765f2983d6a94f4`. It passed 11 smoke checks on the read-only DMG with outbound IP blocked. An isolated copy produced 698 native renders. Of these, 523 matched the local build pixel for pixel. Differences in the other 175 were confined to recorded times, paths and related tooltips. All 13 replay and four workspace cases passed. The 18 receiver CSVs, five experiment CSVs and ten-figure HTML report matched the local build byte for byte. Both library upgrades, 29 write-failure cases and 29 archive integrity checks passed.

The app reproduced 251 simulated L1 C/A fixes and 934 L2C fixes with independent TEX-CUP reference samples. On the five-minute healthy L5 simulation, each policy yielded 1,405 fixes. When simulated L1 and L5 health flags disagreed, Strict used G02–G06, Research used G01–G06 and L1 reference used G01 and G04–G06. The recorded MT10 bits were identical across policies. The [short L5 sky recording](#receiver-results--接收机验证) still yielded zero fixes under Strict and 167 under each research policy.

0.8.4 更新器经 gh-proxy 下载正式版 DMG，通过完整性和构建来源验证。选择 GitHub 线路并使用本机已配置的 macOS HTTPS 代理时，完整流程也通过了。两条线路单独读取校验清单得到相同摘要。旧版更新页均识别出 0.8.5，GitHub 线路显示双语摘要，gh-proxy 线路按设计隐藏中转的正文。正式版经两条线路检查后均显示已是最新版本。

**直连限制。** 不经系统代理时，首次和最后一次 GitHub 直连均下载了完整 DMG，但请求来源证明时遇到限流，未进入解包步骤。中间一次重试未能取得版本信息。此网络条件下未验证完整升级路径。

0.8.3 和 0.8.4 的更新器均接受六个正式包及其来源证明。两套隔离安装在模拟启动失败后均自动恢复到各自的原版。再次升级至 0.8.5 并重启，仍选中 G16，游标停在 4.100 秒，保留中文和浅色主题。0.8.4 能保存的六种更新设置和两种人工构造的冲突设置均保留了原线路及启动检查偏好。重新保存时只移除了旧的自动安装字段。分别从[独立备份](../../../GUIDE.zh-CN.md#备份与回退)恢复两套 L5 库，旧版回到 0.400 秒，新版回到 0.600 秒。[上一版](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.4)的六个包及校验清单保持不变。

## Development checks · 开发阶段

- [Updates](https://github.com/Sereinme/GNSScope/pull/254) exercised both download routes, the checksum fallback, application exchange and legacy libraries on isolated macOS copies.
- [Receiver limits](https://github.com/Sereinme/GNSScope/pull/256) changed one threshold at a time. With the defaults, the L2C epoch CSV and the L5 epoch CSV for each of the three policies matched 0.8.4 byte for byte. Tightening the velocity limit alone left position and time unchanged. Versions 6 and 7 of the preset format require 0.8.5 or later.
- [Workbench](https://github.com/Sereinme/GNSScope/pull/271) compared 256 pairs of native frames across two languages and two themes. In the built-in example G16 reads 36.2 dB-Hz at 4 s. At 6 s the trace breaks and the cursor has no measurement. These are simulated data.

## Local checks · 本机构建

The local release build used [b7f4550](https://github.com/Sereinme/GNSScope/commit/b7f455011998520546d22b60300030b3e2f2399f) on macOS 27.3.1 arm64. The desktop manifest, lockfile, About page and bundle all reported 0.8.5. The local DMG had SHA-256 `c228304d21cac5a036dff4abbf06237fa993ba794c2a1b143d6ac00ef6cf7da2`. Its executable had UUID `192B53FF-34A4-3DF6-81A2-3B336FF92DAC` and SHA-256 `96cb2a658a49d0c9e07999c7baad63e73901ac0358850aaf7123bb162d71be79`.

| Check | Result |
| --- | --- |
| Source | Formatting and release Clippy passed with warnings denied. All 670 workspace tests passed, including the 610 library and binary tests. All 100 Python tests passed with zero skips. |
| Opt-in tests | Cargo ignored 52 tests by default. Separate runs passed 37 receiver and 11 desktop tests. Four receiver tests require the [June 2023 LabSat recording](https://github.com/Sereinme/GNSScope/issues/11). |
| [Rune](../../../scripts/check-rune-workbench.py) | 698 renders across 18 viewport sizes included the recorded loss event, English and Chinese, both themes, 540 × 520 and 1568 × 900. The trees contained 384,992 elements and 195,103 accessibility nodes with zero layout warnings. The local executable and the packaged app each passed 11 smoke checks. |
| Replay and exports | 13 replay scenarios and four workspace scenarios passed. Five CSVs contained 11,544 rows. The ten-figure HTML report reproduced byte for byte. The original processing runs stayed unchanged. |
| Storage | The 30-minute and two-hour tests used synthetic epoch events. Archive checks and streaming export comparisons passed. All 29 write-failure and 29 integrity checks passed without skips. |
| Online updater | The 0.8.5 test build downloaded the public 0.8.4 arm64 DMG over GitHub and gh-proxy. Both routes verified the digest and build provenance. Both checksum fallbacks agreed. |

## Receiver results · 接收机验证

| Input | Result |
| --- | --- |
| CTTC and LabSat 4 L1 C/A recordings | Each recording produced identical ordered observation, event, PVT and final state digests across serial execution, parallel acquisition, parallel tracking and both together. CTTC yielded 750 fixes in 810 outputs and LabSat 4 yielded 63 in 99. In a separate forced-loss run, G01, G11 and G17 returned and CTTC positioning resumed at epoch 105 after the loss at epoch 79. |
| [Moving L1 C/A simulation](../0.8.4/l1-dynamic.md) and [paired files](../0.8.4/labsat4.md) | The unaided cold-start and forced recovery checks passed. The `.LS4` and Int8 L1 C/A inputs each gave 251 fixes and 1,393 raw observations. The L2C, CM and L5 pairs also passed. |
| LabSat 4 L2C | Restart with IQ offline reproduced 4,392 rows over 549 epochs. The desktop matched the core on 48 fields and rejected all 33 negative controls. The independent S4 comparison matched 64 frames, 2,672 ranges and 334 fixes. |
| LabSat 4 L5 | All 12 MT10s on the 59.96 s sky recording flagged L5 as unhealthy. The first 798 channel rows awaited MT10. Strict rejected the next 1,002 ranges. Research and L1 reference each qualified 1,002 ranges, used 835 and produced 167 consecutive five-satellite fixes from 26.8 s. The three runs preserved the broadcast flags. |
| Independent tracking checks | S1 reproduced 5,482 CM and 2,998 Q5 tracking blocks. G28 passed CRC on eight CM and nine I5 frames. All 5,100 single-bit changes failed CRC. These two recordings do not overlap in time. |
| Strict L5 simulations | The 36 s static and 90 s moving inputs yielded 85 and 115 fixes with no truth mismatches. Maximum position errors were 0.345 m and 0.354 m rounded up to the nearest millimetre. |

### Quality limits · 分信号质量门限

每次从默认设置复制到草稿，只改一项门限，再用同一份完整实录新建分析。L5 在此项检查中显式选用研究策略，以便检验健康检查之后的测距、定位与速度门限。下表分别统计跟踪锁定行、合格伪距、定位解和速度解。默认门限下的 L2C 实录、三种 L5 策略实录以及 90 秒 L5 动态仿真共五份历元 CSV 与 0.8.4 逐字节一致。

| [Changed setting](../../../scripts/check-cnav-quality.py) | L2C locks / ranges / fixes / velocities | L5 Research locks / ranges / fixes / velocities |
| --- | ---: | ---: |
| Defaults | 4,392 / 2,672 / 334 / 334 | 1,800 / 1,002 / 167 / 167 |
| Tracking power ≥ 100× | 3,828 / 2,078 / 334 / 334 | 1,751 / 857 / 167 / 167 |
| Ranging C/N₀ ≥ 50 dB-Hz | 4,392 / 334 / 0 / 0 | 1,800 / 193 / 0 / 0 |
| Minimum of 9 satellites for L2C or 6 for L5 | 4,392 / 2,672 / 0 / 0 | 1,800 / 1,002 / 0 / 0 |
| Velocity residual ≤ 0.02 m/s for L2C or 0.1 m/s for L5 | 4,392 / 2,672 / 334 / 277 | 1,800 / 1,002 / 167 / 105 |

Only the velocity fields changed when the velocity limit was tightened. Loading the custom preset and processing the same input again reproduced the complete CSV for each signal.

## Upgrade and recovery · 升级与回退

所有升级均使用独立的应用和解算任务库副本。旧版 0.8.4 来自[上一版公开下载](../0.8.4/README.md#public-release--正式发布)。两套库均校验了 SQLite 完整性、外键、选中记录、队列、回放位置和归档文件。重启后 V01 和 V02 分别恢复到第 2 / 300 和第 2 / 10 历元。

| Library | Records preserved | Queued jobs | Unchanged L5 files |
| --- | ---: | ---: | ---: |
| V01 | 5 | 2 | 6 |
| V02 | 1 | 1 | 6 |

- 0.8.5 能原样读写 0.8.4 保存的格式 3 和 5 预设。0.8.4 读取带自定义门限的格式 6 和 7 时明确提示不支持，原文件保持不变。
- 分别保留升级前后的[完整备份](../../../GUIDE.zh-CN.md#备份与回退)。用 0.8.4 打开旧备份副本，原记录恢复到 0.400 秒。用 0.8.5 打开新备份副本，保留原记录和新增的 `.LS4` 记录，后者恢复到 0.600 秒。再次启动后两套副本均保持原位置。
- 旧版更新器的 135 字符双语摘要在中英文、明暗主题和 490 × 400、548 × 608 共八个初始视图中完整可读。最小英文窗口滚到底部时，摘要上部随页面移出视口。回到顶部后全文可见，下载、手动安装和稍后更新按钮均可用。

## Cross-platform candidate · 跨平台候选包

The [manual workflow](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/attempts/1) built [b7f4550](https://github.com/Sereinme/GNSScope/commit/b7f455011998520546d22b60300030b3e2f2399f) from `dev/0.8.5`. All four targets passed on the first attempt. The workflow skipped publication. The candidate carries the final version number, 0.8.5.

| Target | Packages | Smoke checks | Upgrade from 0.8.0 |
| --- | --- | ---: | --- |
| [macOS arm64](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/job/160241401999) | DMG | 11 | Replaced an isolated app, restarted and checked About. |
| [macOS x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/job/160241402027) | DMG | 11 | Repeated the exchange on an Intel Mac. |
| [Windows x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/job/160241402000) | Installer and ZIP | 22 | Upgraded with Inno Setup and verified two launches. |
| [Linux x86_64](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/job/160241401994) | DEB and tar.gz | 22 | Upgraded with APT on Ubuntu 22.04 and verified two launches. |

Both macOS 13+ DMGs passed disk image, architecture and ad hoc signature verification. The apps lack Apple notarization. Windows and Linux each passed 13 updater tests. The unsigned Windows installer reported 0.8.5 in both version fields. Its installed executable matched the portable copy. The Linux packages contained identical x86_64 executables, desktop entries and icons, with a glibc 2.35 minimum. The ZIP, DEB and tar.gz contained the matching bilingual guides, READMEs and license files.

The 0.8.4 updater selected all six packages from simulated release metadata and checked their actual sizes and SHA-256 digests. On an isolated Apple silicon installation, a simulated launch failure restored the original 0.8.4 executable. A subsequent upgrade and restart retained G16 at 4.100 s, Chinese labels and the light theme. Public provenance checks require the tagged packages.

### Candidate checksums · 候选包校验值

四份 Actions 归档的大小及 SHA-256 均与 GitHub 记录一致。下表仅用于识别归档中的候选文件。校验公开下载时请使用[正式版校验清单](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/SHA256SUMS)。

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `GNSScope-v0.8.5-macos-arm64.dmg` | 25,083,675 | `ff2680c8313b3c4730095a71d95405b8683dd1e2c05892d0716caf4a60a397ee` |
| `GNSScope-v0.8.5-macos-x86_64.dmg` | 27,022,833 | `0a6500f1880d759d55242bcca95a1128bd8e21a0a6b01f601c7bbd10cbfd20cd` |
| `GNSScope-v0.8.5-windows-x86_64-setup.exe` | 15,878,778 | `24bea8fde69002d7d413f0109f5e49f6334ca6e8f198066c99fc1882516bc18e` |
| `GNSScope-v0.8.5-windows-x86_64-portable.zip` | 20,083,257 | `be6fe87c2aa9cc21ca98377c57534040474a83bef563c6f4908332be8d2a7faf` |
| `GNSScope-v0.8.5-linux-x86_64.deb` | 20,350,224 | `d78e7305e43c2c7fef04965a0f5b95808a7734aadd6a14ed8fe5b0a4105330a3` |
| `GNSScope-v0.8.5-linux-x86_64.tar.gz` | 26,378,993 | `f93b33fc64575d22f0b95da1ed37e231b777da94598e0c63bb3d22c34f88792f` |

### Downloaded arm64 app · 下载版复验

The [arm64 job](https://github.com/Sereinme/GNSScope/actions/runs/51831535048/job/160241401999) passed 191 receiver tests, 416 desktop tests and three online checks against 0.8.4. The downloaded executable had UUID `D30CFC17-94F6-3156-BE80-0CA45F563F3E` and SHA-256 `b186be127786260d2d3bff3343cf8a6c48e25b3a59cf3afc6765f2983d6a94f4`. The app on the read-only DMG passed 11 smoke checks again with outbound IP connections blocked. A copy of that app passed the following tests on private libraries.

| Check | Result |
| --- | --- |
| Native workbench | Of 698 image pairs, 523 were pixel-identical to the local build. All pixel differences in the other 175 were confined to recorded start times, the export path and associated tooltips. Geometry and focus matched throughout. All 195,103 accessibility nodes were compared. |
| Receiver and replay | All 18 full CSVs matched the local build, including the two quality-limit sweeps and their preset reruns. Five L5 runs reproduced the navigation messages, event and epoch payloads and index fields. Both archive streams passed integrity checks. |
| History and reports | All 13 replay and four workspace cases passed. The five experimental CSVs and ten-figure HTML report matched the local build. Each build reproduced both L5 policy reports from separate copies of the other build's library. |
| Recovery | Both library upgrades, backup restores, preset compatibility checks, 29 write-failure cases and 29 integrity checks passed without skips. |

### Full-length inputs · 全长输入

- **L1 C/A.** The moving `.LS4` simulation produced 251 consecutive fixes from 49 s. The maximum corrected GPS time error was 19.209 ns. The candidate and 0.8.4 had identical raw and selected PVT results.
- **L2C.** All 934 fixes in 1,500 epochs on the [five-minute TEX-CUP recording](../0.8.4/l2c-truth.md) matched the independent antenna reference for position and velocity. The 200 s `.LS4` simulation gave 700 fixes and its CSV matched the paired Int8 file.
- **L5.** All three policies yielded 1,405 fixes from 19.2 s in the five-minute healthy moving simulation. Across 9,000 rows per CSV, only the policy and research warning fields differed. The [200 s static simulation](../0.8.4/l5.md#separate-waveform-generator--另一组静态仿真) gave 790 fixes from both `.LS4` and Int8. The independent reference ends at 199.99 s, so 789 fixes could be scored. The corresponding full-length L2C and L5 CSVs matched 0.8.4 byte for byte.

Python 3.12 and 3.9 differed in the last decimal place of a few derived error statistics. Recomputing both sets under Python 3.9.6 reproduced the previous values exactly. The saved receiver outputs were unchanged.

## Limitations · 验证边界

短实录的六颗卫星均广播 L5 不健康。默认严格模式按健康位拒绝这些测量。研究和 L1 健康参考仅供离线研究，不能据此评估健康 L5 天空实录的定位精度。[健康 L5 长实录及独立真值](https://github.com/Sereinme/GNSScope/issues/33)和 [2023 年 LabSat 录制](https://github.com/Sereinme/GNSScope/issues/11)仍缺失。

Offscreen tests leave [Chinese input methods](https://github.com/Sereinme/GNSScope/issues/85), [native dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [physical display scaling](https://github.com/Sereinme/GNSScope/issues/87) for device checks.
