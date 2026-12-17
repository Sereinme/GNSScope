"""Read S4 outputs. Check frames, timing, orbit/clock and independent position closure."""
import argparse
import hashlib
import json
import platform
from pathlib import Path

import numpy as np
import scipy
from scipy.optimize import least_squares

from s4_reference import BASE, FS, IQ, N, RF, SEEDS, load_frames, read_csv
from s4_reference_pvt import C, channels, observe, solve, wrap, write_csv


def require(ok,what):
    if not ok:
        raise ValueError(what)


def divisible(value):
    while value.bit_length()>24:
        value ^= 0x1864cfb << (value.bit_length()-25)
    return value==0


def check(folder):
    availability = json.loads((folder/'availability.json').read_text())
    summary = json.loads((folder/'solution.json').read_text())
    hashes = {}
    for path in [IQ,SEEDS,SEEDS.parent/'IS-GPS-200N.pdf.txt',SEEDS.parent/'pocket.py']:
        with path.open('rb') as f:
            hashes[str(path)] = hashlib.file_digest(f,'sha256').hexdigest()
    require(hashes[str(IQ)]==availability['sha256']=='bced9044874d8809a7bbc17201ce4ff15d8afbd0f4052bebbe9e6a3f0087173c','IQ')
    require(hashes[str(SEEDS)]=='5b8ba4e54b3d14a4a6ac0874e67dcf65369beeb3e04a7f896fd281d5b64ffa86','PCPS')
    bank = channels(folder)
    report = dict(input_sha256=hashes,python=platform.python_version(),numpy=np.__version__,scipy=scipy.__version__,sv={})
    for name,(e,samples) in bank.items():
        frames = load_frames(folder/f'{name}_frames.csv')
        rows = read_csv(folder/f'{name}_track.csv')
        require(len(frames)==8 and len(rows)==5482 and all(r['path_cost']==0 for r in frames),name)
        require(len({(r['skip'],r['invert']) for r in frames})==1,name+' pairing')
        for r in frames:
            word = int(r['bits'],2)
            require(divisible(word) and not any(divisible(word^(1<<i)) for i in range(300)),name+' CRC')
        require(len({r['bits'][38:127] for r in frames if 30<=r['type']<=37})==1,name+' clock')
        require(e['week']==2435 and e['wnop8']==e['week']%256 and e['top_s']<frames[0]['next_tow_s'],name+' WNop')
        require(max(abs(wrap(r['next_tow_s']-e['toe_s'])) for r in frames)<5400,name+' fit interval')
        doppler = np.array([float(r['doppler_hz']) for r in rows])
        code_m = (samples[-1]-samples[0]-(len(samples)-1)*N)*C/FS
        carrier_m = -doppler[:-1].sum()*.02*C/RF
        report['sv'][name] = dict(crc_frames=len(frames),single_bit_rejected=300*len(frames),
            code_minus_integrated_doppler_mps=(code_m-carrier_m)/(.02*(len(samples)-1)),
            max_folded_phase_rad=max(abs(float(r['phase_error_rad'])) for r in rows),
            toe_s=e['toe_s'],top_s=e['top_s'],week=e['week'],l2_bad=e['l2_bad'])

    # Solve again from exported observables only. Difference out the receiver
    # clock by centering residuals; SciPy uses numerical derivatives in 3D.
    positions = read_csv(folder/'positions.csv')
    observations = read_csv(folder/'observations.csv')
    require(len(positions)==66*6 and len(observations)==len(positions)*8,'row counts')
    differences = []
    sensitivity = []
    for j,fix in enumerate(positions):
        obs = observations[j*8:j*8+8]
        require([r['sv'] for r in obs]==list(bank) and all(
            r['file_s']==fix['file_s'] and int(r['sample'])==int(fix['file_s'])*FS
            and r['method']==fix['method'] and r['atmosphere']==fix['atmosphere'] for r in obs),'common epoch')
        receiver = np.array([float(fix[k+'_m']) for k in 'xyz'])
        xyz = np.array([[float(r[f'rotated_{k}_m']) for k in 'xyz'] for r in obs])
        corrected = np.array([float(r['raw_m'])+C*float(r['clock_s'])-int(fix['atmosphere'])*
                              (float(r['iono_m'])+float(r['tropo_m'])) for r in obs])
        def error(x):
            delta = corrected-np.linalg.norm(x-xyz,axis=1)
            return delta-delta.mean()
        # Meter-valued coordinates scaled to thousands of km to avoid small
        # finite differences with a large common range at a zero initial state.
        other = least_squares(lambda v:error(v*1e6),np.zeros(3),jac='3-point',xtol=1e-12)
        differences.append(np.linalg.norm(receiver-other.x*1e6))
        require(other.success and differences[-1]<.001,'position closure')
        if fix['method']!='fit' or fix['atmosphere']!='1':
            continue
        orig = observe(bank,int(fix['file_s'])*FS,summary['tag_origin_s'],'fit')
        for i,r in enumerate(orig):
            alt,_,_,_,_ = solve(orig[:i]+orig[i+1:],True)
            change = np.array([alt[k+'_m'] for k in 'xyz'])-receiver
            sensitivity.append(dict(file_s=fix['file_s'],omitted=r['sv'],shift_3d_m=np.linalg.norm(change),
                                    dx_m=change[0],dy_m=change[1],dz_m=change[2],seven_sv_rms_m=alt['rms_m']))
    require(len(sensitivity)==528,'leave-one-out')
    report.update(recomputed_fixes=len(differences),max_position_closure_m=max(differences),
                  leave_one_out_max_shift_m=max(r['shift_3d_m'] for r in sensitivity))
    for name in bank:
        selected = [r for r in observations if r['sv']==name and r['method']=='fit' and r['atmosphere']=='1']
        report['sv'][name].update(mean_residual_m=np.mean([float(r['residual_m']) for r in selected]),
            median_elevation_deg=np.median([float(r['el_deg']) for r in selected]),
            median_omit_shift_m=np.median([r['shift_3d_m'] for r in sensitivity if r['omitted']==name]))
    write_csv(folder/'leave_one_out.csv',sensitivity)
    with (folder/'checks.json').open('x') as f:
        json.dump(report,f,indent=2)
    print(json.dumps(report,indent=2))


if __name__=='__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--input',type=Path,default=BASE)
    check(parser.parse_args().input)
