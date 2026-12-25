"""GPS L2C truth evaluation or paired LabSat attribution.
--truth-only --epochs FILE --truth FILE --out NEW_DIRECTORY accepts core or Rune exports.
Truth CSV: gps_week,gps_sow,x_m,y_m,z_m (optional sample,vx_mps,vy_mps,vz_mps).

GPS time is continuous (full week, seconds in [0,604800)); ECEF WGS84 meters.
Supply only independently established, time-synchronized antenna positions.
Optional ECEF velocities are in m/s. Leave all three cells blank when unavailable.
"""
import argparse
import bisect
import csv
import hashlib
import json
import math
import sys
from collections import Counter
from decimal import Decimal
from itertools import groupby
from pathlib import Path

import numpy as np

SV = ('G03','G10','G25','G26','G28','G29','G31','G32')
TRUTH_FIELDS = ('gps_week','gps_sow','x_m','y_m','z_m')
VELOCITY_FIELDS = ('vx_mps','vy_mps','vz_mps')
COMPONENTS = ('x','y','z','east','north','up','horizontal','3d')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def number(value):
    v = float(value)
    require(math.isfinite(v), f'non-finite number: {value}')
    return v


def index(value,label):
    require(value.isascii() and value.isdigit() and int(value)<2**64,f'invalid {label}: {value!r}')
    return int(value)


def position(row):
    xyz = np.array([number(row[k]) for k in TRUTH_FIELDS[2:]])
    require(0<math.hypot(*xyz)<math.inf,'invalid zero or overflowing ECEF position')
    return xyz


def velocity(row):
    columns = set(VELOCITY_FIELDS).intersection(row)
    require(not columns or len(columns)==3,'incomplete ECEF velocity header')
    if not columns:
        return None
    values = [row[k] for k in VELOCITY_FIELDS]
    if all(v is None or v=='' for v in values):
        return None
    require(all(v is not None and v!='' for v in values),'incomplete ECEF velocity')
    return np.array([number(v) for v in values])


def read_table(path,optional=()):
    with path.open(newline='',encoding='utf-8-sig') as f:
        reader = csv.DictReader(f,strict=True)
        keys = reader.fieldnames
        require(keys and len(keys)==len(set(keys)) and all(keys), f'{path}: invalid header')
        rows = []
        for r in reader:
            require(None not in r and all((v and v.strip()) or (k in optional and v=='') for k,v in r.items()),
                    f'{path}:{reader.line_num}: missing or extra field')
            rows.append(r)
    require(rows, f'{path}: empty CSV')
    return rows


def gps_time(week,sow):
    require(str(week).isascii() and str(week).isdigit() and 0<=int(week)<=65535,
            f'invalid full GPS week {week}')
    number(sow)
    seconds = Decimal(str(sow))
    require(0<=seconds<604800, f'invalid GPS SOW {sow}')
    return Decimal(int(week)*604800)+seconds


class Truth:
    def __init__(self,path,max_gap_s):
        require(number(max_gap_s)>0,'max-gap-s must be positive')
        self.gap = Decimal(str(max_gap_s))
        self.times, self.xyz, self.velocities = [], [], []
        last_sample = -1
        for i,r in enumerate(read_table(path,VELOCITY_FIELDS),2):
            require(set(TRUTH_FIELDS)<=set(r),f'{path}: expected {TRUTH_FIELDS}')
            if 'sample' in r:
                sample = index(r['sample'],'truth sample')
                require(sample>last_sample,f'{path}:{i}: duplicate or decreasing truth sample')
                last_sample = sample
            self.velocities.append(velocity(r))
            t = gps_time(r['gps_week'],r['gps_sow'])
            require(not self.times or t>self.times[-1],f'{path}:{i}: duplicate or decreasing GPS time')
            self.times.append(t)
            self.xyz.append(position(r))

    def at(self,week,sow):
        status,x,gap,_ = self.state_at(week,sow)
        return status,x,gap

    def state_at(self,week,sow):
        t = gps_time(week,sow)
        j = bisect.bisect_left(self.times,t)
        if j<len(self.times) and self.times[j]==t:
            return 'exact',self.xyz[j],0.,self.velocities[j]
        if j==0 or j==len(self.times):
            return 'outside',None,None,None
        gap = self.times[j]-self.times[j-1]
        if gap>self.gap:
            return 'gap',None,float(gap),None
        u = float((t-self.times[j-1])/gap)
        a,b = self.velocities[j-1:j+1]
        v = None if a is None or b is None else (1-u)*a+u*b
        return 'interpolated',(1-u)*self.xyz[j-1]+u*self.xyz[j],float(gap),v


