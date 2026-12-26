# 0.8.7 · 北斗 B1I 和 GPS L1C 分量复验

从仓库根目录执行以下命令。需要 NumPy、[固定版本的 PocketSDR](../../qa.md#fixtures) 及缓存的 Cargo 依赖。`l1c-sky` 另需原始 LabSat 4 录制和同名 INI。没有实录时可单独运行前两项。每轮保留输入摘要、CSV 和 `summary.json`。

```sh
cargo build --release --locked --offline -p gnss-core --example component_iq
cargo test --release --locked --offline -p gnss-core --test component
python3 -B scripts/qa.py --plan component-codes component-iq l1c-sky
python3 -B scripts/qa.py component-codes component-iq l1c-sky
```

## 处理边界

`component_iq IQ_PATH B1I|L1CD|L1CP PRN FS_HZ IF_HZ [DURATION_MS [CHUNK_SAMPLES [DOPPLER_MAX_HZ [RETRY_MS]]]]` 每次跟踪一颗卫星的一个分量。输入为有符号 Int8 交错 I/Q，采样率 4,092–40,000 kSps，按整数 kSps 设置。零时长处理完整文件。不同带宽和采样率下的副载波损失须另行评估。

码周期为 N 个复样本。PCPS 在 3N 输入里为每个时延取两次完整的 N 点相干积分，按功率相加。搜索步长为 B1I 500 Hz、L1C 50 Hz。B1I 要求主峰功率至少为同频格一码片以外最大峰的两倍。跟踪确认仅使用搜索窗之后的四个连续周期。半窗没有能量时立即失锁，连续三个质量不足的周期也会失锁。重捕从新段重新确认。两个半窗选择不同相关峰时，当前符号不可用。L1CP 以 128 个连续锁定符号检查 L1CO 相位及极性，D1 用 120 个周期检查 NH20。B1I 将完整但较弱的周期作为擦除，保留时序，失锁时清空同步。见[多星实录与定位](b1i.md)。

`sample` 是文件起点以来估计的主码起点，未命中时为搜索起点。`decision_sample_exclusive` 是判决所用最后一个复样本的下一序号。两者均按复样本计。`doppler_hz` 相对设定中频，`carrier_cycles` 包含中频且仅在连续段内有效。`power` 是 Prompt 功率与输入能量之比，`soft` 是保留符号的归一化幅度。二级码下标从零起算。所有 CSV 均保留信号分量、PRN、连续跟踪段和状态。

## 标准与独立合成 IQ

依据 IS-GPS-800F 和 BDS-SIS-ICD-B1I 3.0，使用 [PocketSDR 696404b](https://github.com/tomojitakasu/PocketSDR/blob/696404b6712cb8e7e9bb85b6b14e089bbc90e88e/python/sdr_code.py) 生成参考。`component-codes` 对照 127 组分量的 783,618 个主码码片、4,711,938 个调制采样和 58,660 个二级码码片，逐点一致。`component-iq` 在发射端独立施加时延、载波与码多普勒、符号及噪声。误差统计仅含连续锁定的完整周期。

| 分量 | 采样率 Msps | 中频 Hz | 时延 复样本 | 多普勒 Hz | 最大时延误差 复样本 | 多普勒绝对误差中位数 Hz |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| C06 B1I D1 | 8.184 | −181375 | 2739 | −1037 | 0.961 | 2.379 |
| C59 B1I D2 | 8.184 | 233215 | 2739 | 874 | 0.133 | 1.576 |
| G28 L1CD | 12.276 | 233215 | 40931 | 412 | 0.820 | 0.058 |
| G28 L1CP | 12.276 | −181375 | 40931 | −427 | 0.873 | 0.175 |

两种块长的所有输出一致。错码与纯 L1 C/A 均无确认锁定。置零六个周期和删除 487 对样本分别验证失锁、重新确认及恢复后的文件时标。无时间戳的 IQ 无法识别任意整周期缺失。L1C 正例叠加同星 L1 C/A，另在码边界分别注入 ±6 采样点的半码片偏移，跟踪各纠正一次。跨半窗突变产生一个弱周期，下一周期恢复。空文件与不完整 IQ 对报错。Rust 测试另检查奇数字节短读、取消、非法配置与短尾段。

## 同频实录 G28

`File_L1C(A).dat` 及 INI 的 SHA-256 见 [输入清单](../../../scripts/qa_common.py)。配套文本记录 2021-11-19 17:22，时区与精确起始秒未标明。OCXO 时钟，中心频率 1575.42 MHz，带宽 10 MHz，10.23 Msps，零中频，8 位 I/Q，共 1,121,845,248 对样本。文件名不能确定其中有哪些信号。

[独立脚本](../../../scripts/check-component-iq.py) 以 40 ms 输入做循环相关。G28 的 L1 C/A 码延迟为 7,794，L1CD、L1CP 均为 89,634，按 10,230 取余吻合。独立开环解扩 18 秒，在 1,800 种 L1CO 相位中找到起始下标 150，1,800 个码片全部匹配。平均多普勒 −519.888 Hz。

接收机分别搜索两个分量后，各连续锁定 10,959 个 10 ms 周期，零失锁。L1CD、L1CP 首个锁定码起点分别为 703434.526、703434.539，末次判决右端点同为 1121809522。两者最大码起点差 0.1121 个复样本，最大多普勒差 1.910 Hz。导频 10,959 个符号与参考一致，其中 10,832 个具有接收机在线确认的覆盖码相位。G27 对照无锁定。

本段 L1CD 符号全程同号，不能证明 CNAV-2、健康星历、伪距或定位。B1I D1/D2 表格为合成数据，独立实录按 [#70](https://github.com/Sereinme/GNSScope/issues/70) 分轨道跟踪。
