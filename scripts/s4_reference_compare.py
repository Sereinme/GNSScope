"""Strict local LabSat L2C CSV comparison. All differences are export minus IQ reference."""
import argparse
import csv
import hashlib
import json
import math
import sys
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
from s4_reference import FS, N, RF, load_frames, read_csv
from s4_reference_pvt import C, WE, channels, enu, geodetic, observe, satellite, solve, write_csv


# Regression guardrails for this recording, not receiver accuracy specifications.
LIMITS = dict(symbol_samples=2., frame_samples=2., gps_us=1., code_us=1., tx_us=1.,
              clock_model_ns=1., range_identity_m=.05, centered_range_m=45.,
              position_m=50., velocity_mps=2., drift_mps=1., doppler_hz=10.,
              wls_position_m=.001, wls_clock_m=.001, same_velocity_mps=.001, same_drift_mps=.001)
EPOCH = ('sample processed_samples status cm cl frames eph measurements rx_week rx_sow '
         'gps_week gps_sow x_m y_m z_m lat_deg lon_deg height_m clock_bias_s n prns '
         'rms_m gdop pdop hdop vdop vx_mps vy_mps vz_mps clock_drift_sps').split()
OBS = ('sample prn symbol_sample segment cm cl cl_phase cn0_dbhz doppler_hz ratio soft '
       'frames type frame_start next_tow_s week toe_s code_week code_sow tx_sow '
       'pseudorange_m used residual_m az_rad el_rad iono_m tropo_m sigma_m residual_mps').split()
END = 1121845248  # complex samples in the SHA-256 pinned S1 capture


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()


def rows(path, required):
    with path.open(newline='') as f:
        reader = csv.DictReader(f,strict=True)
        names = reader.fieldnames or []
        if len(set(names))!=len(names) or set(required)-set(names):
            raise ValueError(f'{path}: duplicate or missing headers {sorted(set(required)-set(names))}')
        values = []
        for row in reader:
            try:
                if None in row or None in row.values():
                    raise ValueError('ragged CSV')
                for k in required:
                    if k in ('status','prns'):
                        continue
                    if required is OBS and k in ('cm','cl','used'):
                        if row[k] not in ('true','false'):
                            raise ValueError(f'invalid {k}')
                        row[k] = row[k]=='true'
                    elif row[k]=='':
                        row[k] = None
                    elif k in ('sample','processed_samples','prn','segment','frames','type','next_tow_s',
                               'code_week','rx_week','gps_week','week','cl_phase','cm','cl','n','eph','measurements'):
                        row[k] = int(row[k])
                    else:
                        row[k] = float(row[k])
                        if not math.isfinite(row[k]):
                            raise ValueError(f'non-finite {k}')
                if row['sample'] is None:
                    raise ValueError('missing sample')
            except ValueError as exc:
                raise ValueError(f'{path}:{reader.line_num}: {exc}') from exc
            values.append(row)
    if not values:
        raise ValueError(f'{path}: empty CSV')
    return values


def stats(values):
    a = np.asarray(values,dtype=float)
    if not a.size:
        return {'n':0}
    if not np.isfinite(a).all():
        raise ValueError('non-finite comparison')
    return dict(n=len(a),mean=float(a.mean()),median=float(np.median(a)),
                p95_abs=float(np.percentile(abs(a),95)),max_abs=float(max(abs(a))))


def fit_time(e,s,t):
    # Same local fit as observe(). At EOF use the last 50 origins for a
    # separately labelled extrapolation; never count it as bracketed coverage.
    i = int(np.searchsorted(s,t))-1
    if i < 0 or t-s[-1] > 2*N:
        raise ValueError(f'{t}: outside supported code arc')
    indices = (np.arange(len(s)-50,len(s)) if i==len(s)-1 else
               np.arange(max(0,i-24),min(len(s),i+26)))
    slope,offset = np.polyfit(indices-i,s[indices]-indices*N,1)
    return e['block0_sv_s']+.02*(i+(t-i*N-offset)/(N+slope))


