"""Archive-only benchmark. The oracle reads records sequentially, never the index."""
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import struct
import subprocess
import sys
import time

FS = 30_690_000
STEP = FS // 5
SPAN = 3 * FS
PRNS = (3, 10, 25, 26, 28, 32)
OUT = Path(sys.argv[1]).resolve()
EXE = OUT / 'build/release/examples/l5_replay'
EXPECTED = (OUT / 'binary.sha256').read_text().strip()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check(condition, detail):
    if not condition:
        raise RuntimeError(str(detail))


def invoke(directory, *args, fail=False):
    command = [str(EXE), str(directory), *map(str, args)]
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    check(result.returncode == (1 if fail else 0), (command, result.stderr))
    if fail:
        check(not result.stdout, command)
    return result.stdout


def timed(label, directory, *args):
    # macOS time -l reports bytes. Measure one new replay process per viewport.
    cmd = ['/usr/bin/time', '-l', str(EXE), str(directory), *map(str, args)]
    t = time.monotonic_ns()
    result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=240, check=True)
    elapsed = time.monotonic_ns() - t
    log = result.stderr.decode()
    with (OUT / (label + '.log')).open('x') as f:
        print(json.dumps(cmd), log, sep='\n', file=f)
    rss = int(re.search(r'(\d+)\s+maximum resident set size', log)[1])
    return result.stdout, dict(peak_rss_bytes=rss, wall_ms=elapsed / 1e6)


def windows(end):
    mid = end // (2 * SPAN) * SPAN
    return dict(head=(0, 2 * FS), middle=(mid, mid + 2 * FS),
                crossing=(mid - FS, mid + FS), tail=(end - 2 * FS, end),
                common=(5 * FS, 7 * FS),
                before=(mid - 1, mid), after=(mid, mid + 1),
                straddle=(mid - 1, mid + 1), last=(end - 1, end),
                nonaligned=(mid - STEP - 1, mid + STEP + 1))


