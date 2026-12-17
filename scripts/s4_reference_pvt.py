"""GPS CM only. Decode IS-GPS-200N CNAV and solve independent snapshot positions."""
import argparse
import csv
import json
from math import atan2, sin, cos, hypot, sqrt, pi, ceil, degrees, radians
from pathlib import Path

import numpy as np
from s4_reference import BASE, FS, N, field, issues, load_frames, read_csv

C, MU, WE = 299792458., 3.986005e14, 7.2921151467e-5
PI = 3.1415926535898

# Fig. 30-1..3, Tables 30-I, III, IV. (message, first bit, width, LSB,
# signed). Convert semicircles to radians here, harmonic terms already in SI.
FIELDS = {
    'week': (10,39,13,1,False), 'l2_bad': (10,53,1,1,False),
    'top_s': (10,55,11,300,False), 'ura_ed': (10,66,5,1,True),
    'toe_s': (10,71,11,300,False), 'delta_a_m': (10,82,26,2**-9,True),
    'a_dot_mps': (10,108,25,2**-21,True), 'dn': (10,133,17,PI*2**-44,True),
    'dn_dot': (10,150,23,PI*2**-57,True), 'm0': (10,173,33,PI*2**-32,True),
    'e': (10,206,33,2**-34,False), 'omega': (10,239,33,PI*2**-32,True),
    'toe11_s': (11,39,11,300,False), 'node': (11,50,33,PI*2**-32,True),
    'i0': (11,83,33,PI*2**-32,True), 'delta_node_rate': (11,116,17,PI*2**-44,True),
    'idot': (11,133,15,PI*2**-44,True), 'cis': (11,148,16,2**-30,True),
    'cic': (11,164,16,2**-30,True), 'crs_m': (11,180,24,2**-8,True),
    'crc_m': (11,204,24,2**-8,True), 'cus': (11,228,21,2**-30,True),
    'cuc': (11,249,21,2**-30,True), 'top30_s': (30,39,11,300,False),
    'ura_ned0': (30,50,5,1,True), 'toc_s': (30,61,11,300,False),
    'af0_s': (30,72,26,2**-35,True), 'af1': (30,98,20,2**-48,True),
    'af2': (30,118,10,2**-60,True), 'tgd_s': (30,128,13,2**-35,True),
    'isc_l2c_s': (30,154,13,2**-35,True), 'wnop8': (30,257,8,1,False),
}


def decode(frames):
    eph = {name: field(frames[mt]['bits'], pos, width, signed)*scale
           for name,(mt,pos,width,scale,signed) in FIELDS.items()}
    eph['a0_m'] = 26559710 + eph['delta_a_m']
    eph['node_rate'] = -2.6e-9*PI + eph['delta_node_rate']
    eph['iono'] = [field(frames[30]['bits'],193+8*i,8,True)*2**s
                   for i,s in enumerate([-30,-27,-24,-24,11,14,16,16])]
    if not (0 <= eph['e'] < .03 and eph['toe_s']==eph['toe11_s']==eph['toc_s']
            and eph['top_s']==eph['top30_s'] and not eph['l2_bad']):
        raise ValueError('inconsistent CEI')
    return eph


def wrap(dt):
    return (dt+302400)%604800-302400


def orbit(e, tx):
    """Table 30-II. ECEF SV antenna coordinates in the transmit-time frame."""
    t = wrap(tx-e['toe_s'])
    a = e['a0_m']+t*e['a_dot_mps']
    m = e['m0']+t*(sqrt(MU/e['a0_m']**3)+e['dn']+.5*t*e['dn_dot'])
    E, ecc = m, e['e']
    for _ in range(5):
        E += (m-E+ecc*sin(E))/(1-ecc*cos(E))
    phi = atan2(sqrt(1-ecc**2)*sin(E),cos(E)-ecc)+e['omega']
    s,c = sin(2*phi),cos(2*phi)
    u = phi+e['cus']*s+e['cuc']*c
    r = a*(1-ecc*cos(E))+e['crs_m']*s+e['crc_m']*c
    inc = e['i0']+t*e['idot']+e['cis']*s+e['cic']*c
    node = e['node']+(e['node_rate']-WE)*t-WE*e['toe_s']
    x,y = r*cos(u),r*sin(u)
    xyz = np.array([x*cos(node)-y*cos(inc)*sin(node),
                    x*sin(node)+y*cos(inc)*cos(node),y*sin(inc)])
    return xyz, -4.442807633e-10*ecc*sqrt(a)*sin(E)


def satellite(e, sv):
    # §20.3.3.3.3.1 and §30.3.3.3.1.1.1. Effective L2C code clock.
    clock = 0.
    for _ in range(4):
        tx = sv-clock
        xyz,rel = orbit(e,tx)
        t = wrap(tx-e['toc_s'])
        poly = e['af0_s']+t*(e['af1']+t*e['af2'])
        clock = poly+rel-e['tgd_s']+e['isc_l2c_s']
    return xyz,tx,clock,poly,rel


