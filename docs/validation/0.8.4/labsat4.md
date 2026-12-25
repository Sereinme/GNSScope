# LabSat 4 native input · 原生录制导入

The `.LS4` reader requires one adjacent INI with the same stem, matched without ASCII case sensitivity. It checks the `#LS4 config file` header, `OP_MODE=LS4`, `CHN=1`, `QUA=8`, `QUAN_A=8`, `SFT=16`, `SMP_OFFSET=0` and `BW_DIV_A=1`. Channel A needs a positive `BUF_SIZE_A` and `CFA`. Other declared channel buffers must be zero. `SMP` is in Hz. `Duration` in `[notes]`, when present, must agree with the file length to the nearest complex sample. A missing duration leaves only the nonempty 8-byte alignment check for length. Opening a recording does not scan it for a checksum.

The [reader](../../../crates/gnss-core/src/io/labsat.rs) reverses the eight bytes in each word, preserving signed I then Q. Logical reads and seeks use chronological offsets. A partial word needs eight bytes of scratch. Standard `.dat` inputs stay in their original order, including exports beside the same INI.

The queue, saved run and [receiver preset](../../../crates/gnsscope/src/workbench/draft.rs) distinguish `.LS4` from ordinary Int8. Packed presets use version 4 by default. Either [opt-in L5 health policy](l5.md#health-policies--健康检查策略) requires version 5 for both input formats. Opening a saved run reads its snapshot. Processing it again validates the current INI and creates a separate run.

## Full recordings · 全长对照

| Signal | Complex samples | Comparison with standard Int8 IQ |
| --- | ---: | --- |
| GPS L1 C/A, 5 Msps | 1,499,500,000 | 299.9 s, 1,393 raw observations and 251 fixes with coarse position assistance |
| GPS L2C, 10.23 Msps | 2,046,000,000 | 200 s, first fix at 48.2 s, 700 of 1,000 epochs with fixes, matching G28 CM diagnostics |
| GPS L5, 30.69 Msps | 6,138,000,000 | 200 s, first fix at 24.2 s, 790 of 1,000 epochs with fixes |

The [opt-in regression](../../../crates/gnss-core/tests/labsat4_packed.rs) compares every signed I/Q pair using 131,071-sample reads, then compares ordered event or epoch digests within the same build. The comparison includes acquisition, signed Doppler, navigation, observables and solution gaps. Two L5 replay archives passed `l5_replay --verify` independently. Their records matched byte for byte. Archive seals and index checksums incorporate a per-archive nonce.

L2C 与 L5 使用 GPSWaveformGenerator 输出的成对文件。L1 使用独立 GPS-SDR-SIM 生成的干净动态五星 IQ，另按每 8 字节反序制作测试副本。L1 导入对照给两种输入提供相同的粗略位置，保证同时覆盖有解和无解时段。这里的结果只说明输入与接收机输出一致。动态无先验冷启动和天空实录精度分别验收。

The [downloaded arm64 candidate](README.md#downloaded-arm64-app--下载版复验) and [stable build](README.md#stable-app-and-recovery--正式版复验与回退) also processed a packed copy of the 59.962557 s L5 sky recording. We reversed each eight-byte word of `File_L5.dat` and copied its INI. The resulting `.LS4` file had SHA-256 `8404f45eed17f1b41ea1f2246b595041b3ffc3461326b876edb27fb1f05a69a2`. This check reused the same samples and adds no independent sky data.

三种策略分别保存并重新载入预设后处理这份副本。严格模式无解，研究和 L1 参考模式各获得 167 个解。每种策略的事件流、历元数据、54 帧电文和 1,800 行 CSV 均与对应的 `.dat` 结果逐字节一致。移开 `.LS4` 后重启，三次回放均能恢复到末历元，中英文显示正确，重新导出的 CSV 与移开文件前一致。

```sh
export GNSSCOPE_LS4_DIR="$PWD/data/gps_sim"
export GNSSCOPE_LS4_L1=/path/to/five.LS4
cargo test --locked --release -p gnss-core --test labsat4_packed -- --ignored --nocapture --test-threads=1
```

L2C and L5 expect `GPS_L2C_STATIC_200S_10P23MSPS_IQ8` and `GPS_L5_STATIC_200S_30P69MSPS_IQ8`, each with `.LS4`, `.ini` and `.dat` extensions. L1 expects the same three extensions beside the specified file. An unset variable prints `SKIP` in the direct Cargo run. A requested pair with missing files fails. The [QA launcher](../../qa.md#fixtures) checks the complete set with `python3 -B scripts/qa.py ls4` and rejects skipped cases. IQ is local and excluded from the repository.