def vector(name,d,rotation,unit='m'):
    e,n,u = rotation@d
    return {f'{name}_{k}_{unit}':float(x) for k,x in zip(
        COMPONENTS,(*d,e,n,u,math.hypot(e,n),math.hypot(*d)))}


def truth_rotation(truth):
    # WGS84 geodetic normal at truth. No receiver/reference modules needed.
    x,y,z = truth
    require(0<math.hypot(x,y,z)<math.inf,'invalid truth ECEF')
    p,lon = math.hypot(x,y),math.atan2(y,x)
    e2 = 6.6943799901413165e-3
    lat = math.atan2(z,p)
    for _ in range(8):
        n = 6378137./math.sqrt(1-e2*math.sin(lat)**2)
        lat = math.atan2(z+n*e2*math.sin(lat),p)
    s,c = math.sin(lat),math.cos(lat)
    sl,cl = math.sin(lon),math.cos(lon)
    return np.array([[-sl,cl,0],[-s*cl,-s*sl,c],[c*cl,c*sl,s]])


def truth_error(position,truth):
    return vector('error',position-truth,truth_rotation(truth))


def compare_truth(fix,truth):
    status,x,gap,v = truth.state_at(fix['gps_week'],fix['gps_sow'])
    estimated = velocity(fix)
    row = dict(status=status,gap_s=gap,velocity_status=status)
    if estimated is not None:
        row.update(zip(VELOCITY_FIELDS,estimated))
    pos = position(fix)
    if x is None:
        return row
    row.update(truth_x_m=x[0],truth_y_m=x[1],truth_z_m=x[2],**truth_error(pos,x))
    if v is None:
        row['velocity_status'] = 'missing_truth_velocity'
    else:
        row.update(truth_vx_mps=v[0],truth_vy_mps=v[1],truth_vz_mps=v[2])
        if estimated is None:
            row['velocity_status'] = 'missing_solution_velocity'
        else:
            row.update(vector('velocity_error',estimated-v,truth_rotation(x),'mps'))
    return row


def metrics(values):
    a = np.asarray(values,float)
    if not len(a):
        return {'n':0}
    require(np.isfinite(a).all(),'non-finite statistic')
    return dict(n=len(a),mean=float(a.mean()),median=float(np.median(a)),
                rms=float(np.sqrt(np.mean(a*a))),p95=float(np.percentile(a,95)),
                p95_abs=float(np.percentile(abs(a),95)),max_abs=float(max(abs(a))))


def summarize(rows,exclude=()):
    if not rows:
        return {}
    keys = set(rows[0])-{'sample','tail','sv','gps_week','gps_sow','status','from_sample'}-set(exclude)
    return {k:metrics([r[k] for r in rows]) for k in sorted(keys)}


def split(rows):
    return {key:[r for r in rows if r['tail']==flag] for flag,key in enumerate(('interior','tail'))}


def error_metrics(rows,prefix):
    return {k:metrics([r[k] for r in rows]) for k in rows[0] if k.startswith(prefix)} if rows else {}


def missing_intervals(rows,field):
    """Consecutive input epochs only. No invented GPS time for periods without a fix."""
    result = []
    for reason,group in groupby(rows,key=lambda r:r[field]):
        if reason in ('exact','interpolated'):
            continue
        part = list(group)
        result.append(dict(reason=reason,first_sample=part[0]['sample'],last_sample=part[-1]['sample'],
                           epochs=len(part)))
    return result


def velocity_report(rows):
    valid = [r for r in rows if r['velocity_status'] in ('exact','interpolated')]
    fixes = sum(r['status']!='no_fix' for r in rows)
    solved = sum('vx_mps' in r for r in rows)
    matched = len(valid)
    return dict(solutions=solved,matched=matched,
                fraction_of_epochs=matched/len(rows) if rows else None,
                fraction_of_fixes=matched/fixes if fixes else None,
                 fraction_of_velocity_solutions=matched/solved if solved else None,
                 reasons=dict(Counter(r['velocity_status'] for r in rows)),
                 missing_intervals=missing_intervals(rows,'velocity_status'),
                errors=error_metrics(valid,'velocity_error_'))