def geodetic(xyz):
    x,y,z = xyz
    p = hypot(x,y)
    lat = atan2(z,p)
    e2 = 6.6943799901413165e-3
    for _ in range(8):
        n = 6378137./sqrt(1-e2*sin(lat)**2)
        lat = atan2(z+n*e2*sin(lat),p)
    return lat,atan2(y,x),p/cos(lat)-n


def enu(lat,lon):
    return np.array([[-sin(lon),cos(lon),0],
                     [-sin(lat)*cos(lon),-sin(lat)*sin(lon),cos(lat)],
                     [cos(lat)*cos(lon),cos(lat)*sin(lon),sin(lat)]])


def delays(receiver,los,tow,iono):
    lat,lon,h = geodetic(receiver)
    east,north,up = enu(lat,lon)@los
    az,el = atan2(east,north)%(2*pi),atan2(up,hypot(east,north))
    # Fig 20-4, parameters from MT30 only. Frequency scaling from reference
    # frequency to L2C involves no measurements from any other band.
    elev = max(el,radians(1))/pi
    psi = .0137/(elev+.11)-.022
    phi = max(-.416,min(.416,lat/pi+psi*cos(az)))
    lam = lon/pi+psi*sin(az)/cos(pi*phi)
    geomag = phi+.064*cos(pi*(lam-1.617))
    amp = max(0.,sum(iono[k]*geomag**k for k in range(4)))
    period = max(72000.,sum(iono[k+4]*geomag**k for k in range(4)))
    phase = 2*pi*(((43200*lam+tow)%86400)-50400)/period
    extra = amp*(1-phase**2/2+phase**4/24) if abs(phase)<1.57 else 0.
    ion = C*(77/60)**2*(1+16*(.53-elev)**3)*(5e-9+extra)
    # Separate empirical neutral-atmosphere sensitivity, no measured weather.
    trop = 2.43*np.exp(-max(-500,min(10000,h))/8500)/sqrt(sin(pi*elev)**2+.002)
    return degrees(az),degrees(el),ion,trop


def solve(obs,atm=False):
    """Unweighted code-only LS. Cold start every epoch at geocenter, clock zero."""
    state = np.zeros(4)
    xyz = np.array([r['xyz'] for r in obs])
    corrected = np.array([r['raw_m']+C*r['clock_s'] for r in obs])
    for iteration in range(20):
        # Transit time from geometric distance, independent of arbitrary clock origin.
        pos = xyz.copy()
        for _ in range(3):
            angle = WE*np.linalg.norm(pos-state[:3],axis=1)/C
            co,si = np.cos(angle),np.sin(angle)
            pos[:,0] = co*xyz[:,0]+si*xyz[:,1]
            pos[:,1] = co*xyz[:,1]-si*xyz[:,0]
        ranges = np.linalg.norm(pos-state[:3],axis=1)
        los = (pos-state[:3])/ranges[:,None]
        G = np.column_stack((-los,np.ones(len(obs))))
        residual = corrected-ranges-state[3]
        if iteration>=4:
            metadata = np.array([delays(state[:3],v,r['tag_s']-state[3]/C,r['iono'])
                                 for v,r in zip(los,obs)])
            if atm:
                residual -= metadata[:,2:].sum(axis=1)
        delta,_,rank,_ = np.linalg.lstsq(G,residual,rcond=None)
        if rank!=4:
            raise ValueError('rank deficient')
        state += delta
        if iteration>=5 and np.linalg.norm(delta)<1e-5:
            break
    else:
        raise ArithmeticError('position failed to converge')
    lat,lon,h = geodetic(state[:3])
    covariance = np.linalg.inv(G.T@G)
    local = enu(lat,lon)@covariance[:3,:3]@enu(lat,lon).T
    result = dict(x_m=state[0],y_m=state[1],z_m=state[2],bias_m=state[3],
                  gps_rx_tow_s=obs[0]['tag_s']-state[3]/C,lat_deg=degrees(lat),lon_deg=degrees(lon),
                  ellipsoid_h_m=h,rms_m=np.sqrt(np.mean(residual**2)),max_abs_m=max(abs(residual)),
                  pdop=np.sqrt(local.trace()),hdop=np.sqrt(local[0,0]+local[1,1]),vdop=np.sqrt(local[2,2]))
    return result,residual,metadata,pos,ranges


def write_csv(path,rows):
    with path.open('x') as f:
        w = csv.DictWriter(f,fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)


def channels(folder):
    bank = {}
    for file in sorted(folder.glob('G??_frames.csv')):
        name = file.name[:3]
        frames = load_frames(file)
        track = read_csv(folder/f'{name}_track.csv')
        first = frames[0]
        anchor = first['next_tow_s']-12-first['block']*.02
        for i,r in enumerate(frames):
            if (r['prn']!=int(name[1:]) or r['alert'] or r['block']!=first['block']+600*i or
                    r['next_tow_s']!=first['next_tow_s']+12*i or int(track[r['block']]['sample'])!=r['sample']):
                raise ValueError(f'{name} invalid time mapping')
        block,group = next(issues(frames))
        e = decode(group)
        # This short recording has one issue per SV. Refuse to extrapolate over changes.
        for r in frames:
            if r['type'] in group and r['bits'][38:276]!=group[r['type']]['bits'][38:276]:
                raise ValueError('CEI change')
            if 30<=r['type']<=37 and r['bits'][38:127]!=group[30]['bits'][38:127]:
                raise ValueError('clock change')
        samples = np.array([float(r['fractional_sample']) for r in track])
        if not np.all(np.diff(samples)>0) or any(i!=int(r['block']) for i,r in enumerate(track)):
            raise ValueError('non-contiguous tracking')
        e.update(block0_sv_s=anchor,ready_sample=int(track[block]['sample']))
        bank[name] = e,samples
    if len(bank)!=8 or len({e['week'] for e,_ in bank.values()})!=1:
        raise ValueError('expected eight channels in the same GPS week')
    return bank


