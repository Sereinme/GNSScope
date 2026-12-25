"""Read-only acceptance of the two local S1 recordings. No receiver imports."""
import csv
import hashlib
import os
import platform
import statistics
import sys
from pathlib import Path

import numpy
import scipy

INPUTS = {
    'data/labsat4/File_L2C.dat': ('bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c', 1121845248),
    'data/labsat4/File_L5.dat': ('e28d5f8138636a2b79f78fb1d2146ac1589901f79bd4426f8d65131a1cc48849', 1840250880),
}
# Byte-exact local replay guard, including columns not used in the summary.
# Baseline replay.NEHdgkmB, independently reviewed in control/cnav-independent.json.
BASELINE = {
    'controls': (8, 'a68260be975f9daf8e903413df67d59072050252e0f6fd151c584c0435da3172'),
    'CM_pcps': (96, '5b8ba4e54b3d14a4a6ac0874e67dcf65369beeb3e04a7f896fd281d5b64ffa86'),
    'Q5_pcps': (96, '618208fe93c4c572720a5965ea209a1e08236c5f133d1d78599a33f2d98c0cb8'),
    'holdout': (42, '7e4ca1898d1ce8dd51f99140c7069d7907b3561bb78ef361b5844202c01bcfdc'),
    'CM_28': (5482, '68088ec6faa6484009ef1620b15820c96b8cb16e9f6d996512e9a9a109a5434e'),
    'Q5_28': (2998, 'd7e64826dc5a53ed47754ec0bcd857472cd2c6d84a48bd23ef576e57f4d4b10f'),
    'CM_cnav': (8, '2bc27858498b1f01af36d06a02514894df0bd64b592ee0760a124468e6a27ef6'),
    'I5_cnav': (9, 'd78c0a6ed9edfd6cd44bf25d58aa464c848af53bfa33a8f8b7afa240ffc10161'),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def manifest(folder):
    path = folder/'inputs.sha256'
    expected = [f'{digest}  {name}' for name, (digest, _) in INPUTS.items()]
    require(path.read_text().splitlines() == expected, f'{path} input SHA-256 mismatch')
    return expected


def preflight(folder):
    manifest(folder)
    for name, (_, samples) in INPUTS.items():
        require((Path(os.environ.get('GNSSCOPE_QA_FIXTURES', '.')) / name).stat().st_size == samples*2,
                f'{name} size mismatch')


def load(folder, name):
    path = folder/f'{name}.csv'
    with path.open(newline='') as f:
        rows = list(csv.DictReader(f, strict=True))
    count, _ = BASELINE[name]
    require(len(rows) == count, f'{path} expected {count} rows, got {len(rows)}')
    return rows


def valid_crc(word):
    # Polynomial long division of the complete codeword, independent of s1_cnav.crc.
    while word.bit_length() > 24:
        word ^= 0x1864CFB << (word.bit_length()-25)
    return word == 0


def frames(rows, label, fs, duration, first_tow, types, report):
    starts = []
    positions = []
    for i, row in enumerate(rows):
        desc = f'{label}_cnav frame {i+1}'
        bits = row['bits']
        require(len(bits) == 300 and set(bits) <= {'0', '1'}, f'{desc} malformed bits')
        word = int(bits, 2)
        require(valid_crc(word) and row['crc_remainder'] == '0', f'{desc} CRC-24Q mismatch')
        require(all(not valid_crc(word ^ (1 << bit)) for bit in range(300)),
                f'{desc} missed single-bit corruption')
        typ, tow = int(bits[14:20], 2), int(bits[20:37], 2)*6
        require(bits[:8] == '10001011' and int(bits[8:14], 2) == int(row['prn']) == 28
                and typ == int(row['type']) == types[i%4] and bits[37] == row['alert']
                and tow == int(row['next_tow_s']) == first_tow+i*duration, f'{desc} header/TOW mismatch')
        if typ == 10:
            require(int(bits[38:51], 2) == 2435, f'{desc} GPS week mismatch')
        positions.append(int(row['block' if label == 'CM' else 'symbol']))
        starts.append(tow-duration-int(row['sample'])/fs)
    require(all(b-a == 600 for a,b in zip(positions, positions[1:])), f'{label} symbol spacing')
    spread = max(starts)-min(starts)
    require(spread < .00005, f'{label} inconsistent TX sample times')
    origin = statistics.median(starts)
    report.append(f'- G28 {label} 独立 CRC-24Q 通过 {len(rows)}/{len(rows)} 帧，拒绝全部 '
                  f'{300*len(rows)} 次单比特翻转。间隔 600 符号 / {duration} s，下一帧 TOW '
                  f'{first_tow}–{first_tow+(len(rows)-1)*duration} s。TX 样本 0 中位数 '
                  f'{origin:.6f} s，极差 {spread*1000:.4f} ms。')
    return origin


def verify(folder):
    hashes = manifest(folder)
    data = {key: load(folder, key) for key in BASELINE}
    report = ['# S1 PASS · 本机双频实录资格验证', '',
              f'Python {platform.python_version()} / NumPy {numpy.__version__} / SciPy {scipy.__version__}。'
              '8 份 CSV 按本机基线逐字节核对，浮点格式或计算环境变化可能导致失败。',
              '', '## 输入 SHA-256', '```', *hashes, '```', '', '## 对照与候选', '']
    for sig, threshold, times in [('CM', 15, [0,25,100]), ('Q5', 4.5, [0,25,55])]:
        controls = [r for r in data['controls'] if r['signal'] == sig]
        require([r['case'] for r in controls] == ['grid','edge','half','noise']
                and all(r['ok'] == '1' and float(r['threshold']) == threshold for r in controls),
                f'{sig} control cases')
        noise = controls[-1]
        require(noise['detections'] == '0' and noise['prns'] == '32' and float(noise['ratio']) < threshold,
                f'{sig} noise detection')
        require(all(r['best_prn'] == '7' and r['detections'] == r['prns'] == '3' for r in controls[:-1]),
                f'{sig} injection mismatch')
        report.append(f'- {sig} 阈值 {threshold}，单窗纯噪声 0/32，最高峰均比 {float(noise["ratio"]):.3f}。'
                      '强注入三例均为 G07 最高，G01 和 G13 也全部越线。')
        for t in times:
            scan = [r for r in data[sig+'_pcps'] if int(r['start_s']) == t]
            require(sorted(int(r['prn']) for r in scan) == list(range(1,33)) and
                    all(int(r['pass']) == (float(r['ratio']) >= threshold) for r in scan),
                    f'{sig} {t}s scan coverage or threshold')
            ids = sorted(f"G{int(r['prn']):02}" for r in scan if r['pass'] == '1')
            hold = [r for r in data['holdout'] if r['signal'] == sig and int(r['scan_s']) == t]
            expected = {3,10,25,26,28,29,31,32} if sig == 'CM' else {3,10,25,26,28,32}
            require(sorted(int(r['prn']) for r in hold) == sorted(expected), f'{sig} {t}s holdout coverage')
            strong = [r for r in hold if sig == 'CM' or r['prn'] != '10']
            minimum = min(float(r['median_coherence']) for r in strong)
            require(minimum > .97, f'{sig} {t}s holdout coherence')
            if sig == 'Q5':
                require(all(r['nh_agree_of_10'] == '10' for r in strong), f'Q5 {t}s NH disagreement')
            report.append(f"- {sig} [{t}, {scan[0]['stop_s']}) s 初筛 {' '.join(ids)}。"
                          f'留出 {len(hold)} 行，常见候选的相干度中位数最低 {minimum:.4f}。')
    report += ['', '单次越线仅列候选，不能确认锁定。纯噪声各一窗，无法估计统计虚警率。'
               '留出窗从初筛起点后 60 ms 加码延迟处开始，长约 200 ms。Q5 除弱 G10 外，'
               '五颗重复候选各窗 NH 均为 10/10。', '', '### Q5 弱 G10（仅 55 s 初筛越线）', '']
    weak = [r for r in data['holdout'] if r['signal'] == 'Q5' and r['prn'] == '10']
    require([(r['scan_pass'],r['nh_agree_of_10']) for r in weak] == [('0','6'),('0','10'),('1','10')],
            'Q5 G10 evidence mismatch')
    for r in weak:
        report.append(f"- {r['scan_s']} s 留出 NH 索引 {r['nh_index']}，{r['nh_agree_of_10']}/10 块一致，"
                      f"相干度中位数 {float(r['median_coherence']):.3f}，{r['hz']} Hz。")
    report += ['', '## G28 同步与发射时间', '']
    for sig, size in [('CM',204600), ('Q5',613800)]:
        rows = data[sig+'_28']
        require(all(int(r['block']) == i and int(r['sample']) == i*size+int(r['lag_samples'])
                    for i,r in enumerate(rows)), f'{sig} block/sample sequence')
        if sig == 'Q5':
            require(all(r['nh_index'] == '3' and float(r['nh_margin']) > 1 for r in rows), 'Q5 NH mismatch')
        report.append(f'- {sig} 连续 {len(rows)} 个 20 ms 块。' + ('NH20 首毫秒索引均为 3。' if sig == 'Q5' else ''))
    cm = frames(data['CM_cnav'], 'CM', 10230000, 12, 116124, [10,11,30,33], report)
    i5 = frames(data['I5_cnav'], 'I5', 30690000, 6, 116388, [11,30,33,10], report)
    gap = i5-cm-INPUTS['data/labsat4/File_L2C.dat'][1]/10230000
    require(gap > 0 and abs(i5-cm-274.346026393) < 1e-6, 'TX timing mismatch or overlap')
    report.append(f'- GPS 周 2435，按每帧下一 TOW 减帧长和样本偏移反推。TX 起点差 {i5-cm:.6f} s，'
                  f'L2C 结束至 L5 开始空档 {gap:.6f} s，两段不重叠。不能据此推断同步接收或载波无周跳。')
    for name, (_, digest) in BASELINE.items():
        path = folder/f'{name}.csv'
        require(hashlib.sha256(path.read_bytes()).hexdigest() == digest, f'{path} local baseline SHA-256 mismatch')
    return '\n'.join(report)


if __name__ == '__main__':
    try:
        if sys.argv[1:2] == ['--preflight'] and len(sys.argv) == 3:
            preflight(Path(sys.argv[2]))
        else:
            require(len(sys.argv) == 2, 'usage: s1_verify.py [--preflight] RUN_DIRECTORY')
            print(verify(Path(sys.argv[1])))
    except (OSError, ValueError, KeyError, TypeError, csv.Error) as exc:
        sys.exit(f'S1 FAIL: {exc}')