def truth_report(rows):
    answer = {}
    for name,part in {'all':rows,**split(rows)}.items():
        valid = [r for r in part if r['status'] in ('exact','interpolated')]
        answer[name] = dict(expected=len(part),matched=len(valid),coverage=len(valid)/len(part) if part else 0.,
                            reasons=dict(Counter(r['status'] for r in part)),
                            missing_intervals=missing_intervals(part,'status'),
                            errors=error_metrics(valid,'error_'))
        if part and 'velocity_status' in part[0]:
            answer[name]['velocity'] = velocity_report(part)
    return answer


def unique(rows,keys,label):
    result = {}
    for r in rows:
        k = tuple(r[key] for key in keys)
        require(k not in result,f'{label}: duplicate {k}')
        result[k] = r
    return result


def validate_json(x):
    if isinstance(x,dict):
        for v in x.values():
            validate_json(v)
    elif isinstance(x,list):
        for v in x:
            validate_json(v)
    elif isinstance(x,float):
        number(x)


def verify_table(source,replay,keys):
    a = unique(read_table(source),keys,source)
    b = unique(read_table(replay),keys,replay)
    require(a.keys()==b.keys(),f'{source}: sample/SV mismatch ({len(a)} vs {len(b)})')
    for key,r in a.items():
        require(r.keys()==b[key].keys(),f'{source}: column mismatch')
        for k,value in r.items():
            expected = b[key][k]
            if k in ('sample','tail','sv','used'):
                ok = value==expected
            else:
                r[k] = number(value)
                ok = math.isclose(r[k],number(expected),abs_tol=1e-8,rel_tol=1e-13)
            require(ok,f'{source}: {key} {k} differs from replay')
    return a


