# 0.8.7 · GPS L2C 与 L5 接收机参数复验

L2C 多星定位和 L5 现在都能从工作台设置输入、捕获、跟踪、相关峰、定位与并行执行。默认配置下，LabSat 4 的 L2C 仍得到 334 次定位。L5 的六颗实录卫星均广播 L5 不健康，严格模式仍为零伪距、零定位。两种非严格策略仅供离线研究。

[中文操作与逐项对照](../../../GUIDE.zh-CN.md#设置-l2c-和-l5-接收机参数) · [English parameter table](../../ui-architecture.md#l2c-and-l5-receiver-settings) · [旧记录与归档](../../adr/0003-sqlite-processing-run-library.md) · [验收项 #313](https://github.com/Sereinme/GNSScope/issues/313)

## 复验方法

在仓库根目录使用 Python 3.12、NumPy、SciPy、Pillow 和已缓存的 Cargo 依赖。原始录制、INI、历史库、S1 和 S4 参考文件见 [QA 输入清单](../../qa.md#fixtures)。本次为 macOS 27.3.1 arm64 的本地 release 构建，工作台 SHA-256 为 `97eddc1af49886578a088a89cbfe6354487c9b153ef4639f3168fc8bf6d44233`。各次运行使用独立的临时库和输出目录。

```sh
cargo build --release --offline --locked -p gnsscope -p gnss-core --bins \
  --example l2c_pvt --example l5_navigation --example l5_replay
python3 -B scripts/qa.py --plan source rust-workspace desktop history l2c-full s4 l5 cnav-tuning cnav-quality
python3 -B scripts/qa.py source rust-workspace desktop history
python3 -B scripts/qa.py l2c-full s4 l5 --reference target/rc070/signals
python3 -B scripts/qa.py cnav-tuning cnav-quality
python3 -B scripts/qa.py l5-archive l5-faults long-exports s1
```

为健康仿真选择尚不存在的目录。`dynamic` 含健康位变化和 CRC 故障，适合检查连续段中断和恢复。以下命令会写入约 8 GB 原始 IQ，另需保留复验结果的空间。

```sh
mkdir -p target/qa
target/release/examples/l5_navigation static target/qa/cnav-static
target/release/examples/l5_navigation dynamic target/qa/cnav-dynamic
python3 -B scripts/qa.py l5-healthy --healthy-iq target/qa/cnav-static/File_L5.dat \
  --truth target/qa/cnav-static/validation/truth.csv
python3 -B scripts/qa.py l5-healthy cnav-filters --healthy-iq target/qa/cnav-dynamic/File_L5.dat \
  --truth target/qa/cnav-dynamic/validation/truth.csv
```

| 文件 | 字节数 | SHA-256 |
| --- | ---: | --- |
| LabSat 4 L2C | 2,243,690,496 | `bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c` |
| LabSat 4 L5 | 3,680,501,760 | `e28d5f8138636a2b79f78fb1d2146ac1589901f79bd4426f8d65131a1cc48849` |
| L5 静态仿真 | 2,209,680,000 | `8d1098f2a8fff8ead91aaad155b60cab8f9681b50ad2094a186afdd15159a0a6` |
| L5 动态仿真 | 5,524,200,000 | `ccfa33e02e9fb94559eb45bdc214b6382a476a87c944d45c77bbe0963ec74c16` |

另按[旧库复验步骤](../../qa.md#replay-and-upgrades)准备关库后的 V01、V02 两份副本。`L5_ARCHIVE_V01` 指向 V01 的归档目录，`PREVIOUS` 指向 0.8.6 正式包中的可执行文件，`DB_V01` 和 `DB_V02` 分别指向对应的 SQLite 文件。

```sh
python3 -B scripts/qa.py upgrade --previous "$PREVIOUS" --upgrade-library "$DB_V01"
python3 -B scripts/qa.py upgrade --previous "$PREVIOUS" --upgrade-library "$DB_V02"
env L5_ARCHIVE_V01="$L5_ARCHIVE_V01" cargo test --offline --release --locked -p gnss-core \
  --test cnav_config --test l2c_tracking --test l5_archive --no-fail-fast \
  -- --include-ignored --test-threads=1
```

## 文件时钟、捕获与跟踪

[`cnav_config`](../../../crates/gnss-core/tests/cnav_config.rs) 的 9 项和 [`l2c_tracking`](../../../crates/gnss-core/tests/l2c_tracking.rs) 的 4 项均通过。覆盖四种捕获与跟踪串并行组合、单星、逐轮 PRN 预算、正负中频、实数与复数、截断、取消、噪声、失锁重捕和单采样末历元。L2C 在打开文件前检查取消请求。改变输出频率不改变跟踪周期，也不能提前公布锁定。

[`cnav-tuning`](../../../scripts/check-cnav-tuning.py) 在 627 ms 的 G28 片段上分别改变码环增益、载波环增益、早迟半间距和 C/N₀ 平滑系数，核对跟踪结果和重跑。随后从同一实录生成 Int16 LE 单路实中频，修改确认或失锁周期、载波辅助、C/N₀、相关峰与定位选项。每次输出间隔为 140 ms，第 23 个历元为 3.22 秒，最后再保留一个文件采样点。

| 信号 | 输入采样率 / 中频 | 文件样本数 | 每步样本数 | 相关峰范围及点数 | 历元数 |
| --- | --- | ---: | ---: | --- | ---: |
| L2C | 20.46 Msps / +5.115 MHz | 65,881,201 | 2,864,400 | CM ±1.5 码片，61 点 | 24 |
| L5 | 61.38 Msps / −15.345 MHz | 197,643,601 | 8,593,200 | Q5 ±2 码片，13 点 | 24 |

串行、并行和重启后移走输入再导出的 CSV 逐字节相同。核对版本 13 预设、只读设置、首尾拖动、键盘步进、3 秒分段前后及实验对照末四点。相关峰使用实际相关幅度，最大值归一化到 1。L5 首个 140 ms 历元尚未公布新锁定，峰值和 PRN 均留空。单星运行全程无定位。

## 质量门限与默认结果

`l2c-full` 核对 549 个历元、4,392 行和 48 个精确字段，33 项负例通过。独立 S4 参考匹配 64 帧、2,672 条伪距和 334 个定位历元。L5 天空实录共 300 个历元。研究模式和 L1 参考模式各有 1,002 条合格伪距，其中 835 条实际入解，产生 167 次定位及速度。原始 MT10 健康位、所选策略、合格伪距和实际入解分开记录。

[`cnav-quality`](../../../scripts/check-cnav-quality.py) 每次只改一项。下表每格按合格伪距数、定位历元数、速度历元数排列。L5 显式选择研究模式，以便检验健康检查之后的各个门限。

| 设置 | L2C | L5 研究模式 |
| --- | ---: | ---: |
| 默认质量门限 | 2672 / 334 / 334 | 1002 / 167 / 167 |
| 跟踪功率 100× | 2078 / 334 / 334 | 857 / 167 / 167 |
| 测距 C/N₀ 至少 50 dB-Hz | 334 / 0 / 0 | 193 / 0 / 0 |
| 至少 9 星或 6 星 | 2672 / 0 / 0 | 1002 / 0 / 0 |
| 速度残差上限 0.02 或 0.1 m/s | 2672 / 334 / 277 | 1002 / 167 / 105 |

与 [0.8.6 正式包](../0.8.6/README.md)使用相同输入和选项复验。L2C 与 S4 共 18 份、L5 天空实录及对照 8 份、健康仿真 4 份、质量门限 12 份，共 42 份 CSV，其中 41 份逐字节一致。唯一差异在非默认 L2C 跟踪功率 100× 的导出。第 309、417、441、485 个历元的 G29 尚未完成三个连续 CM 符号确认，旧版提前显示锁定。这四行均无星历、无伪距、未入解。新版在各自下一历元显示确认后的新跟踪段。其余 3,839 行逐字段一致，发布时间和定位均未变。

## 滤波、归档与边界

[`cnav-filters`](../../../scripts/check-cnav-filters.py) 将启用 Hatch 和 Kalman 的运行与未滤波运行逐行对照。原始 WLS、每星伪距、入解集合和健康策略一致。L2C 保留 334 次定位，其中 333 次有通过检查的 Hatch 候选。严格 L5 天空实录始终没有合格伪距。动态仿真保留 115 次定位，112 次有 Hatch 候选，三个连续区间分别从原始解开始。无原始解时不补点。Kalman 选中时，几何与残差取自输入的 WLS 解。

| 严格 L5 仿真 | 定位历元 | 最大三维误差 | 最大速度误差 | 最大时间误差 |
| --- | ---: | ---: | ---: | ---: |
| 静态，默认 | 85 | 0.345 m | 0.096 m/s | 0.486 ns |
| 动态，默认 | 115 | 0.354 m | 0.086 m/s | 0.525 ns |
| 动态，Hatch 和 Kalman | 115 | 0.259 m | 0.082 m/s | 0.350 ns |

上表按所示精度向上取整。核心测试还覆盖两种载波波长、平均多普勒、跨周、中断重启、缺失速度、平滑残差和入解星集合变化。八星异常伪距用例中，两个频段启用 RAIM 时均剔除 G01，关闭剔除后质量检查拒绝异常解。

[`l5_archive`](../../../crates/gnss-core/tests/l5_archive.rs) 的 15 项均通过。默认采样率和 200 ms 间隔沿用 V02。改变任一时钟值时，V03 用 64 字节完成标记保存步长、采样率及校验值。重算校验值后仍检查两条流与 SQLite 快照的时钟、段界和短尾。旧库升级保留数据库记录、六个归档文件、排队任务和游标。V01、V02 分别从第 2 个历元恢复至 300、10 个历元的记录。29 项写入故障及基线检查均通过。

L2C 单星 CM 观察工具仍读取 10.23 Msps 零中频 Int8 I/Q。多星定位与 L5 运行保留各自固有的符号、NH 和跟踪时钟。实中频测试由原始 I/Q 转换，独立采集的 GPS 实中频与[健康 L5 天空实录及真值](https://github.com/Sereinme/GNSScope/issues/33)仍待补充。CNAV 使用本段电文的连续时间，L1 C/A 整毫秒恢复不适用。现有 GPS RINEX 2/3 目录缺少分量偏差、健康和轨道变化率，故没有开放初始位置和外部星历回退。[IQ 导航辅助 #323](https://github.com/Sereinme/GNSScope/issues/323)以及仅用观测量和星历的[解算 #283](https://github.com/Sereinme/GNSScope/issues/283)与[工作台 #284](https://github.com/Sereinme/GNSScope/issues/284)均排在 0.9.x。
