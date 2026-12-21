"""Compare two release l5_acquisition drivers built with the same example.

Run from the repo root. Use the receiver source under test in each snapshot,
including the same examples/l5_acquisition.rs, and build both with
`cargo build --locked --offline --release -p gnss-core --example l5_acquisition`.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ('before', 'after', 'iq', 'out'):
        p.add_argument('--'+arg, required=True, type=Path)
    p.add_argument('--threads', type=int, default=4)
    p.add_argument('--repeat', type=int, default=3)
    p.add_argument('--recovery', action='store_true',
                   help='compare matrix, holdout and recording (requires L5_REPLICAS)')
    args = p.parse_args()
    if args.threads < 1 or args.repeat < 1:
        p.error('threads and repeat must be positive')
    env = dict(os.environ, RAYON_NUM_THREADS=str(args.threads))
    binaries = {'before': args.before.resolve(), 'after': args.after.resolve()}
    report = dict(threads=args.threads, iq=str(args.iq), sha256=digest(args.iq),
                  binaries={k: dict(path=str(v), sha256=digest(v)) for k,v in binaries.items()},
                  runs=[], medians={})
    args.out.mkdir(parents=True, exist_ok=False)
    modes = ('matrix', 'holdout', 'bench') if args.recovery else ('scan', 'bench')
    if args.recovery:
        report['replicas_sha256'] = digest(Path(env['L5_REPLICAS']))
    for mode in modes:
        expected = None
        for trial in range(args.repeat):
            order = list(binaries) if trial % 2 == 0 else list(reversed(binaries))
            for name in order:
                synthetic = mode in ('matrix', 'holdout')
                cmd = [binaries[name], mode] if synthetic else [binaries[name], mode, args.iq]
                result = subprocess.check_output(cmd, env=env, text=True).strip()
                (args.out / f'{mode}-{trial}-{name}.log').write_text(result+'\n')
                if synthetic:
                    rows = [line.rsplit(' seconds=', 1) for line in result.splitlines()]
                    fingerprint = '\n'.join(row[0] for row in rows)
                    durations = [(text, float(t)) for text, t in rows[:-1]]
                    fields = dict(seconds=sum(t for _, t in durations),
                                  retry_cases=sum(t for s, t in durations if 'retries=[]' not in s))
                else:
                    fingerprint = result.split('checksum=' if mode == 'scan' else 'counts=')[1]
                    fields = {k: float(v) for k, v in (t.split('=') for t in result.split()[1:]
                              if '=' in t and not t.startswith(('counts=', 'checksum=')))}
                print(trial, name, mode, fields, flush=True)
                if expected is not None and fingerprint != expected:
                    raise ValueError(f'{mode}: workload or output changed')
                expected = fingerprint
                report['runs'].append(dict(trial=trial, name=name, mode=mode, fingerprint=fingerprint, **fields))
        medians = report['medians'][mode] = {}
        for key in fields:
            pair = [statistics.median(r[key] for r in report['runs'] if r['mode']==mode and r['name']==n)
                    for n in binaries]
            medians[key] = dict(before=pair[0], after=pair[1])
        print(mode, medians, flush=True)
    with (args.out/'results.json').open('x') as f:
        json.dump(report, f, indent=2, allow_nan=False)


if __name__ == '__main__':
    main()
