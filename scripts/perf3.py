"""Offline macOS L1 full-file comparison with a common v0.6 receiver and archive driver."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import statistics
import subprocess
import sys
import time

from qa_common import L1, LABSAT, LEGACY as B1, QA_ROOT, ROOT, cttc_iq, qa_path

BASE = ROOT / 'target/rc080/r2-perf3'
FILES = {'lab': LABSAT/'File_L1C(A).dat', 'cttc': cttc_iq()}
DRIVER = '''#![allow(dead_code, unused_imports)]
mod archive; mod config; mod demo; mod telemetry; mod receiver;
use std::{env, time::Instant, sync::atomic::AtomicBool};
use gnss_core::io::IqFormat;
fn main() {
    let a:Vec<_> = env::args().collect();
    let settings:config::Settings=serde_json::from_str(&a[2]).unwrap();
    let source=receiver::Source::File{path:a[1].clone().into(),format:if settings.sample_rate_hz==4000000 {IqFormat::Int16} else {IqFormat::Int8}};
    let db=archive::Archive::at(a[3].clone().into()).unwrap();
    let start=Instant::now();
    let run=receiver::process_live(source.clone(),settings,&AtomicBool::new(false),|_,_|{}).unwrap().unwrap();
    let process=start.elapsed().as_secs_f64();
    let mut record=archive::Record{id:0,source,settings,outcome:archive::Outcome::Complete,started_at:0,
        samples:run.samples,scans:run.scans,detected:run.detection.is_some(),message:None};
    db.save(&mut record,Some(&run)).unwrap();
    println!("{} {}",process,start.elapsed().as_secs_f64());
}
'''


def sha(p):
    h = hashlib.sha256()
    with p.open('rb') as f:
        for b in iter(lambda: f.read(4194304), b''):
            h.update(b)
    return h.hexdigest()


def save(p, v):
    with p.open('x') as f:
        json.dump(v, f, indent=2)


def build(name):
    d = BASE/name
    h = d/'driver'
    src = h/'src'
    if not h.exists():
        src.mkdir(parents=True)
        frozen = BASE/'v06/crates/gnsscope/src'
        for m in ('receiver', 'telemetry', 'demo'):
            shutil.copyfile(frozen/(m+'.rs'), src/(m+'.rs'))
            if (frozen/m).is_dir():
                shutil.copytree(frozen/m, src/m)
        config = (frozen/'config.rs').read_text().split('    pub fn value(')[0].replace('use rune::TextEdit;', '')
        config = config.replace('        config\n    }', '''        if self.sample_rate_hz == 4000000 {
            let path = std::env::args().nth(1).unwrap();
            config = StreamingPvtConfig::cttc_spain_real_data(&path);
            config.rinex_nav.explicit_path = Some(std::path::Path::new(&path).with_file_name("brdc0940.13n"));
            config.channel_admission.probation_good_epochs = 1;
            config.channel_admission.min_cn0_db_hz = 0.;
            config.channel_admission.min_pll_lock_metric = 0.;
            config.parallel_acquisition = self.parallel_acquisition;
            config.parallel_tracking = self.parallel_tracking;
        }
        config.with_parallel_worker_threads(4)
    }''')
        (src/'config.rs').write_text(config+'}\n')
        (src/'archive.rs').write_text((frozen/'archive.rs').read_text().replace('mod research;', ''))
        (src/'main.rs').write_text(DRIVER)
        shutil.copyfile(BASE/'dev/Cargo.lock', h/'Cargo.lock')
        (h/'Cargo.toml').write_text('''[workspace]
[package]
name="perf3"
version="0.1.0"
edition="2024"
[dependencies]
gnss-core={path="../crates/gnss-core"}
gnss-data={path="../crates/gnss-data"}
chrono="0.4"
directories="6"
rusqlite={version="0.40.1", features=["bundled"]}
serde={version="1", features=["derive","rc"]}
serde_json="1"
rustfft="6"
''')
    with (h/f'build-{time.time_ns()}.log').open('x') as f:
        subprocess.run(['cargo','build','--offline','--release','-j','5'],cwd=h,
                       env=dict(os.environ,CARGO_TARGET_DIR=str(h/'target')),stdout=f,stderr=f,check=True)
    return h/'target/release/perf3'


def snapshot(path):
    db = sqlite3.connect(path.as_uri()+'?immutable=1&mode=ro', uri=True)
    try:
        assert db.execute('pragma integrity_check').fetchall() == [('ok',)]
        row, = db.execute('SELECT outcome,samples,scans,detected,CAST(snapshot AS BLOB) FROM analysis_runs')
        assert row[0] == 'Complete'
        return [*row[:4],len(row[4]),hashlib.sha256(row[4]).hexdigest()]
    finally:
        db.close()


def measure(folder, name, data, profile=False, parallel=True):
    folder.mkdir()
    binary = BASE/name/'driver/target/release/perf3'
    settings = json.loads((B1/'bench/reference-060.json').read_text())['settings']
    if data == 'cttc':
        settings.update(sample_rate_hz=4000000,duration_ms=100000,auto_discover_colocated_nav=True,
                        initial_position_lla_deg_m=[41.2747,1.9875,60],cold_interval_ms=1,prns_per_scan=5,
                        pvt_output_rate_ms=100,probation_epochs=1,min_cn0=0,min_pll_lock=0,
                        enable_carrier_smoothing=False,enable_kalman=False)
    settings.update(parallel_tracking=parallel,parallel_acquisition=parallel)
    path = folder/'run.sqlite3'
    args = [str(binary),str(FILES[data]),json.dumps(settings),str(path)]
    save(folder/'command.json',dict(argv=args,sha=sha(binary),load=os.getloadavg(),time=time.time()))
    with (folder/'raw.log').open('x') as log:
        start = time.monotonic()
        with subprocess.Popen(args,cwd=folder,env=dict(os.environ,RAYON_NUM_THREADS='4',GNSSCOPE_RUNE_LIBRARY=str(path)),
                              stdout=log,stderr=subprocess.STDOUT) as p:
            if profile:
                subprocess.run(['sample',str(p.pid),'18','2','-file',str(folder/'sample.txt')],check=True)
            _,status,u = os.wait4(p.pid,0)
            p.returncode = os.waitstatus_to_exitcode(status)
            if status:
                raise RuntimeError(folder)
        elapsed = time.monotonic()-start
    process,wall = map(float,(folder/'raw.log').read_text().splitlines()[-1].split())
    result = dict(name=name,data=data,wall=wall,process=process,save=wall-process,elapsed=elapsed,
                  user=u.ru_utime,system=u.ru_stime,rss=u.ru_maxrss/2**20,record=snapshot(path))
    save(folder/'result.json',result)
    print(folder.name,result,flush=True)
    assert result['record'][1] == (1121845248 if data=='lab' else 400000000)
    return result


def verdict(report, candidate):
    """Report all denominators even when an isolated optimization is rejected."""
    changes = {}
    for data in ('lab','cttc'):
        stats = report[data]['stats']
        changes[data] = {}
        for name, metrics in stats.items():
            if name == candidate:
                continue
            changes[data][name] = {k:100*(stats[candidate][k]['median']/metrics[k]['median']-1)
                                   for k in ('wall','rss')}
            changes[data][name]['paired_wall_pct'] = [100*(b/a-1) for a,b in zip(
                metrics['wall']['samples'],stats[candidate]['wall']['samples'])]
    lab,cttc = changes['lab']['v06'], changes['cttc']['v06']
    return dict(candidate=candidate,delta_pct=changes,lab_20=lab['wall']<=-20,
                cttc_5=cttc['wall']<=5,rss_10=max(lab['rss'],cttc['rss'])<=10)


def campaign(out, versions, pairs, datasets):
    out.mkdir()
    hashes = {k: sha(v) for k,v in FILES.items()}
    hashes['nav'] = sha(FILES['cttc'].with_name('brdc0940.13n'))
    assert hashes == dict(lab='62abc88b72299d633a75377330a7a3658fa84f327dd629220f49edabf27fe65b',
                          cttc='6489a6630784478f144f20bf872848410dee3b54a20fd8d1bdd9258afccf2976',
                          nav='60ca01fd56d7fe0a1d0bdeb83c6b6f0a93067cb151dfcfffc4bb7bfe3e2e9077')
    binaries = {n:BASE/n/'driver/target/release/perf3' for n in versions}
    fingerprint = {n:sha(p) for n,p in binaries.items()}
    save(out/'manifest.json',dict(iq=hashes,versions=versions,pairs=pairs,binaries=fingerprint,
                                  threads=4,host=os.uname(),rust=subprocess.check_output(['rustc','-Vv'],text=True),
                                  cpu=subprocess.check_output(['sysctl','-n','machdep.cpu.brand_string'],text=True)))
    reference = {'lab':snapshot(L1)}
    report = {}
    for data in datasets:
        runs = []
        for i in range(pairs+1):
            # Alternate direction and rotate starting slots to distribute load drift.
            offset = max(i-1,0)//2 % len(versions)
            order = versions[offset:]+versions[:offset]
            for n in (order if i==0 or i%2 else order[::-1]):
                assert sha(binaries[n]) == fingerprint[n]
                r = measure(out/f'{data}-{i}-{n}',n,data)
                if r['record'] != reference.setdefault(data,r['record']):
                    raise ValueError(f'{data} {n}: record mismatch')
                if i:
                    runs.append(dict(pair=i,**r))
        stats = {}
        for n in versions:
            stats[n] = {}
            for k in ('wall','process','save','elapsed','user','system','rss'):
                values = [r[k] for r in runs if r['name']==n]
                stats[n][k] = dict(median=statistics.median(values),low=min(values),high=max(values),samples=values)
        delta = {n:{k:100*(stats[versions[-1]][k]['median']/stats[n][k]['median']-1)
                    for k in ('wall','rss')} for n in versions[:-1]}
        report[data] = dict(stats=stats,delta_pct=delta,runs=runs,reference=reference[data])
        save(out/(data+'.json'),report[data])
        print(data,delta,flush=True)
    save(out/'report.json',report)
    if 'v06' in versions and len(versions)>1 and versions[-1]!='v06' and pairs>=5 and len(datasets)==2:
        print(verdict(report,versions[-1]))


def prepare():
    """Freeze the worktree, including untracked sources, without using a git worktree."""
    BASE.mkdir(parents=True)
    for name, tag in [('v06','v0.6.0'),('v07','v0.7.0')]:
        d = BASE/name
        d.mkdir()
        archive = subprocess.check_output(['git','archive',tag,'Cargo.toml','Cargo.lock','crates'],cwd=ROOT)
        subprocess.run(['tar','-x','-C',str(d)],input=archive,check=True)
    shutil.copytree(B1/'final/frozen',BASE/'first',ignore=shutil.ignore_patterns('data','target'))
    for line in (B1/'final/frozen.sha256').read_text().splitlines():
        expected, path = line.split('  ',1)
        if path.startswith(('crates/gnss-core/', 'crates/gnss-data/')):
            assert sha(BASE/'first'/path) == expected, path
    files = subprocess.check_output(['git','ls-files','-co','--exclude-standard','-z'],cwd=ROOT)
    for filename in files.decode().strip('\0').split('\0'):
        if (ROOT/filename).is_file():
            dst = BASE/'dev'/filename
            dst.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(ROOT/filename,dst)
    for name in ('v06','first','v07','dev'):
        build(name)


def audit(name, folder, modes):
    """Separate B1 event fingerprints and real-data regressions, outside timed runs."""
    folder.mkdir()
    env = dict(os.environ, CARGO_TARGET_DIR=str(folder/'build'), GNSSCOPE_CTTC_IQ=str(FILES['cttc']),
               GNSSCOPE_LABSAT4_IQ=str(FILES['lab']), B1_THREADS='4', RAYON_NUM_THREADS='4')
    env.pop('B1_MS',None)
    def test(label, args):
        print(label,flush=True)
        with (folder/(label+'.log')).open('x') as log:
            subprocess.run(['cargo','test','--release','--locked','--offline','-p','gnss-core',*args],
                           cwd=BASE/name,env=env,stdout=log,stderr=log,check=True)
    test('pair',['--lib','paired_correlations_match_scalar_at_wrap_and_renormalization'])
    test('cttc-real',['--test','streaming_runner_real','--','--ignored','--test-threads=1','--nocapture'])
    def fingerprints(path):
        values = dict(kv.split('=') for line in path.read_text().splitlines() if line.startswith('B1 ')
                      for kv in line.split()[1:])
        return {k:v for k,v in values.items() if k.endswith('_hash') or k in (
            'samples','scans','raw_observations','updates','detections','bit_sync','symbols','subframes',
            'events','epochs','first_fix_ms','converged','trial_stops','lock_losses','tail_samples')}
    checks = {}
    for data in ('cttc','labsat4'):
        key = data+'_stream'
        ref = fingerprints(B1/'bench/20261217-165005-826185'/(key+'-both.log'))
        for mode in modes:
            env['B1_MODE'] = mode
            label = key+'-'+mode
            test(label,['--test','receiver_benchmark',key,'--','--ignored','--exact','--nocapture'])
            result = fingerprints(folder/(label+'.log'))
            checks[label] = {k:[v,result.get(k)] for k,v in ref.items() if result.get(k)!=v}
    save(folder/'diff.json',checks)
    if any(checks.values()):
        raise ValueError(checks)


def main():
    global BASE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--snapshot', help='snapshot group name, new groups go under target/qa/perf3')
    parser.add_argument('--prepare',action='store_true',help='freeze and build a new snapshot group')
    parser.add_argument('--versions',nargs='+',default=['v06','v07','dev'],choices=['v06','first','v07','dev','opt'])
    parser.add_argument('--audit',choices=['dev','opt','v07'])
    parser.add_argument('--modes',nargs='+',default=['both','serial','acq','track'],choices=['both','serial','acq','track'])
    parser.add_argument('--out',default='run-'+str(time.time_ns()))
    args = parser.parse_args()
    if not __debug__ or sys.platform!='darwin':
        parser.error('Use macOS Python with assertions enabled')
    for value in [args.out,args.snapshot]:
        if value is not None and (not value or value in ('.','..') or Path(value).name!=value):
            parser.error('Expected a single new directory name')
    if args.snapshot:
        old = BASE / args.snapshot
        current = QA_ROOT / 'perf3' / args.snapshot
        BASE = qa_path(old, BASE) if old.exists() and not current.exists() else qa_path(current)
    if len(set(args.versions))!=len(args.versions):
        parser.error('Use distinct versions')
    if args.prepare:
        prepare()
    if args.audit:
        audit(args.audit,BASE/args.out,args.modes)
    else:
        campaign(BASE/args.out,args.versions,5,['lab','cttc'])


if __name__ == '__main__':
    main()
