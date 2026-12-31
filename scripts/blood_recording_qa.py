#!/usr/bin/env python3
"""Check file/INI selection and enforce physical input layout without full IQ fixtures."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from blood_qa import ROOT, require


def check(binary, root):
    tests = 0

    def call(*args, error=False):
        nonlocal tests
        out = subprocess.run([binary, *map(str, args)], capture_output=True, timeout=30)
        require(out.returncode == (2 if error else 0), (args, out.returncode, out.stderr[:400]))
        if error:
            require(not out.stdout and out.stderr, (args, 'partial response or missing diagnostic'))
        tests += 1
        return out.stdout

    iq = root/'样本 #1.dat'
    iq.write_bytes(bytes(8_000))
    # A prefixed ID carries constellation identity even when the other
    # constellation has a satellite with exactly the same numeric PRN.
    selection = root/'selection.sqlite3'
    for family in ('L1CA', 'L1C', 'L2C', 'L5', 'B1I'):
        bds = family == 'B1I'
        prefix, limit = ('C', 63) if bds else ('G', 32)
        ids = f' {prefix.lower()}01, 4, {prefix}{limit} '
        cfg = json.loads(call('--preset', family, iq, '--prns', ids))
        require(cfg['prns'] == [1, 4, limit], (family, cfg['prns']))
        call('--queue', selection, family, iq, '--prns', 'G01' if bds else 'C01', error=True)
    for bad in ('1,C02', 'g02,2', 'G33', 'G', '3,,5', '1,*', 'G+1', 'G00', '1,', '1,🌍'):
        call('--queue', selection, 'L1CA', iq, '--prns', bad, error=True)
    job = root/'完整配置.json'
    for family in ('L1CA', 'L1C', 'L2C', 'L5', 'B1I'):
        args = ['--policy', 'l1_reference'] if family == 'L5' else []
        template = json.loads(call('--preset', family, iq, *args))
        job.write_text(json.dumps(template, sort_keys=True), encoding='utf-8')
        require(json.loads(call('--preset', '--config', job)) == template, ('job changed', family))
        typo = dict(template)
        typo['prn'] = typo.pop('prns')
        for bad in (dict(template, prns=[64 if family == 'B1I' else 33]), dict(template, prns=[4, 4]),
                    dict(template, interval_ms=0), dict(template, extra=1), typo, {'file': str(iq)}):
            job.write_text(json.dumps(bad), encoding='utf-8')
            call('--preset', '--config', job, error=True)
            call('--queue', selection, '--config', job, error=True)
    for args in (('--if', 'not-a-frequency'), ('--if', 'NaN'), ('--if', 'inf'), ('--rate', '-1'),
                 ('--width', '0'), ('--sync-ms', 'bad'), ('--position', '1,2'), ('--week', '1', '--date', '2025-01-01')):
        call('--preset', 'L1CA', iq, *args, error=True)
        call('--run', selection, 'L1CA', iq, *args, error=True)
    require(not selection.exists(), 'invalid settings created a library')
    first = json.loads(call('--queue', selection, 'B1I', iq, '--prns', 'C63,c05'))
    require(first['id'] == 1 and first['config']['prns'] == [63, 5], 'lost BeiDou identity')
    call('--run', selection, 'L1CA', iq, '--prns', 'c05', error=True)
    require(json.loads(call('--jobs', selection)) == [first], 'invalid selection changed the queue')
    ini = root/'shared.ini'
    legacy = ('\ufeff#LABSAT 3W\nCHN=1\nQUA=3\nSMP=4092000\nCFA=1575420125.5\n[PVT]\n121.5\n31.2\n8.1\n'
              '[notes]\nUTC_LOCK_TIME=2026-09-07 08:12:48\n')
    ini.write_text(legacy)
    cfg = json.loads(call('--preset', 'L1CA', iq))
    require(cfg['rate'] == 4092000 and cfg['intermediate'] == -125.5 and cfg['approximate'] == [31.2, 121.5, 8.1], cfg)
    require(json.loads(call('--queue', root/'sample.db', 'L1CA', iq))['config'] == cfg, 'sibling UTC leaked')
    cfg = json.loads(call('--preset', 'L1CA', iq, '--position', '21,15,3'))
    require(cfg['approximate'] == [21, 15, 3], cfg)
    second = root/'second.ini'
    for text in [legacy, '#LS4 config file\n[config]\nCHN=2']:
        second.write_text(text)
        require(json.loads(call('--preset', 'L1CA', iq))['rate'] == 10230000, 'ambiguous legacy input')
    second.unlink()
    adjacent = iq.with_suffix('.Ini')
    ini.rename(adjacent)
    cfg = json.loads(call('--queue', root/'sample.db', 'L1CA', iq))['config']
    require(cfg['recording_time']['gps']['week'] == 2435 and cfg['approximate'] == [31.2, 121.5, 8.1], cfg)
    job.write_text(json.dumps(cfg), encoding='utf-8')
    require(json.loads(call('--queue', root/'sample.db', '--config', job))['config'] == cfg, 'lost bound UTC')
    call('--jsonl', 'L2C', iq, error=True)
    call('--jsonl', 'L1CA', adjacent, error=True)
    packed = iq.with_suffix('.LS4')
    packed.write_bytes(bytes(8_000))
    body = ('#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\nSFT=16\nSMP_OFFSET=0\n'
            'BW_DIV_A=1\nSMP=4000000\n[channel A]\nCFA=1575420000\nBUF_SIZE_A=1\n[notes]\nDURATION=0.001 s\n')
    adjacent.write_text(body)
    for name, fmt in [(iq, 'IQ8'), (packed, 'LS4')]:
        cfg = json.loads(call('--preset', 'L1CA', name))
        require((cfg['rate'], cfg['intermediate'], cfg['layout']) == (4_000_000, 0, fmt), cfg)
        for k, v in [('--rate', 5_000_000), ('--if', 1), ('--layout', 'iq16'), ('--layout', 'real16')]:
            call('--jsonl', 'L1CA', name, k, v, error=True)
    require(call('--jsonl', 'L1CA', iq) == call('--jsonl', 'L1CA', packed), 'packed vs unpacked')
    adjacent.write_text(body.replace('CHN=1', 'CHN=2'))
    for name in [iq, packed]:
        call('--jsonl', 'L1CA', name, error=True)
    adjacent.write_text(body.replace('0.001 s', '0.002 s'))
    call('--jsonl', 'L1CA', packed, error=True)
    adjacent.unlink()
    call('--jsonl', 'L1CA', packed, error=True)
    link = root/'a link.iq'
    link.symlink_to(iq)
    require(json.loads(call('--jsonl', 'L1CA', link))['total'] == 4000, 'link target size')
    print(json.dumps(dict(checks=tests, metadata=['LS4', '3W'])))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/gnsscope-blood')
    args = parser.parse_args()
    parent = ROOT/'target/qa'
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=parent, prefix='blood-recordings-') as tmp:
        check(args.binary.resolve(), Path(tmp))
