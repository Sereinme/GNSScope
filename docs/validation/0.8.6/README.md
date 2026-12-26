# GNSScope 0.8.6 · Candidate validation / 候选验收

[Bilingual release notes](../../releases/v0.8.6.md) · [Release checklist](../../releases/README.md) · [QA commands](../../qa.md) · [Rollup #289](https://github.com/Sereinme/GNSScope/pull/289)

This page covers the development branch. The download links in the release notes target the eventual stable tag. Manual builds produce Actions artifacts only. [0.8.5](https://github.com/Sereinme/GNSScope/releases/tag/v0.8.5) remains the public release during candidate review.

## Local checks · 本机构建

The [feature merge](https://github.com/Sereinme/GNSScope/commit/e0f96ffb0bc820ea332124361bf7a665404f5b8f) includes [bounded PCPS and snapshot changes](https://github.com/Sereinme/GNSScope/pull/290), [tracking and acquisition](https://github.com/Sereinme/GNSScope/pull/291) and [figure export](https://github.com/Sereinme/GNSScope/pull/292). The macOS arm64 release executable used for the final export checks had SHA-256 `f0d56899b001be33cdaa74018da5fe6803c9bbb126047578fb92cc0fc7cee38d`.

| Check | Result |
| --- | --- |
| Source | Formatting and Clippy passed. The workspace passed 678 tests including 618 library and binary tests. Cargo ignored 54 tests by default. Python passed 100 tests with 0 skipped. Both language editions built and all three site tests passed. |
| Workbench | 11 smoke renders and 698 native renders passed, including recorded loss events. All 13 replay scenarios ran. Signal replay, workspace restoration, profile and export checks passed. The history and export checks used disposable library copies. |
| L1 C/A | [Measured G31 profiles](tracking.md) matched independent direct integration across 732 complex samples. Serial and parallel snapshots matched. Removing new fields reproduced the original output. Dynamic cold start, all three packed input pairs, four CTTC checks and eight stream runs passed. |
| Acquisition | A single 821 × 20,460 grid exceeded the 128 MiB power-cell budget. Peak, circular exclusion, grid coordinates and random row access matched the reference. The isolated process reached 33,292,288 bytes peak RSS. |
| L2C | Desktop and receiver agreed on 549 epochs and 4,392 rows. Checks covered 48 exact fields and 33 negative cases. The separate reference matched 64 frames, 2,672 ranges and 334 fixes. The L2C and L5 quality checks and independent S1 replay passed. |
| L5 | On the short LabSat 4 sky recording, Strict yielded zero fixes. Research and L1 reference each yielded 167. Both are offline research policies. The separate healthy static simulation yielded 85 Strict fixes. Maximum position, velocity and time differences from simulated truth were 0.345 m, 0.096 m/s and 0.486 ns or less. |
| Storage | The 30 minute and 2 hour synthetic archive checks passed. All 29 write, replay and recovery checks passed with fixed copies of the executables. No fault case was skipped. |
| Compatibility | On disposable V01 and V02 copies, 0.8.5 and 0.8.6 reopened the selected run. Each returned to epoch 2 and reached its last epoch, 300 or 10 respectively. Queued jobs, completed rows and both streams were preserved. |

## Research figures · 科研图表

The [native export check](../../../scripts/check-u4-export.py) restored a G28 preset after restart. It used 40–70 s on X, 20–55 dB-Hz on Y, grayscale, bold lines and no grid. The five-format export included 770 CSV rows. A separate batch produced ten SVG files. The C/N₀ SVGs matched byte for byte. The trajectory retained meter axes. A second batch preserved an existing height plot, recorded one conflict and wrote nine files. A pre-existing manifest stopped the batch. Unit tests covered write failures and cancellation. Recomputing the ten-figure HTML report reproduced every byte.

| Saved preset | Exported PNG |
| --- | --- |
| ![Research export controls](figure-preset.png) | ![G28 C/N₀ on separate elapsed recording clocks](g28-cn0.png) |

The 2 hour synthetic comparison produced identical 53,641,147-byte CSVs. Peak process RSS was 11,239,424 bytes for streaming and 55,984,128 bytes for the full document. These figures describe the single-file export benchmark. Batch output writes one file at a time.

重启后恢复 G28 图表预设，核对了 770 行数据、五种单图格式及十张对照图。两次导出的 C/N₀ 矢量图完全一致。两段录制按各自文件起点计时，不能据此推断共钟。既有文件、冲突清单、磁盘写满和中途取消均有单独检查。

## Limits · 验收边界

The [June 2023 recording](https://github.com/Sereinme/GNSScope/issues/11) is missing. Four opt-in tests require this input. The [healthy L5 sky validation](https://github.com/Sereinme/GNSScope/issues/33) still needs an independent reference. [Chinese IME](https://github.com/Sereinme/GNSScope/issues/85), [native dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [physical display scaling](https://github.com/Sereinme/GNSScope/issues/87) require separate device checks.

本轮保留 0.8.5 和历史发行资源。缺少 2023 年 6 月的 LabSat 实录，涉及四项按需测试。健康 L5 静态仿真与短实录研究模式的结果不能代替健康天空长实录的精度验证。中文输入法、系统对话框与拖放、跨屏缩放仍需实机验证。