def observe(bank,t,origin,method):
    out = []
    for name,(e,samples) in bank.items():
        i = np.searchsorted(samples,t)-1
        if i<0 or i+1>=len(samples) or t<e['ready_sample']:
            raise ValueError('no common observation')
        # Map receiver sample to SV time by interpolating code origins. A short
        # linear fit to the lag rejects single-symbol jitter without using PVT.
        if method=='fit':
            ids = np.arange(max(0,i-24),min(len(samples),i+26))
            slope,intercept = np.polyfit(ids-i,samples[ids]-ids*N,1)
            offset = (t-i*N-intercept)/(N+slope)
        else:
            a,b = samples[i:i+2]
            if method=='integer':
                a,b = round(a),round(b)
            offset = (t-a)/(b-a)
        sv = e['block0_sv_s']+.02*(i+offset)
        xyz,tx,clock,poly,rel = satellite(e,sv)
        tag = origin+t/FS
        out.append(dict(sv=name,sample=t,tag_s=tag,block=int(i),block_fraction=offset,
                        sv_tow_s=sv,tx_tow_s=tx,clock_s=clock,polynomial_s=poly,relativity_s=rel,
                        group_s=e['isc_l2c_s']-e['tgd_s'],raw_m=(tag-sv)*C,xyz=xyz,iono=e['iono']))
    return out


def run(folder,out):
    bank = channels(folder)
    out.mkdir(parents=True,exist_ok=True)
    with (out/'ephemeris.json').open('x') as f:
        json.dump(dict(fields_mt_start_width_lsb_signed=FIELDS,sv={k:e for k,(e,_) in bank.items()}),f,indent=2)
    # Receiver tag zero is arbitrary. Round up median decoded TX time at file start.
    origin = ceil(np.median([e['block0_sv_s']-s[0]/FS for e,s in bank.values()]))
    start = ceil(max(e['ready_sample'] for e,_ in bank.values())/FS)
    stop = int(min(s[-1] for _,s in bank.values())/FS)
    fixes,observations = [],[]
    for second in range(start,stop+1):
        for method in ('integer','fractional','fit'):
            obs = observe(bank,second*FS,origin,method)
            for atm in [False,True]:
                fix,res,meta,pos,ranges = solve(obs,atm)
                fixes.append(dict(file_s=second,method=method,atmosphere=int(atm),**fix))
                for r,v,m,s,rho in zip(obs,res,meta,pos,ranges):
                    row = {k:x for k,x in r.items() if k not in ('xyz','iono')}
                    observations.append(dict(file_s=second,method=method,atmosphere=int(atm),**row,
                        tx_x_m=r['xyz'][0],tx_y_m=r['xyz'][1],tx_z_m=r['xyz'][2],
                        rotated_x_m=s[0],rotated_y_m=s[1],rotated_z_m=s[2],
                        geometric_m=rho,az_deg=m[0],el_deg=m[1],iono_m=m[2],tropo_m=m[3],residual_m=v))
    write_csv(out/'positions.csv',fixes)
    write_csv(out/'observations.csv',observations)
    summary = dict(tag_origin_s=origin,first_file_s=start,last_file_s=stop,epochs=stop-start+1,models={})
    for method in ('integer','fractional','fit'):
        for atm in (0,1):
            selected = [r for r in fixes if r['method']==method and r['atmosphere']==atm]
            xyz = np.array([[r[k] for k in ['x_m','y_m','z_m']] for r in selected])
            center = np.median(xyz,axis=0)
            lat,lon,h = geodetic(center)
            offsets = (xyz-center)@enu(lat,lon).T
            item = dict(ecef_m=center.tolist(),lla=[degrees(lat),degrees(lon),h],
                        median_residual_rms_m=np.median([r['rms_m'] for r in selected]),
                        p95_horizontal_scatter_m=np.percentile(np.linalg.norm(offsets[:,:2],axis=1),95),
                        p95_vertical_scatter_m=np.percentile(abs(offsets[:,2]),95),
                        pdop_median=np.median([r['pdop'] for r in selected]))
            summary['models'][method+str(atm)] = item
            print(method,atm,item)
    with (out/'solution.json').open('x') as f:
        json.dump(summary,f,indent=2)


if __name__=='__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--input',type=Path,default=BASE)
    parser.add_argument('--out',type=Path)
    args = parser.parse_args()
    run(args.input,args.out or args.input)
