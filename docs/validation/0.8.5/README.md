# GNSScope v0.8.5 validation · 发行验收

[Release notes / 发行说明](../../releases/v0.8.5.md) · [Release workflow](../../../.github/workflows/release.yml) · [Reproduction / 复现](../../qa.md) · [Previous release](../0.8.4/README.md)

## Scope · 验证范围

The [0.8.5 release PR](https://github.com/Sereinme/GNSScope/pull/253) covers in-app updates, independent L2C and L5 quality limits, and the Rune workbench. The [release checklist](../../releases/README.md) separates the manually dispatched build from the tag build. For public downloads, use the [checksum list](https://github.com/Sereinme/GNSScope/releases/download/v0.8.5/SHA256SUMS) from the same release.

### Development checks · 开发阶段

- [Updates](https://github.com/Sereinme/GNSScope/pull/254) exercised both download routes, the checksum fallback, application exchange and legacy libraries on isolated macOS copies.
- [Receiver limits](https://github.com/Sereinme/GNSScope/pull/256) changed one threshold at a time. With the defaults, the L2C epoch CSV and the L5 epoch CSV for each of the three policies matched 0.8.4 byte for byte. Tightening the velocity limit alone left position and time unchanged. Versions 6 and 7 of the preset format require 0.8.5 or later.
- [Workbench](https://github.com/Sereinme/GNSScope/pull/271) compared 256 pairs of native frames across two languages and two themes. In the built-in example G16 reads 36.2 dB-Hz at 4 s. At 6 s the trace breaks and the cursor has no measurement. These are simulated data.

## Limitations · 验证边界

短实录的六颗卫星均广播 L5 不健康。默认严格模式按健康位拒绝这些测量。研究和 L1 健康参考仅供离线研究，不能据此评估健康 L5 天空实录的定位精度。[健康 L5 长实录及独立真值](https://github.com/Sereinme/GNSScope/issues/33)和 [2023 年 LabSat 录制](https://github.com/Sereinme/GNSScope/issues/11)仍缺失。

Offscreen tests leave [Chinese input methods](https://github.com/Sereinme/GNSScope/issues/85), [native dialogs and drag and drop](https://github.com/Sereinme/GNSScope/issues/86) and [physical display scaling](https://github.com/Sereinme/GNSScope/issues/87) for device checks.
