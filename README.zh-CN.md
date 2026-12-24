<p align="center">
  <img src="docs/screenshots/home/gnsscope.png" width="100%" alt="GNSScope">
</p>

<p align="center">
  <strong>适用于 macOS、Windows 和 Linux 的离线 GPS 软件接收机</strong><br>
  从 IQ 录制文件解算位置、速度和时间。回放任一历元，查看哪些卫星参与了定位。
</p>

<p align="center">
  <a href="https://github.com/Sereinme/GNSScope/releases/latest"><strong>下载正式版</strong></a> ·
  <a href="docs/screenshots/v080/review-zh.gif">18 秒演示</a> ·
  <a href="GUIDE.zh-CN.md">使用指南</a> ·
  <a href="README.md">English</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home/overview-zh-light.png">
  <img src="docs/screenshots/home/overview-zh-dark.png" width="100%" alt="内置模拟示例的第 4 秒。天空图、载噪比历史和检查器联动选中 G16，8 颗跟踪卫星中有 7 颗参与定位。">
</picture>

## 一次定位结果是怎么来的？

- **逐星复盘失锁。** 选中一颗卫星，拖动时间轴游标，对照[捕获峰](GUIDE.zh-CN.md#检查捕获峰)、跟踪环路、导航电文和伪距，查看失锁前后的变化。
- **用同一段录制对照不同参数。** 修改参数重跑，原有结果完整保留。一次可[对照 2–8 条记录](crates/gnsscope/README.md#项目与实验对照)，也能用独立真值计算定位误差。
- **从图表复查原始测量值。** 导出 SVG、PDF 或 PNG，同时保留区间 CSV 和 JSON 参数。把实验保存为离线 HTML 报告，之后可从任务库[复算核对](GUIDE.zh-CN.md#复算离线实验报告)。

## 没有录制文件也能试

[下载 GNSScope](https://github.com/Sereinme/GNSScope/releases/latest)，打开内置模拟示例。选中 **G16**，点击 **5.2 秒的「确认失锁」**，跟踪卫星数会从 8 颗降至 7 颗。再跳到 **6.4 秒的「恢复锁定」**，在[跟踪页查看这段缺口](GUIDE.zh-CN.md#没有-iq-文件也能体验回放)。

有自己的录制文件时，点击**新建分析**，将文件拖入窗口。GNSScope 使用 Rust 编写，信号处理和结果存储均在本机完成。

| 信号 | 输入规格 | 分析内容 |
| --- | --- | --- |
| [GPS L1 C/A](GUIDE.zh-CN.md#分析自己的-l1-ca-录制文件) | Int8 或 Int16 LE，交错 I/Q 或单路实中频 | 从捕获到定位，逐星复盘失锁与恢复 |
| [GPS L2C](GUIDE.zh-CN.md#对照-gps-l2c-定位真值) | Int8 交错 I/Q，10.23 Msps，零中频 | 单频自主定位或 CM 单星诊断 |
| [GPS L5](GUIDE.zh-CN.md#检查-gps-l5-并对照三个频段) | Int8 交错 I/Q，30.69 Msps，零中频 | 跟踪 Q5、解码 I5，测距前检查信号健康状态 |

当前支持离线文件输入，每次独立处理一个频段。[L5 已用健康合成 IQ 验证定位](docs/roadmap.zh-CN.md#gps-l5-验证)，健康天空实录上的持续定位仍待验证。

## 从源码运行

安装稳定版 Rust 和 Git 后，在仓库根目录运行以下命令。

```sh
cargo run --release --locked
```

[安装说明](GUIDE.zh-CN.md#启动工作台) · [备份与回退](GUIDE.zh-CN.md#备份与回退) · [验证方法](GUIDE.zh-CN.md#验证) · [接收机源码](crates/gnss-core/) · [路线图](docs/roadmap.zh-CN.md)
