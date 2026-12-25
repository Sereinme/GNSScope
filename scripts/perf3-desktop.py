"""Production macOS binaries. Measure SQLite commit visibility and UI Complete separately."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
from pathlib import Path
import runpy
import shutil
import sqlite3
import statistics
import subprocess
import threading
import time

from qa_common import FIXTURES, L1, LABSAT, QA_ROOT, new_output, replay_metadata

replay = runpy.run_path(str(Path(__file__).with_name('benchmark-replay.py')))
ROOT, save, sha, require = (replay[k] for k in ('ROOT', 'save', 'digest', 'require'))
OUT = ROOT/'target/rc080/r2-perf3'
IQ = LABSAT/'File_L1C(A).dat'
OLD = FIXTURES/'target/rc060/pass6/macos/target/release/gnsscope'
POLL_S = .01


def reader(db):
    return closing(sqlite3.connect(db.as_uri()+'?mode=ro',uri=True,timeout=0,isolation_level=None))


def observe(db, done):
    # Close between probes so the observer cannot pin a WAL snapshot or keep
    # the writer from being the last connection throughout the save.
    last_empty = None
    errors = 0
    count = 0
    while True:
        finished = done.is_set()
        try:
            with reader(db) as conn:
                conn.execute('PRAGMA query_only=ON')
                begin = time.time_ns()
                rows = conn.execute('SELECT started_at FROM analysis_runs WHERE id=1 AND outcome=\'Complete\'').fetchall()
                end = time.time_ns()
            count += 1
            if rows:
                return dict(last_empty_ns=last_empty,first_visible_ns=[begin,end],started_at_ms=rows[0][0],
                            queries=count,errors=errors)
            last_empty = [begin,end]
        except sqlite3.OperationalError as exc:
            # Busy, missing schema, etc. give no evidence of an empty table.
            errors += 1
            reason = str(exc)
        if finished:
            return dict(unavailable=reason if errors else 'No visible Complete row',queries=count,errors=errors)
        done.wait(POLL_S)


def commit_bounds(probe, started):
    if 'unavailable' in probe or not probe['last_empty_ns']:
        probe.setdefault('unavailable','No successful negative read before visibility')
        return None
    require(probe['started_at_ms']==started,'Observed a different record')
    # SQLite chooses the read snapshot somewhere inside each SELECT. Use the
    # outer endpoints, including scheduling delays and any skipped busy polls.
    lo = probe['last_empty_ns'][0]
    hi = probe['first_visible_ns'][1]
    require(hi>=lo,'Clock went backwards during observation')
    return dict(lower_s=max(0,(lo-(started+1)*10**6)/1e9),upper_s=(hi-started*10**6)/1e9,
                poll_uncertainty_ms=(hi-lo)/1e6)


def run(folder, binary, digest, reference):
    folder.mkdir()
    db = folder/'run.sqlite3'
    env = dict(HOME=str(folder), CFFIXED_USER_HOME=str(folder), TMPDIR=str(folder),
               PATH='/usr/bin:/bin', LC_ALL='C', GNSSCOPE_RUNE_LIBRARY=str(db),
               GNSSCOPE_SPLASH='0', GNSSCOPE_DESKTOP_TIMING='1', RAYON_NUM_THREADS='4',
               RUNE_OPEN_INACTIVE='1')
    events = [dict(t=.27, drop_files=dict(paths=[str(IQ)], at=[760,380])),
              dict(t=1.26,type='mark',name='before'),replay['tap'](1.3,'start-analysis'),
              dict(t=1.9,type='move',key='record-1',wait_s=420),
              dict(t=1.9,type='mark',name='complete')]
    save(folder/'input.json',events)
    cmd = ['/usr/bin/time','-l',str(binary),'--size','1568x900','--chrome','--scale','1',
           '--realtime','--script','input.json','--at','2.5','--tree','run.tree']
    require(sha(binary)==digest,'Binary changed')
    save(folder/'command.json',dict(argv=cmd,env=env,sha256=digest,load=os.getloadavg()))
    marks = {}
    print(folder,flush=True)
    done = threading.Event()
    with ThreadPoolExecutor(max_workers=1) as pool, (folder/'run.log').open('xb') as log, subprocess.Popen(
            cmd,cwd=folder,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT) as proc:
        try:
            for line in proc.stdout:
                if line.startswith(b'rune-mark '):
                    key = line.split()[1].decode()
                    marks[key] = [time.time_ns(),time.monotonic_ns()]
                    if key=='before':
                        observer = pool.submit(observe,db,done)
                log.write(line)
        finally:
            done.set()
        require(proc.wait()==0,str(folder))
    save(folder/'marks.json',marks)
    start,stop = marks['before'],marks['complete']
    require(abs((stop[0]-start[0])-(stop[1]-start[1]))<5_000_000,'Wall clock changed')
    probe = observer.result()
    # Apple's SQLite may refuse mode=ro once the last writer removes WAL/SHM.
    # Validate a private post-exit copy, allowing SQLite to recreate sidecars
    # there only. This connection never participates in the timing probe.
    check = folder/'verify.sqlite3'
    shutil.copyfile(db,check)
    if Path(str(db)+'-wal').exists():
        shutil.copyfile(str(db)+'-wal',str(check)+'-wal')
    with closing(sqlite3.connect(check)) as conn:
        conn.execute('PRAGMA query_only=ON')
        require(conn.execute('pragma integrity_check').fetchall()==[('ok',)],'SQLite integrity')
        row, = conn.execute('SELECT id,started_at,source FROM analysis_runs')
        result, = conn.execute('SELECT id,outcome,samples,scans,settings,CAST(snapshot AS BLOB) FROM analysis_runs')
    require(row[0]==1 and json.loads(row[2])=={'File':{'path':str(IQ),'format':'Int8'}},'Unexpected input')
    require(0 <= row[1]-start[0]/1e6 < 1000,'Start did not follow click')
    commit = commit_bounds(probe,row[1])
    require(result==reference,'Settings or snapshot differs from v0.6.0')
    tree = json.loads((folder/'run.tree').read_text())
    elements = {e['key']:e for e in tree['elements'] if e.get('key')}
    require(not tree['warnings'] and 'record-1' in elements and 'Complete' in elements['record-1']['label']
            and elements['cursor-time']['text']=='T + 109.662 s', 'Missing saved endpoint')
    log = (folder/'run.log').read_text()
    values,results = replay['metrics'](log)
    complete = (stop[0]/1e6-row[1])/1000
    if binary!=OLD:
        require(results.get('receiver_to_saved')=='Complete' and results.get('ui_final_callback')=='Complete',
                'Incomplete receiver timing')
        require(complete>=values['receiver_to_saved_ms']/1000-.002,'Marker precedes save')
        if commit:
            # The internal timer starts in the worker and includes connection close.
            commit['visible_minus_receiver_to_saved_ms'] = commit['upper_s']*1000-values['receiver_to_saved_ms']
    summary = dict(started_at_ms=row[1],start_to_complete_s=complete,metrics=values,
                   commit=commit,observer=probe,peak_rss_mib=values['rss_mib'],
                   stages=replay['timings'](log),settings=json.loads(result[4]),sha256=digest,
                   snapshot_sha256=replay['hashlib'].sha256(result[5]).hexdigest())
    save(folder/'summary.json',summary)
    print('commit',commit,'UI Complete',complete,'peak RSS MiB',values['rss_mib'],flush=True)
    return summary


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--candidate',required=True,type=Path)
    p.add_argument('--candidate-sha256',required=True)
    p.add_argument('--probe',action='store_true',help='One diagnostic pair without warmup')
    p.add_argument('--out', default=str(QA_ROOT / ('desktop-' + str(time.time_ns()))),
                   help='fresh path under target/qa or a legacy r2-perf3 run name')
    args = p.parse_args()
    path = Path(args.out)
    replay_metadata(IQ)
    out = new_output(OUT / path if path.name == args.out else path, OUT)
    paths = dict(old=OLD,new=args.candidate.resolve())
    hashes = {n:sha(path) for n,path in paths.items()}
    require(hashes['old']==replay['BASE_SHA'] and hashes['new']==args.candidate_sha256
            and hashes['old']!=hashes['new'] and sha(IQ)==replay['IQ_SHA'],'Hash mismatch')
    ref = replay['snapshot'](L1)
    save(out/'loss.json',replay['reconcile'](ref[5]))
    rows = []
    for i in ([1] if args.probe else range(6)):
        for n in (['old','new'] if not i or i%2 else ['new','old']):
            row = run(out/f'{i}-{n}',paths[n],hashes[n],ref)
            if i:
                rows.append(dict(version=n,pair=i,**row))
    require(all(sha(path)==hashes[n] for n,path in paths.items()) and sha(IQ)==replay['IQ_SHA'],'Input changed')
    medians = {n:statistics.median(r['start_to_complete_s'] for r in rows if r['version']==n) for n in paths}
    rss = {n:statistics.median(r['peak_rss_mib'] for r in rows if r['version']==n) for n in paths}
    commit = None
    if all(r['commit'] for r in rows):
        bounds = {n:{k:statistics.median(r['commit'][k] for r in rows if r['version']==n)
                     for k in ('lower_s','upper_s')} for n in paths}
        old,new = bounds['old'],bounds['new']
        if old['lower_s']>0:
            commit = dict(median_bounds=bounds,
                          reduction_pct_lower=100*(1-new['upper_s']/old['lower_s']),
                          reduction_pct_upper=100*(1-new['lower_s']/old['upper_s']))
    save(out/'report.json',dict(probe=args.probe,runs=rows,median_s=medians,
                                legacy_endpoint='UI Complete',commit=commit,poll_interval_s=POLL_S,
                                bounds_note='Last empty SELECT start to first visible SELECT end, plus 1 ms started_at rounding. Null if unbounded.',
                                median_peak_rss_mib=rss,rss_change_pct=100*(rss['new']/rss['old']-1),
                                reduction_pct=100*(1-medians['new']/medians['old'])))
    print(medians)


if __name__=='__main__':
    main()