def reference_obs(bank,t,origin,tail):
    if not tail:
        return observe(bank,t,origin,'fit')
    result = []
    for sv,(e,s) in bank.items():
        code = fit_time(e,s,t)
        xyz,tx,clock,_,_ = satellite(e,code)
        tag = origin+t/FS
        result.append(dict(sv=sv,tag_s=tag,sv_tow_s=code,tx_tow_s=tx,raw_m=C*(tag-code),
                           xyz=xyz,clock_s=clock,iono=e['iono']))
    return result


def doppler_at(samples,hz,t):
    # The half-symbol phase discriminator estimates frequency at symbol center.
    i = np.searchsorted(samples,t-N/2)
    first = max(0,min(len(samples)-50,i-25))
    sl = slice(first,first+50)
    return np.polyfit((samples[sl]+N/2-t)/FS,hz[sl],1)[1]


def velocity(obs,bank,receiver,hz):
    """Differentiate rotated SV range and broadcast clock at fixed receiver.

    The independent observable is CM Doppler, never a difference of position fixes.
    """
    design, rhs = [],[]
    dt = .25
    for r in obs:
        eph = bank[r['sv']][0]
        def geometry(sv_time):
            xyz,_,clock,_,_ = satellite(eph,sv_time)
            angle = WE*np.linalg.norm(xyz-receiver)/C
            co,si = math.cos(angle),math.sin(angle)
            v = np.array([co*xyz[0]+si*xyz[1],co*xyz[1]-si*xyz[0],xyz[2]])-receiver
            return np.linalg.norm(v)-C*clock,v/np.linalg.norm(v)
        before,_ = geometry(r['sv_tow_s']-dt)
        after,_ = geometry(r['sv_tow_s']+dt)
        _,los = geometry(r['sv_tow_s'])
        design.append([*(-los),1.])
        rhs.append(-C/RF*hz[r['sv']]-(after-before)/(2*dt))
    v,_,rank,_ = np.linalg.lstsq(design,rhs,rcond=None)
    if rank!=4:
        raise ValueError('Doppler geometry rank < 4')
    return v


def xyz(fix):
    return np.array([fix[k+'_m'] for k in 'xyz'],float)


def solve_exported(sat, clock_corrected, atmosphere, sigma):
    """SVD least squares from geocenter. State and clock are in meters."""
    state = np.zeros(4)
    for _ in range(20):
        # GPS receive minus transmit time includes atmospheric propagation delay.
        angle = WE*(clock_corrected-state[3])/C
        co,si = np.cos(angle),np.sin(angle)
        rotated = sat.copy()
        rotated[:,0] = co*sat[:,0]+si*sat[:,1]
        rotated[:,1] = co*sat[:,1]-si*sat[:,0]
        delta = state[:3]-rotated
        rho = np.linalg.norm(delta,axis=1)
        design = np.column_stack((delta/rho[:,None],np.ones(len(sat))))
        residual = clock_corrected-atmosphere-rho-state[3]
        step,_,rank,_ = np.linalg.lstsq(design/sigma[:,None],residual/sigma,rcond=None)
        if rank!=4:
            raise ValueError('exported geometry rank < 4')
        state += step
        if np.linalg.norm(step)<1e-7:
            return state
    raise ArithmeticError('exported position did not converge')