def load(paths,reference,out):
    import s4_reference_compare as check
    from s4_reference import FS
    samples = (*range(216*(FS//5),check.END,FS//5),check.END)
    ep,ob,folder = paths
    run = ep.parent
    source = folder/'summary.json'
    meta = json.loads(source.read_text())
    validate_json(meta)
    require(meta['status']=='PASS' and meta['errors']=={},f'{source}: comparison failed')
    replay = out/'replay'
    replay.mkdir(parents=True)
    report,errors = {},[]
    check.compare(argparse.Namespace(epochs=ep,observations=ob,reference=reference,out=replay),report,errors)
    require(not errors,f'{run}: independent comparison failed: {errors[:2]}')
    require(meta['coverage']==report['coverage'],f'{source}: coverage mismatch')
    require(Counter(meta['inputs'].values())==Counter(report['inputs'].values()),f'{source}: input digest mismatch')
    tables = [verify_table(folder/name,replay/name,keys) for name,keys in (
        ('epochs.csv',('sample',)),('ranges.csv',('sample','sv')),('closure.csv',('sample',)))]
    epochs = check.rows(ep,check.EPOCH)
    fixes = [r for r in epochs if r['status']=='fix']
    require(tuple(r['sample'] for r in fixes)==samples,f'{run}: unexpected fix schedule')
    for r in fixes:
        require(all(r[k] is not None for k in check.EPOCH),f'{ep}: incomplete fix at {r["sample"]}')
    obs = unique([r for r in check.rows(ob,check.OBS) if r['used']],('sample','prn'),ob)
    require(set(obs)=={(t,int(k[1:])) for t in samples for k in SV},f'{ob}: used constellation mismatch')
    for r in obs.values():
        for key in check.OBS:
            require(r[key] is not None,f'{ob}: missing {key} at {r["sample"]}')
        if 'jitter_cm_chips' in r:
            number(r['jitter_cm_chips'])
    inputs = {str(p):check.digest(p) for p in (ep,ob,source,folder/'epochs.csv',folder/'ranges.csv',folder/'closure.csv')}
    return fixes,obs,*tables,dict(inputs=inputs,coverage=report['coverage'])


def predict(r,fix):
    """Held-out raw IQ range residual, using only the other seven for state estimation."""
    import s4_reference_compare as check
    from s4_reference_pvt import C, WE, delays
    x = check.xyz(fix)
    pos = sat = r['xyz']
    for _ in range(3):
        theta = WE*np.linalg.norm(pos-x)/C
        c,s = math.cos(theta),math.sin(theta)
        pos = np.array([c*sat[0]+s*sat[1],c*sat[1]-s*sat[0],sat[2]])
    rho = np.linalg.norm(pos-x)
    _,_,ion,trop = delays(x,(pos-x)/rho,fix['gps_rx_tow_s'],r['iono'])
    return rho+fix['bias_m']+ion+trop-C*r['clock_s']


def iq_epoch(bank,origin,t):
    import s4_reference_compare as check
    from s4_reference_pvt import solve
    refs = check.reference_obs(bank,t,origin,t==check.END)
    full,residual,*_ = solve(refs,True)
    result = {}
    for i,r in enumerate(refs):
        seven = solve(refs[:i]+refs[i+1:],True)[0]
        predicted = predict(r,seven)
        result[r['sv']] = dict(iq_residual_m=residual[i],iq_loo_prediction_m=predicted,
            iq_loo_residual_m=r['raw_m']-predicted,iq_loo_shift_m=np.linalg.norm(check.xyz(seven)-check.xyz(full)))
    return check.xyz(full),result,refs


def exported_loo(bank,refs,fix,obs):
    """Seven exported codes with fixed CSV corrections, scored on the omitted IQ code."""
    import s4_reference_compare as check
    from s4_reference_pvt import C, satellite
    t = fix['sample']
    rows = [obs[t,int(k[1:])] for k in SV]
    sats = [satellite(bank[k][0],r['code_sow']) for k,r in zip(SV,rows)]
    positions = np.array([s[0] for s in sats])
    codes = np.array([r['pseudorange_m']+C*s[2] for r,s in zip(rows,sats)])
    atm = np.array([r['iono_m']+r['tropo_m'] for r in rows])
    sigma = np.array([r['sigma_m'] for r in rows])
    results = {}
    for i,ref in enumerate(refs):
        keep = np.arange(len(rows))!=i
        errors = {}
        for model,scale in [('wls',sigma),('ols',np.ones_like(sigma))]:
            state = check.solve_exported(positions[keep],codes[keep],atm[keep],scale[keep])
            # Clock in the IQ tag, without using the omitted pseudorange for alignment.
            solution = dict(x_m=state[0],y_m=state[1],z_m=state[2],
                            gps_rx_tow_s=fix['rx_sow']-state[3]/C,
                            bias_m=state[3]+C*(ref['tag_s']-fix['rx_sow']))
            errors[model+'_loo_iq_m'] = ref['raw_m']-predict(ref,solution)
        errors['loo_abs_weight_delta_m'] = abs(errors['wls_loo_iq_m'])-abs(errors['ols_loo_iq_m'])
        results[ref['sv']] = errors
    return results


def center(values):
    a = np.array(values,float)
    return a-a.mean()


def code_change(t0,t,previous,current):
    import s4_reference_compare as check
    from s4_reference import FS, RF
    from s4_reference_pvt import C
    # Trapezoid over receiver sample time; center each interval to discard common clock rate.
    dt = (t-t0)/FS
    def difference(code,hz):
        dc = np.array([b[code]-a[code] for a,b in zip(previous,current)])
        integrated = np.array([-.5*(a[hz]+b[hz])*dt*C/RF for a,b in zip(previous,current)])
        return center(dc),center(integrated),center(dc-integrated)
    dc,dr,d = difference('code_m','hz')
    ic,ir,i = difference('iq_code_m','iq_hz')
    return [dict(sample=t,tail=int(t==check.END),from_sample=t0,sv=k,dt_s=dt,
                 code_change_m=dc[j],integrated_doppler_m=dr[j],code_minus_doppler_m=d[j],
                 iq_code_change_m=ic[j],iq_integrated_doppler_m=ir[j],iq_code_minus_doppler_m=i[j],
                 differential_m=d[j]-i[j]) for j,k in enumerate(SV)]


def coordinates(r,prefix):
    return np.array([r[prefix+k+'_m'] for k in 'xyz'])


def decompose(program,wls,ols,iq):
    from s4_reference_pvt import enu, geodetic
    rotation = enu(*geodetic(iq)[:2])
    parts = dict(program_wls=program-wls,weight=wls-ols,input_model=ols-iq,total=program-iq)
    parts['closure'] = parts['total']-parts['program_wls']-parts['weight']-parts['input_model']
    require(np.linalg.norm(parts['closure'])<1e-8,'vector closure failed')
    return {key:v for name,d in parts.items() for key,v in vector(name,d,rotation).items()}


def report_tables(out,tables):
    from s4_reference_pvt import write_csv
    report = {}
    for name,rows in tables.items():
        if not rows:
            continue
        report[name] = {}
        for label,part in split(rows).items():
            item = dict(rows=len(part),metrics=summarize(part))
            if 'sv' in rows[0]:
                item['per_sv'] = {k:summarize([r for r in part if r['sv']==k]) for k in SV}
            report[name][label] = item
        write_csv(out/f'{name}.csv',rows)
    return report


def evaluate(run,out,reference,bank,iq,truth):
    import s4_reference_compare as check
    from s4_reference_pvt import write_csv
    fixes,obs,epochs,ranges,closures,report = load(run,reference,out)
    vectors,signals,changes,absolute = [],[],[],[]
    previous = None
    for fix in fixes:
        t = fix['sample']
        key = (str(t),)
        tail = int(t==check.END)
        epoch,cl = epochs[key],closures[key]
        require(int(epoch['tail'])==tail and int(epoch['used'])==int(cl['used'])==len(SV),f'{t}: split/used')
        ref,loo,refs = iq(t)
        predictions = exported_loo(bank,refs,fix,obs)
        require(np.linalg.norm(ref-coordinates(epoch,'ref_'))<1e-6,f'{t}: IQ position mismatch')
        pos = check.xyz(fix)
        wls,ols = coordinates(cl,'wls_'),coordinates(cl,'ols_')
        terms = decompose(pos,wls,ols,ref)
        require(abs(terms['total_3d_m']-epoch['position_m'])<1e-7 and
                abs(terms['weight_3d_m']-cl['weighting_shift_m'])<1e-7,f'{t}: inconsistent vector norms')
        tags = dict(sample=t,tail=tail,gps_week=fix['gps_week'],gps_sow=fix['gps_sow'])
        vectors.append(dict(**tags,**terms,position_rms_m=fix['rms_m'],pdop=fix['pdop'],
                            gps_us=epoch['gps_us'],velocity_mps=epoch['velocity_mps'],
                            same_velocity_mps=cl['same_velocity_mps'],same_drift_mps=cl['same_drift_mps']))
        if truth:
            absolute.append(dict(**tags,**compare_truth(fix,truth)))
        current = []
        for k in SV:
            a = obs[t,int(k[1:])]
            b = ranges[str(t),k]
            require(int(b['tail'])==tail and b['used']=='True',f'{t} {k}: tail or used mismatch')
            current.append(dict(sample=t,tail=tail,sv=k,code_m=a['pseudorange_m'],iq_code_m=b['ref_raw_m'],
                hz=a['doppler_hz'],iq_hz=b['ref_doppler_hz'],delta_hz=b['doppler_hz'],
                centered_code_m=b['centered_range_m'],residual_m=a['residual_m'],residual_mps=a['residual_mps'],
                sigma_m=a['sigma_m'],weight_per_m2=1/a['sigma_m']**2,normalized_residual=a['residual_m']/a['sigma_m'],
                elevation_deg=math.degrees(a['el_rad']),cn0_dbhz=a['cn0_dbhz'],iono_m=a['iono_m'],tropo_m=a['tropo_m'],
                **loo[k],**predictions[k]))
        wsum = sum(r['weight_per_m2'] for r in current)
        # Transform the export into the IQ receiver tag using the other seven codes only.
        biases = np.array([r['code_m']-r['iq_code_m'] for r in current])
        for j,r in enumerate(current):
            require(abs(r['centered_code_m']-center(biases)[j])<1e-6,f'{t}: centered code mismatch')
            r['weight_fraction'] = r['weight_per_m2']/wsum
            r['export_vs_iq_loo_m'] = r['code_m']-np.delete(biases,j).mean()-r['iq_loo_prediction_m']
        signals.extend(current)
        if previous is not None:
            changes.extend(code_change(previous[0]['sample'],t,previous,current))
        previous = current
    tables = dict(vectors=vectors,signals=signals,changes=changes)
    report.update(report_tables(out,tables))
    report['truth'] = {'status':'unavailable'}
    if truth:
        coverage = truth_report(absolute)
        matched = coverage['all']['matched']
        report['truth'] = dict(status='full' if matched==len(fixes) else 'partial' if matched else 'no_overlap',**coverage)
        fields = list(dict.fromkeys(k for r in absolute for k in r))
        write_csv(out/'truth.csv',[{k:r.get(k) for k in fields} for r in absolute])
        for name,prefix in [('truth','error_'),('truth_velocity','velocity_error_')]:
            tables[name] = [{k:v for k,v in r.items() if k in ('sample','tail') or k.startswith(prefix)}
                            for r in absolute if any(k.startswith(prefix) for k in r)]
    return report,tables


def paired(before,after,out):
    out.mkdir()
    differences = {}
    for name,rows in after.items():
        keys = ('sample','sv') if name in ('signals','changes') else ('sample',)
        old,new = unique(before[name],keys,name),unique(rows,keys,name)
        if name not in ('truth','truth_velocity'):
            require(old.keys()==new.keys(),f'{name}: unmatched before/after')
        pairs = []
        for key,r in new.items():
            if key not in old:
                continue  # external truth metrics are paired on common coverage only
            a = old[key]
            require(a['tail']==r['tail'],f'{key}: tail mismatch')
            item = {k:r[k] for k in (*keys,'tail')}
            for k,v in r.items():
                if k in item or k in ('from_sample','status','gps_week','gps_sow','gap_s') or k.startswith('truth_'):
                    continue
                item['delta_'+k] = v-a[k]
                if k in ('centered_code_m','export_vs_iq_loo_m','residual_m','code_minus_doppler_m','differential_m',
                         'wls_loo_iq_m','ols_loo_iq_m'):
                    item['delta_abs_'+k] = abs(v)-abs(a[k])
            pairs.append(item)
        differences[name] = pairs
    report = report_tables(out,differences)
    if 'truth' in after:
        report['truth_common_samples'] = len(differences['truth'])
        report['truth_velocity_common_samples'] = len(differences['truth_velocity'])
    return report


def epoch_groups(path):
    """Stream core epochs or consecutive Rune channel groups. Never sort or fill gaps."""
    with path.open(newline='',encoding='utf-8-sig') as f:
        reader = csv.DictReader(f,strict=True)
        fields = reader.fieldnames or []
        require(len(fields)==len(set(fields)) and all(fields) and
                {'sample','status',*TRUTH_FIELDS}<=set(fields),f'{path}: invalid epochs header')
        rune = 'signal' in fields or 'prn' in fields
        if rune:
            require({'epoch','signal','prn'}<=set(fields),f'{path}: incomplete Rune header')
        common = set(('signal epoch sample processed_samples status gps_week gps_sow lat_deg lon_deg '
                      'height_m x_m y_m z_m vx_mps vy_mps vz_mps clock_bias_s clock_drift_sps n_sats '
                      'gdop pdop hdop vdop tdop residual_rms_m receiver_week receiver_sow '
                      'east_mps north_mps up_mps').split()) & set(fields)
        group = []
        previous_sample = previous_processed = -1
        ordinal = 0
        for r in reader:
            where = f'{path}:{reader.line_num}'
            require(None not in r and None not in r.values(),f'{where}: ragged CSV')
            sample = index(r['sample'],'sample')
            if 'processed_samples' in r:
                processed = index(r['processed_samples'],'processed_samples')
                require(processed>=sample and processed>=previous_processed,f'{where}: processed_samples')
                previous_processed = processed
            for k,v in r.items():
                if v and k not in ('status','signal','prns','used','cm_locked','cl_locked','ephemeris'):
                    number(v)
            if sample!=previous_sample:
                require(sample>previous_sample,f'{where}: decreasing sample')
                if group:
                    yield rune,ordinal,group
                ordinal += 1
                previous_sample = sample
                group = []
                prns = set()
            else:
                require(rune,f'{where}: duplicate core sample {sample}')
                for k in common:
                    require(r[k]==group[0][k],f'{where}: inconsistent Rune {k} at sample {sample}')
            if 'epoch' in r:
                require(index(r['epoch'],'epoch')==ordinal,f'{where}: missing or unordered epoch {ordinal}')
            if rune:
                require(r['signal']=='GPS-L2C',f'{where}: expected GPS-L2C')
                if r['prn']:
                    prn = index(r['prn'],'prn')
                    require(1<=prn<=63 and prn not in prns and None not in prns,f'{where}: duplicate or invalid PRN')
                else:
                    require(not group and r['status']!='fix',f'{where}: missing PRN')
                    prn = None  # Rune emits one placeholder for a channel-free epoch.
                prns.add(prn)
            group.append(r)
        require(group,f'{path}: empty epochs CSV')
        yield rune,ordinal,group


def truth_epochs(path,truth):
    rows = []
    previous = None
    source_rows = 0
    for rune,ordinal,group in epoch_groups(path):
        r = group[0]
        source_rows += len(group)
        label = f'{path}: epoch {ordinal}, sample {r["sample"]}'
        fix = r['status']=='fix'
        require(r['status'] in ('tracking','cnav','insufficient','rejected','fix'),f'{label}: invalid status')
        require(all(bool(r[k])==fix for k in TRUTH_FIELDS),f'{label}: incomplete fix or unexpected solution')
        if rune and 'used' in r:
            require(all(g['used'] in ('true','false') if g['prn'] else not g['used'] for g in group),
                    f'{label}: invalid used flag')
            used = sum(g['used']=='true' for g in group)
            require(fix or used==0,f'{label}: used without fix')
            if fix and 'n_sats' in r:
                require(index(r['n_sats'],'n_sats')==used,f'{label}: used count mismatch')
        row = dict(epoch=ordinal,sample=int(r['sample']),epoch_status=r['status'],status='no_fix',velocity_status='no_fix',
                   **{k:r[k] for k in TRUTH_FIELDS})
        if fix:
            t = gps_time(r['gps_week'],r['gps_sow'])
            require(previous is None or t>previous,f'{label}: duplicate or decreasing fix time')
            previous = t
            row.update(compare_truth(r,truth))
        else:
            require(velocity(r) is None,f'{label}: velocity without fix')
        rows.append(row)
    valid = [r for r in rows if r['status'] in ('exact','interpolated')]
    fixes = sum(r['epoch_status']=='fix' for r in rows)
    matched = len(valid)
    coverage = dict(source_rows=source_rows,total_epochs=len(rows),usable_fixes=fixes,matched=matched,
                    fraction_of_epochs=matched/len(rows),fraction_of_fixes=matched/fixes if fixes else None,
                    reasons=dict(Counter(r['status'] for r in rows)),
                    missing_intervals=missing_intervals(rows,'status'),
                    epoch_statuses=dict(Counter(r['epoch_status'] for r in rows)))
    errors = error_metrics(valid,'error_')
    status = ('no_fixes' if not fixes else 'no_overlap' if not matched else
              'full' if matched==fixes else 'partial')
    return rows,dict(status=status,format='Rune GPS-L2C' if rune else 'gnss-core',coverage=coverage,
                     errors=errors,velocity=velocity_report(rows))


def truth_only(args,truth):
    rows,report = truth_epochs(args.epochs,truth)
    report.update(truth_rows=len(truth.times),max_gap_s=args.max_gap_s,
                   method='GPS time only. Linear ECEF interpolation without extrapolation. ENU at truth, solution minus truth. Status covers position fixes. Velocity requires measured components at both endpoints.')
    # Keep --truth-only usable under python -I without the project modules.
    report['inputs'] = {}
    for path in (args.epochs,args.truth):
        with path.open('rb') as f:
            report['inputs'][str(path)] = hashlib.file_digest(f,'sha256').hexdigest()
    fields = ['epoch','sample','epoch_status','status',*TRUTH_FIELDS,'gap_s','truth_x_m','truth_y_m','truth_z_m',
              *('error_'+k+'_m' for k in COMPONENTS),'velocity_status',*VELOCITY_FIELDS,
              *('truth_'+k for k in VELOCITY_FIELDS),*('velocity_error_'+k+'_mps' for k in COMPONENTS)]
    args.out.mkdir(parents=True,exist_ok=False)
    with (args.out/'truth.csv').open('x',newline='') as f:
        writer = csv.DictWriter(f,fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)
    with (args.out/'summary.json').open('x') as f:
        json.dump(report,f,indent=2,allow_nan=False)
    print(args.out/'summary.json',report['status'],report['coverage'])
    require(report['coverage']['matched']>0,report['status'])
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--truth-only',action='store_true',help='evaluate arbitrary core or Rune epochs against --truth')
    parser.add_argument('--run',type=Path,help='directory with epochs-4.csv, obs-4.csv and compare/')
    parser.add_argument('--epochs',type=Path,help='override run epochs CSV')
    parser.add_argument('--observations',type=Path,help='override run observations CSV')
    parser.add_argument('--compare',type=Path,help='override run comparison directory')
    parser.add_argument('--baseline',type=Path,help='optional earlier run with the same layout')
    parser.add_argument('--reference',type=Path)
    parser.add_argument('--out',type=Path,required=True,help='new output directory')
    parser.add_argument('--truth',type=Path,help='independent GPS-time ECEF trajectory')
    parser.add_argument('--max-gap-s',type=float,default=1.,help='maximum enclosing truth interval, default 1 s')
    args = parser.parse_args(argv)
    try:
        require(number(args.max_gap_s)>0,'max-gap-s must be positive')
        if args.truth_only:
            require(args.epochs and args.truth,'--truth-only requires --epochs and --truth')
            require(not any((args.run,args.reference,args.observations,args.compare,args.baseline)),
                    '--truth-only cannot be combined with LabSat comparison options')
            require(args.epochs.resolve()!=args.truth.resolve(),'epochs and truth must be separate files')
            return truth_only(args,Truth(args.truth,args.max_gap_s))
        import s4_reference_compare as check
        from qa_common import fresh_directory
        from s4_reference import BASE, FS
        from s4_reference_pvt import channels
        args.run = args.run or BASE.parent/'final'
        args.reference = args.reference or BASE
        truth = Truth(args.truth,args.max_gap_s) if args.truth else None
        args.out = fresh_directory(args.out)
        bank = channels(args.reference)
        require(tuple(bank)==SV,'unexpected reference constellation')
        origin = math.ceil(np.median([e['block0_sv_s']-s[0]/FS for e,s in bank.values()]))
        cache = {}

        def iq(t):
            if t not in cache:
                cache[t] = iq_epoch(bank,origin,t)
            return cache[t]

        summary = dict(methods={
            'scope':'Fixed full LabSat arc, eight used PRNs. Interior uses bracketed IQ, tail uses short IQ extrapolation only.',
            'vectors':'ECEF and IQ-local ENU meters. total = (program-WLS) + (WLS-OLS) + (OLS-IQ). Norms do not add. input_model includes measurements, propagation and solver differences.',
            'signals':'Code differences remove the eight-SV mean. Weight is inverse variance. IQ leave-one-out predicts raw code using the other seven and IQ atmosphere; export comparison aligns tags using only the other seven.',
            'cross_validation':'wls/ols_loo_iq_m = held-out IQ raw code minus prediction from seven CSV codes. CSV atmosphere and weights held fixed, IQ atmosphere on held-out SV. Conditional diagnostic, not fully retrained or independent ground truth.',
            'changes':'Centered per interval: delta pseudorange minus trapezoidal integral of -c/f*doppler, using sample time. First fix has no predecessor. Tail interval ends at EOF.',
            'paired':'After minus before per sample/SV. Truth paired only on intersecting coverage. Absolute raw codes may use different local clock origins.',
            'truth':'Only supplied external truth, ECEF linear interpolation at solution GPS time, no extrapolation. ENU at truth. Error = program minus truth. Internal differences are not absolute accuracy.',
            'statistics':'Unweighted across rows. p95 signed, p95_abs of magnitudes, NumPy linear percentiles.'},
            truth_input=dict(path=str(args.truth),sha256=check.digest(args.truth),max_gap_s=args.max_gap_s) if truth else 'unavailable')
        paths = (args.epochs or args.run/'epochs-4.csv',args.observations or args.run/'obs-4.csv',args.compare or args.run/'compare')
        summary['run'],after = evaluate(paths,args.out/'run',args.reference,bank,iq,truth)
        if args.baseline:
            paths = tuple(args.baseline/name for name in ('epochs-4.csv','obs-4.csv','compare'))
            summary['baseline'],before = evaluate(paths,args.out/'baseline',args.reference,bank,iq,truth)
            summary['paired'] = paired(before,after,args.out/'paired')
        with (args.out/'summary.json').open('x') as f:
            json.dump(summary,f,indent=2,allow_nan=False)
        for key in ('run','baseline'):
            if key in summary:
                r = summary[key]
                print(key,'interior',r['vectors']['interior']['rows'],'tail',r['vectors']['tail']['rows'],
                      'truth',r['truth']['status'],r['truth'].get('all',{}).get('coverage',''))
                require(r['truth']['status']!='no_overlap',f'{key}: no usable truth samples')
        print(args.out/'summary.json')
        return 0
    except (OSError,ValueError,TypeError,KeyError,IndexError,ArithmeticError,StopIteration,csv.Error,np.linalg.LinAlgError) as exc:
        print('FAIL:',exc,file=sys.stderr)
        return 1


if __name__=='__main__':
    sys.exit(main())