def raw(directory, end, synthetic):
    # Only retain the requested windows. The expected stream has its own
    # framing, time grid and channel/field checks, independent of Rust Reader.
    wanted = windows(end)
    views = {k: bytearray() for k in wanted}
    raw_hash = hashlib.sha256()
    count = 0
    with (directory / 'records').open('rb') as f:
        while header := f.read(16):
            t, n = struct.unpack('<QQ', header)
            count += 1
            check(t == min(count * STEP, end) and 0 < n <= 4 * 1024**2, (count, t, n))
            data = f.read(n)
            check(len(data) == n, t)
            raw_hash.update(data)
            if synthetic:
                check(data.startswith(f'{t},epoch,6,false\n'.encode()), t)
                check(data.count(b'\n') == 187 + 6 * (count % 30 == 0), t)
            for name, (a, b) in wanted.items():
                if a < t <= b:
                    views[name].extend(data)
    check(count == (end + STEP - 1) // STEP, count)
    # Full scan parity with no materialization of the full replay in Python.
    stream_hash = hashlib.sha256()
    with subprocess.Popen([str(EXE), str(directory)], stdout=subprocess.PIPE) as child:
        while chunk := child.stdout.read(131072):
            stream_hash.update(chunk)
        check(child.wait() == 0, directory)
    check(raw_hash.digest() == stream_hash.digest(), directory)
    return views, raw_hash.hexdigest()


def validate_synthetic(data, a, b):
    # Derive timestamps, soft symbols, prompt order, frame fields and CRC from
    # the workload definition, without consulting any serialized metadata.
    rows = iter(data.decode().splitlines())
    for i in range(a // STEP + 1, b // STEP + 1):
        t = i * STEP
        check(next(rows) == f'{t},epoch,6,false', t)
        for prn in PRNS:
            ch = next(rows).split(',')
            check(ch[:6] == [str(t), 'channel', str(prn), '0', str(t-FS//50), str(prn%20)], ch)
            check(ch[8:10] == [str(i*20), str(i//30)], ch)
        for prn in PRNS:
            for j in range(10):
                start = t - STEP + j * (FS // 50)
                for k in range(2):
                    index = start // (FS // 100) + k
                    soft = '0.5' if (index + prn) % 3 else '-0.75'
                    check(next(rows) == f'{t},symbol,{prn},0,{index*(FS//100)},{soft}', (t, prn, index))
                if i % 30 == 0 and j == 9:
                    frame = next(rows).split(',')
                    mt = [10, 11, 30, 33][(i//30 - 1) % 4]
                    check(frame[:6] == [str(t), 'frame', str(prn), str(t-6*FS), str(mt), str(t//FS)], frame)
                    value = int(frame[6], 2)
                    check(len(frame[6]) == 300 and value >> 292 == 139, frame)
                    while value.bit_length() > 24:
                        value ^= 0x1864CFB << (value.bit_length() - 25)
                    check(value == 0, frame)
                check(next(rows) == f'{t},prompt,{prn},0,{start},{prn%20},{prn-1100.25},39.5,0.99,{soft}', (t, prn, j))
    check(next(rows, None) is None, (a, b))


def bench(seconds):
    directory = OUT / f'synthetic-{seconds}'
    end = seconds * FS
    _, write = timed(f'write-{seconds}', directory, '--synthetic', seconds)
    invoke(directory, '--verify')
    views, sha = raw(directory, end, True)
    result = dict(seconds=seconds, source='synthetic epoch events, no IQ', write=write,
                  payload_sha256=sha, bytes=(directory / 'records').stat().st_size, views={})
    for name, (a, b) in windows(end).items():
        data = views[name]
        validate_synthetic(data, a, b)
        got, stats = timed(f'{name}-{seconds}', directory, '--samples', a, b)
        check(got == data, name)
        split = (a+b)//2
        if a < split < b:
            check(invoke(directory, '--samples', a, split) + invoke(directory, '--samples', split, b) == got, name)
        stats.update(start=a, end=b, sha256=digest(data), bytes=len(data))
        if b - a == 2 * FS:
            rss = [stats['peak_rss_bytes']]
            for j in range(1, 5):
                repeat, trial = timed(f'{name}-{seconds}-{j}', directory, '--samples', a, b)
                check(repeat == data, name)
                rss.append(trial['peak_rss_bytes'])
            stats.update(rss_trials=rss, max_rss_bytes=max(rss))
        times = []
        for line in invoke(directory, '--bench', a, b, 101).splitlines():
            ns, n, size = map(int, line.split(b','))
            check(n == b//STEP - a//STEP and size == len(data), name)
            times.append(ns)
        check(len(times) == 101, name)
        stats.update(first_us=times[0]/1000, median_us=statistics.median(times[1:])/1000,
                     p95_us=sorted(times[1:])[94]/1000, timings_ns=times)
        result['views'][name] = stats
    for args in [('0', 2**64-1), ('--samples', 0, end+1), ('--samples', end, end), ('--bench', 0, 1, 0)]:
        invoke(directory, *args, fail=True)
    return result


def main():
    check(digest(EXE.read_bytes()) == EXPECTED, 'executable changed')
    desktop = Path(os.environ['L5_ARCHIVE_V01'])
    result = dict(binary=EXPECTED, legacy={}, synthetic=[])
    for label, path in [('events', desktop), ('epochs', desktop/'epochs')]:
        end = 1840250880
        check((path/'complete').read_bytes()[:8] == b'GNSL5V01', label)
        views, sha = raw(path, end, False)
        for name, (a, b) in windows(end).items():
            check(invoke(path, '--samples', a, b) == views[name], (label, name))
        result['legacy'][label] = sha
    for seconds in (1800, 7200):
        item = bench(seconds)
        result['synthetic'].append(item)
        print(seconds, item['bytes'], item['payload_sha256'], flush=True)
    short, long = result['synthetic']
    for name in ('common', 'head'):
        check(short['views'][name]['sha256'] == long['views'][name]['sha256'], name)
    with (OUT / 'synthetic-1800/records').open('rb') as a, (OUT / 'synthetic-7200/records').open('rb') as b:
        while chunk := a.read(131072):
            check(chunk == b.read(len(chunk)), 'different 30-minute prefix')
    check(digest(EXE.read_bytes()) == EXPECTED, 'executable changed')
    with (OUT / 'results.json').open('x') as f:
        json.dump(result, f, indent=2)
    print('Full payload digests, exact windows, split windows and independent checks passed.')


if __name__ == '__main__':
    main()