def closure(row,current,used,bank):
    positions, corrected, delays, sigma, obs, hz = [],[],[],[],[],{}
    for sv in sorted(used):
        r = current[sv]
        for key in ('code_sow','pseudorange_m','iono_m','tropo_m','sigma_m','doppler_hz'):
            if r[key] is None or (key=='sigma_m' and r[key]<=0):
                raise ValueError(f'{sv}: invalid {key}')
        pos,_,clock,_,_ = satellite(bank[sv][0],r['code_sow'])
        positions.append(pos)
        corrected.append(r['pseudorange_m']+C*clock)
        delays.append(r['iono_m']+r['tropo_m'])
        sigma.append(r['sigma_m'])
        obs.append(dict(sv=sv,sv_tow_s=r['code_sow']))
        hz[sv] = r['doppler_hz']
    sat, ranges = np.array(positions),np.array(corrected)
    wls = solve_exported(sat,ranges,np.array(delays),np.array(sigma))
    ols = solve_exported(sat,ranges,np.array(delays),np.ones(len(sigma)))
    dx = xyz(row)-wls[:3]
    bias = C*row['clock_bias_s']-wls[3]
    v = velocity(obs,bank,xyz(row),hz)
    dv = np.array([row[f'v{k}_mps'] for k in 'xyz'])-v[:3]
    drift = C*row['clock_drift_sps']-v[3]
    return dict(sample=row['sample'],used=len(used),wls_x_m=wls[0],wls_y_m=wls[1],wls_z_m=wls[2],
                wls_bias_s=wls[3]/C,wls_dx_m=dx[0],wls_dy_m=dx[1],wls_dz_m=dx[2],
                wls_position_m=np.linalg.norm(dx),wls_clock_m=bias,wls_clock_s=bias/C,
                ols_x_m=ols[0],ols_y_m=ols[1],ols_z_m=ols[2],ols_bias_s=ols[3]/C,
                weighting_shift_m=np.linalg.norm(wls[:3]-ols[:3]),
                recomputed_vx_mps=v[0],recomputed_vy_mps=v[1],recomputed_vz_mps=v[2],
                recomputed_drift_sps=v[3]/C,same_dvx_mps=dv[0],same_dvy_mps=dv[1],same_dvz_mps=dv[2],
                same_velocity_mps=np.linalg.norm(dv),same_drift_mps=drift,same_drift_sps=drift/C)


def compare(args,report,errors):
    ref = args.reference
    meta = json.loads((ref/'availability.json').read_text())
    if meta['sha256']!='bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c':
        raise ValueError('wrong reference recording')
    bank = channels(ref)
    frames, freq, completed = {},{},{}
    for name,(e,s) in bank.items():
        frames[name] = load_frames(ref/f'{name}_frames.csv')
        freq[name] = np.array([float(r['doppler_hz']) for r in read_csv(ref/f'{name}_track.csv')])
        completed[name] = np.rint(s)+N
        if len(frames[name])!=8 or len(s)!=5482 or not np.isfinite(freq[name]).all():
            raise ValueError(f'incomplete reference {name}')
    week = next(iter(bank.values()))[0]['week']
    origin = math.ceil(np.median([e['block0_sv_s']-s[0]/FS for e,s in bank.values()]))
    ready = max(e['ready_sample'] for e,_ in bank.values())
    last = float(min(s[-1] for _,s in bank.values()))
    epochs,obs = rows(args.epochs,EPOCH),rows(args.observations,OBS)
    evidence = [ref/'availability.json',*(ref/f'{sv}_{kind}.csv' for sv in bank for kind in ('track','frames'))]
    report['inputs'] = {str(p):digest(p) for p in [args.epochs,args.observations,*evidence]}
    manifest = ref/'manifest.sha256'
    if manifest.exists():
        hashes = {Path(path).name:h for h,path in (line.split(maxsplit=1) for line in manifest.read_text().splitlines())}
        for p in evidence:
            if hashes.get(p.name)!=report['inputs'][str(p)]:
                raise ValueError(f'reference manifest mismatch: {p}')
    count = report['coverage'] = dict(epochs=len(epochs),observation_rows=len(obs),
        exported_fixes=sum(e['status']=='fix' for e in epochs),used_rows=sum(r['used'] for r in obs),
        measurement_rows=sum(r['pseudorange_m'] is not None for r in obs),
        expected_channel_rows=len(epochs)*len(bank),expected_code_rows=0,expected_frame_rows=0,
        expected_measurements=sum(t['sample']>=e['ready_sample'] for t in epochs for e,_ in bank.values()),
        eligible_samples=sum(ready<=e['sample']<=last for e in epochs),
        reference_frames=sum(map(len,frames.values())),reference_ready_sample=ready,
        last_common_origin_sample=float(last),bracketed_fixes=0,tail_fixes=0,cl_checked=0,
        symbol_checked=0,code_checked=0,frames_matched=0,frame_rows_checked=0)
    report['status_counts'] = dict(Counter(e['status'] for e in epochs))
    report['limits'] = LIMITS
    report['methods'] = dict(delta='CSV minus reference; SI except time fields explicitly labelled',
        position='unweighted fit + per-SV atmosphere, all eight; also solved with exported used subset',
        tail='outside last common origin: separate <=40 ms extension, not bracketed',
        pseudorange='subtract per-sample arithmetic mean of raw range differences over available measurements',
        cl='expected cl_phase = (latest complete CM block - first CNAV frame block) mod 75. Checks timing, not independent CL waveform correlation. segment is tracking arc ID.',
        velocity='independent 50-symbol (~1 s) local linear Doppler fit, -c/f times Hz; central +/-0.25 s satellite range and clock difference with Earth rotation; no atmospheric derivatives. Clock drift in m/s; not absolute velocity truth.',
        limits='recording-specific gross regression checks, not absolute accuracy bounds')
    grouped = defaultdict(dict)
    t,sv = None,None
    def check(ok,reason,detail=''):
        if not ok:
            errors.append(dict(sample=t,sv=sv,reason=reason,detail=str(detail)))
    def limit(key,value):
        check(math.isfinite(value) and abs(value)<=LIMITS[key],key,value)
    timeline = [row['sample'] for row in epochs]
    check(timeline==sorted(set(timeline)),'duplicate or unordered epoch')
    check(timeline[-1]==END,'missing EOF',timeline[-1])
    # Exporter revisions use 160 or 200 ms regular epochs plus an EOF sample.
    step = timeline[0]
    check(step in (8*N,10*N),'unexpected initial cadence',step)
    if step in (8*N,10*N):
        expected = set(range(step,END,step))|{END}
        # The earlier 160 ms batch exporter coalesced its final short read.
        if step==8*N:
            expected.discard(END//step*step)
        check(set(timeline)==expected,'cadence gaps or extra samples',sorted(set(timeline)^expected))
    for r in obs:
        t,sv = r['sample'],f"G{r['prn']:02d}"
        check(sv not in grouped[t],'duplicate observation PRN')
        check(sv in bank,'unknown PRN')
        grouped[t][sv] = r
    seen,previous = defaultdict(set),defaultdict(int)
    results,ranges,skipped,frame_log,alignment = [],[],[],[],[]
    closures = []
    report['methods']['closure'] = (
        'All fixes including EOF, used PRNs only. CSV code_sow with independent CNAV satellite(), '
        'CSV pseudorange + c*SV clock - CSV iono - CSV tropo. Rotated ECEF, zero-start SVD LS '
        'with 1/sigma_m row scaling and separately unit weights. weighting_shift_m is sensitivity only. '
        'Same-Doppler check uses CSV receiver XYZ, code_sow and doppler_hz, unweighted LS with '
        'central +/-0.25 s rotated geometric range and clock differences. No atmospheric rates. '
        'Differences are CSV minus recomputation; norms are 3D. No absolute accuracy claim.')
    local_epoch = None
    for row in epochs:
        t,sv = row['sample'],None
        current = grouped.pop(t,{})
        fix = row['status']=='fix'
        expected_rows = sum(t>=completed[k][frames[k][0]['block']+599] for k in bank)
        count['expected_code_rows'] += int(expected_rows)
        count['expected_frame_rows'] += int(expected_rows)
        check(t<=row['processed_samples']<=END,'processed sample bounds')
        check(row['status'] in ('fix','tracking','cnav','insufficient','rejected'),'status')
        check(set(current)==set(bank),'missing/extra channels',sorted(set(bank)^set(current)))
        used = {k for k,r in current.items() if r['used']}
        listed = [f'G{int(k):02d}' for k in row['prns'].split()]
        check(len(set(listed))==len(listed) and set(listed)==used and
              (row['n'] or 0)==len(used) and (len(used)>=4 if fix else not used),'used set/n/prns',listed)
        measured = {k for k,r in current.items() if r['pseudorange_m'] is not None}
        check(used<=measured,'used without measurement')
        expected_measured = {k for k,(e,_) in bank.items() if t>=e['ready_sample']}
        check(measured==expected_measured,'measurement coverage',sorted(measured^expected_measured))
        totals = dict(cm=sum(r['cm'] for r in current.values()),cl=sum(r['cl'] for r in current.values()),
                      frames=sum(r['frames'] for r in current.values()),eph=sum(r['toe_s'] is not None for r in current.values()),
                      measurements=len(measured))
        for key,value in totals.items():
            check(row[key]==value,'epoch '+key,value)
        check(fix==(row['gps_sow'] is not None) and fix==(row['x_m'] is not None),'fix fields')
        if fix:
            for key in 'rx_week rx_sow gps_week gps_sow x_m y_m z_m clock_bias_s vx_mps vy_mps vz_mps clock_drift_sps'.split():
                if row[key] is None:
                    raise ValueError(f'{t}: missing fix field {key}')
        if row['rx_sow'] is not None:
            check(row['rx_week']==week,'receiver week')
            if local_epoch is None:
                local_epoch = row['rx_sow']-t/FS
            check(abs(row['rx_sow']-t/FS-local_epoch)<1e-8,'local time discontinuity')
        for sv,r in current.items():
            if sv not in bank:
                continue
            e,s = bank[sv]
            j = int(np.searchsorted(completed[sv],t,side='right'))-1
            check(0<=j<len(s),'unmatched symbol')
            if j<0:
                continue
            limit('symbol_samples',r['symbol_sample']-s[j])
            count['symbol_checked'] += 1
            check(r['cm'] and r['segment']==0,'CM arc break')
            expected_phase = (j-frames[sv][0]['block'])%75
            check(r['cl'] and r['cl_phase']==expected_phase,'CL phase',f"{r['cl_phase']} vs {expected_phase}")
            count['cl_checked'] += 1
            available = [f for f in frames[sv] if f['block']+599<=j]
            check(len(available)==r['frames'],'cumulative frame count',f"{r['frames']} vs {len(available)}")
            if available:
                f = available[-1]
                match = (r['type']==f['type'] and r['next_tow_s']==f['next_tow_s'] and
                         r['frame_start'] is not None and abs(r['frame_start']-f['sample'])<=LIMITS['frame_samples'])
                check(match,'frame type/TOW/start',f"expected {f['type']}/{f['next_tow_s']}/{f['sample']}")
                count['frame_rows_checked'] += 1
                if match:
                    seen[sv].add(f['block'])
                if r['frames']!=previous[sv]:
                    frame_log.append(dict(sample=t,sv=sv,frames=r['frames'],mt=r['type'],tow=r['next_tow_s'],
                                          frame_start=r['frame_start'],reference_start=f['sample'],matched=match))
            else:
                check(all(r[k] is None for k in ('type','next_tow_s','frame_start')),'early frame')
            previous[sv] = r['frames']
            check((r['week']==week and r['code_week']==week and r['code_sow'] is not None) if available
                  else all(r[k] is None for k in ('week','code_week','code_sow')),'code anchor/week')
            ref_code = fit_time(e,s,t)
            if r['code_sow'] is not None:
                limit('code_us',1e6*(r['code_sow']-ref_code))
                count['code_checked'] += 1
            alignment.append(dict(sample=t,sv=sv,block=j,symbol_error_samples=r['symbol_sample']-s[j],
                                  cl_phase=r['cl_phase'],ref_cl_phase=expected_phase,segment=r['segment'],
                                  frames=r['frames'],ref_frames=len(available),mt=r['type'],tow=r['next_tow_s'],
                                  ref_mt=available[-1]['type'] if available else None,
                                  ref_tow=available[-1]['next_tow_s'] if available else None,
                                  code_sow=r['code_sow'],ref_code_sow=ref_code,used=r['used']))
            check((r['toe_s']==e['toe_s']) if t>=e['ready_sample'] else r['toe_s'] is None,'toe availability')
            check((r['tx_sow'] is not None)==(sv in measured),'partial measurement')
            check((r['residual_m'] is not None)==r['used'],'used diagnostics')
            if sv in measured:
                check(r['toe_s']==e['toe_s'],'measurement without ephemeris')
                _,tx,_,_,_ = satellite(e,r['code_sow'])
                limit('clock_model_ns',1e9*(r['tx_sow']-tx))
                limit('range_identity_m',r['pseudorange_m']-C*(row['rx_sow']-r['code_sow']))
        sv = None
        if fix:
            try:
                item = closure(row,current,used,bank)
            except (ValueError,ArithmeticError,np.linalg.LinAlgError) as exc:
                check(False,'same observation closure',exc)
            else:
                closures.append(item)
                for key in ('wls_position_m','wls_clock_m','same_velocity_mps','same_drift_mps'):
                    limit(key,item[key])
        if not fix or t<ready or t>last+2*N:
            reason = 'before common CEI' if t<ready else ('no exported fix' if not fix else 'outside tracking arc')
            skipped.append(dict(sample=t,status=row['status'],reason=reason))
            check(not fix and t<ready,'unmatched epoch',reason)
            continue
        tail = t>last
        if tail:
            skipped.append(dict(sample=t,status=row['status'],reason='past last common origin; separate short extrapolation'))
        count['tail_fixes' if tail else 'bracketed_fixes'] += 1
        refs = reference_obs(bank,t,origin,tail)
        ref_fix = solve(refs,True)[0]
        same = [r for r in refs if r['sv'] in used]
        if len(same)<4:
            raise ValueError(f'{t}: fewer than four valid used PRNs')
        same_fix = ref_fix if len(same)==len(refs) else solve(same,True)[0]
        loc = xyz(ref_fix)
        diff = xyz(row)-loc
        rot = enu(*geodetic(loc)[:2])
        east,north,up = rot@diff
        limit('position_m',np.linalg.norm(diff))
        limit('position_m',np.linalg.norm(xyz(row)-xyz(same_fix)))
        check(row['gps_week']==week,'GPS week')
        check(abs(row['rx_sow']-row['clock_bias_s']-row['gps_sow'])<1e-9,'GPS clock identity')
        gps_us = (row['gps_sow']-ref_fix['gps_rx_tow_s'])*1e6
        limit('gps_us',gps_us)
        hz = {k:doppler_at(s,freq[k],t) for k,(_,s) in bank.items()}
        vel = velocity(same,bank,xyz(same_fix),hz)
        dv = np.array([row[f'v{k}_mps'] for k in 'xyz'],float)-vel[:3]
        drift = C*row['clock_drift_sps']-vel[3]
        limit('velocity_mps',np.linalg.norm(dv))
        limit('drift_mps',drift)
        common = np.mean([current[r['sv']]['pseudorange_m']-r['raw_m'] for r in refs if r['sv'] in measured])
        results.append(dict(sample=t,tail=int(tail),used=len(used),dx_m=diff[0],dy_m=diff[1],dz_m=diff[2],
                            east_m=east,north_m=north,up_m=up,horizontal_m=math.hypot(east,north),
                            position_m=np.linalg.norm(diff),same_used_m=np.linalg.norm(xyz(row)-xyz(same_fix)),
                            gps_us=gps_us,common_m=common,ref_gps_sow=ref_fix['gps_rx_tow_s'],
                            ref_x_m=loc[0],ref_y_m=loc[1],ref_z_m=loc[2],ref_vx_mps=vel[0],ref_vy_mps=vel[1],
                            ref_vz_mps=vel[2],ref_drift_sps=vel[3]/C,dvx_mps=dv[0],dvy_mps=dv[1],dvz_mps=dv[2],
                            velocity_mps=np.linalg.norm(dv),drift_mps=drift,drift_sps=drift/C))
        for r in refs:
            sv = r['sv']
            if sv not in measured:
                continue
            a = current[sv]
            centered = a['pseudorange_m']-r['raw_m']-common
            tx_us = (a['tx_sow']-r['tx_tow_s'])*1e6
            dhz = a['doppler_hz']-hz[sv]
            limit('centered_range_m',centered)
            limit('tx_us',tx_us)
            limit('doppler_hz',dhz)
            ranges.append(dict(sample=t,tail=int(tail),sv=sv,used=a['used'],ref_raw_m=r['raw_m'],
                               export_m=a['pseudorange_m'],common_m=common,centered_range_m=centered,
                               code_us=(a['code_sow']-r['sv_tow_s'])*1e6,tx_us=tx_us,
                               ref_doppler_hz=hz[sv],doppler_hz=dhz))
    t,sv = None,None
    check(not grouped,'orphan observation samples',sorted(grouped)[:10])
    for sv,fs in frames.items():
        for f in fs:
            check(f['block'] in seen[sv],'missing frame',f"MT{f['type']} TOW {f['next_tow_s']}")
    sv = None
    count.update(frames_matched=sum(map(len,seen.values())),compared_ranges=len(ranges),
                 compared_used=sum(r['used'] for r in ranges),non_integer_fixes=sum(r['sample']%FS!=0 for r in results),
                 bracketed_ranges=sum(not r['tail'] for r in ranges),compared_velocity=len(results))
    count['closure_fixes'] = len(closures)
    count['closure_used'] = sum(r['used'] for r in closures)
    check(len(closures)==count['exported_fixes'] and count['closure_used']==count['used_rows'],'closure coverage')
    report['closure'] = {k:stats([r[k] for r in closures]) for k in (
        'wls_position_m','wls_clock_m','wls_clock_s','weighting_shift_m','same_dvx_mps','same_dvy_mps',
        'same_dvz_mps','same_velocity_mps','same_drift_mps','same_drift_sps')}
    if closures:
        write_csv(args.out/'closure.csv',closures)
    check(count['compared_used']==count['used_rows'],'used coverage')
    check(count['compared_ranges']==count['measurement_rows'],'uncompared measurements')
    check(count['bracketed_fixes']+count['tail_fixes']==count['exported_fixes'],'uncompared fixes')
    check(count['bracketed_fixes']==count['eligible_samples']>0,'incomplete fix coverage')
    report['unmatched_or_extended'] = dict(Counter(r['reason'] for r in skipped))
    report['frames_per_sv'] = {k:len(seen[k]) for k in bank}
    report['bracketed'] = {}
    for table,keys in [(results,'position_m same_used_m horizontal_m east_m north_m up_m gps_us velocity_mps drift_mps drift_sps'),
                       (ranges,'centered_range_m code_us tx_us doppler_hz')]:
        for k in keys.split():
            report['bracketed'][k] = stats([r[k] for r in table if not r['tail']])
    report['per_sv_centered_range_m'] = {k:stats([r['centered_range_m'] for r in ranges if r['sv']==k and not r['tail']]) for k in bank}
    for filename,table in [('epochs',results),('ranges',ranges),('frames',frame_log),('unmatched',skipped),('alignment',alignment)]:
        if table:
            write_csv(args.out/f'{filename}.csv',table)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('reference','epochs','observations','out'):
        parser.add_argument('--'+name,type=Path,required=True)
    args = parser.parse_args()
    try:
        args.out.mkdir(parents=True,exist_ok=False)
    except OSError as exc:
        parser.error(str(exc))
    report,errors = {},[]
    try:
        compare(args,report,errors)
    except (ValueError,OSError,TypeError,KeyError,ArithmeticError,IndexError,StopIteration,csv.Error,np.linalg.LinAlgError) as exc:
        errors.append(dict(sample=None,sv=None,reason=type(exc).__name__,detail=str(exc)))
    if errors:
        write_csv(args.out/'errors.csv',errors)
    report.update(status='FAIL' if errors else 'PASS',errors=dict(Counter(e['reason'] for e in errors)))
    with (args.out/'summary.json').open('x') as f:
        json.dump(report,f,indent=2,allow_nan=False)
    print(report['status'],args.out,report.get('coverage'),report['errors'])
    if errors:
        print('First failure:',errors[0],file=sys.stderr)
        return 1
    return 0


if __name__=='__main__':
    sys.exit(main())
