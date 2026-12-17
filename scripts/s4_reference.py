"""S4 offline LabSat L2C evidence. Only S1 CM PCPS peaks seed the channels."""
import argparse
import csv
import hashlib
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from s1_cnav import check, crc
from s1_signals import reference

BASE = Path('target/rc070/round4/reference')
IQ = Path('data/labsat4/File_L2C.dat')
SEEDS = Path('target/rc070/signals/CM_pcps.csv')
FS, N, RF = 10230000, 204600, 1227600000
HEADER = 'block sample fractional_sample doppler_hz prompt_ratio coherence polarity_change phase_error_rad'
FRAME = 'block sample skip invert path_cost prn type next_tow_s alert crc_remainder bits'


def field(bits, start, width, signed=False):
    part = bits[start-1:start-1+width]
    if len(part) != width:
        raise ValueError('short field')
    return int(part,2) - ((1 << width) if signed and part[0]=='1' else 0)


def track(task):
    out, seed, chips = task
    prn = int(seed['prn'])
    raw = np.memmap(IQ, dtype='i1', mode='r').reshape(-1,2)
    prediction, freq = float(seed['delay_samples']), float(seed['hz'])
    phase, prev, last = 0., None, None
    times = np.arange(-5, N-5)/FS
    rows = []
    # 20 raw samples per CM/CL pair. Collapse the 10230 pairs first, then
    # sum ten adjacent columns per CM tap. CL slots never enter the replica.
    chips = chips.astype('f').reshape(2,-1)
    for j in range(len(raw)//N):
        origin = round(prediction)
        if origin+N > len(raw):
            break
        x = raw[origin-5:origin+N-5].astype('f').view('F').ravel()
        carrier = round(freq)
        if carrier != last:
            mixer = np.exp(-2j*np.pi*carrier*times).astype('F')
            last = carrier
        columns = np.einsum('ijk,ij->ik',(x*mixer).reshape(2,-1,20),chips)
        partial = np.pad(columns.cumsum(axis=1),((0,0),(1,0)))
        halves = partial[:,10:]-partial[:,:-10]
        amplitudes = abs(halves.sum(axis=0))
        k = int(amplitudes.argmax())
        frac = 0.
        if 0 < k < 10:
            a,b,c = amplitudes[k-1:k+2].astype(float)
            if 2*b > a+c:
                frac = .5*(c-a)/(2*b-a-c)
        sample = origin+k-5
        left,right = halves[:,k]
        residual = float(np.angle(right*left.conjugate()))/(2*np.pi*.01)
        prompt = (left+right)*np.exp(-2j*np.pi*phase)
        ratio = abs(prompt)**2/(float(np.mean(abs(x)**2))*(N//2))
        angle = np.angle(prompt*prev.conjugate()) if prev is not None else 0.
        rows.append([j,sample,sample+frac,carrier+residual,ratio,
                     abs(prompt)/(abs(left)+abs(right)),int(np.cos(angle)<0),
                     (angle+np.pi/2)%np.pi-np.pi/2])
        prev = prompt
        gain = 1. if not j else .10
        freq += gain*(carrier+residual-freq)
        prediction += .25*(sample+frac-prediction)+N*(1-freq/RF)
        phase = (phase+carrier*(round(prediction)-origin)/FS)%1
    with (out/f'G{prn:02}_track.csv').open('x') as f:
        w = csv.writer(f); w.writerow(HEADER.split()); w.writerows(rows)
    frames = list(check([dict(sample=r[1],polarity_change=r[6]) for r in rows]))
    with (out/f'G{prn:02}_frames.csv').open('x') as f:
        w = csv.writer(f); w.writerow(FRAME.split()); w.writerows(frames)
    print('G%02d'%prn, len(rows), 'epochs',len(frames),'frames',
          [(r[5],r[6],r[7],int(r[4])) for r in frames],flush=True)


def read_csv(path):
    with path.open() as f:
        return list(csv.DictReader(f))


def load_frames(path):
    frames = []
    for row in read_csv(path):
        bits = row.pop('bits')
        r = {key:int(v) for key,v in row.items()}
        r['bits'] = bits
        if (len(bits)!=300 or crc(bits) or field(bits,1,8)!=139 or
            field(bits,9,6)!=r['prn'] or field(bits,15,6)!=r['type'] or
            field(bits,21,17)*6!=r['next_tow_s'] or field(bits,38,1)!=r['alert']):
            raise ValueError(path)
        frames.append(r)
    return frames


def issues(frames):
    """Emit coherent issues in reception order. Require MT30 for L2C ISC/TGD."""
    latest = {}
    for r in frames:
        if r['alert']:
            latest.clear(); continue
        mt = r['type']
        if mt not in (10,11,30):
            continue
        latest[mt] = r
        if len(latest)<3:
            continue
        a,b,c = (latest[t]['bits'] for t in (10,11,30))
        if (not field(a,53,1) and field(a,71,11)==field(b,39,11)==field(c,61,11)
                and field(a,55,11)==field(c,39,11) and field(a,66,5,True)!=-16
                and field(c,50,5,True)!=-16 and all(field(c,i,13,True)!=-4096 for i in (128,154))):
            yield r['block']+600,latest.copy()


def availability(out):
    channels = {}
    for path in sorted(out.glob('G??_frames.csv')):
        prn = int(path.name[1:3])
        frames = load_frames(path)
        rows = read_csv(out/f'G{prn:02}_track.csv')
        valid = all(r['prn']==prn and not r['alert'] for r in frames)
        continuous = all(b['block']-a['block']==600 and b['next_tow_s']-a['next_tow_s']==12
                         for a,b in zip(frames,frames[1:]))
        first = next(issues(frames),None) if valid and continuous else None
        ready = None
        if first and first[0]<len(rows):
            ready = int(rows[first[0]]['sample'])
        channels[f'G{prn:02}'] = dict(epochs=len(rows), first_sample=int(rows[0]['sample']),
            last_sample=int(rows[-1]['sample']), min_prompt_ratio=min(float(x['prompt_ratio']) for x in rows),
            crc_frames=len(frames),header_ok=valid,continuous=continuous,
            path_cost=frames[0]['path_cost'] if frames else None,
            message_types=[r['type'] for r in frames],next_tow_s=[r['next_tow_s'] for r in frames],
            ready_sample=ready,ready_s=ready/FS if ready else None,
            first_issue_blocks={k:r['block'] for k,r in first[1].items()} if first else {})
    starts = sorted(c['ready_sample'] for c in channels.values() if c['ready_sample'])
    with IQ.open('rb') as data:
        digest = hashlib.file_digest(data,'sha256').hexdigest()
    meta = dict(input=str(IQ),sha256=digest,
        sample_rate_hz=FS,signals=channels,usable_count=len(starts),
        first_four_s=starts[3]/FS if len(starts)>=4 else None,
        common_start_s=max(starts)/FS if starts else None,
        common_end_s=min(c['last_sample'] for c in channels.values())/FS,
        fields={'sample':'zero-based complex IQ index of CM symbol start; fractional_sample by parabolic amplitude interpolation',
        'block':'zero-based 20 ms symbol index per channel', 'bits':'300 decoded MSB-first bits including CRC-24Q',
        'next_tow_s':'SV time of following message in GPS week, seconds',
        'skip/invert/path_cost':'continuous Viterbi pairing, polarity and total Hamming metric over entire channel',
        'ready_sample':'first symbol after complete healthy MT10+11+30 with matching toe/toc/top and available group delays; offline, excludes traceback latency',
        'common_start_s':'latest ready time among usable channels, file-relative, not GPS time'})
    with (out/'availability.json').open('x') as f:
        json.dump(meta,f,indent=2)
    print('usable',len(starts),meta['common_start_s'],flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--out',type=Path,default=BASE)
    args = parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    seeds = read_csv(SEEDS)
    selected = [r for r in seeds if r['start_s']=='0' and
                sum(x['prn']==r['prn'] and x['pass']=='1' for x in seeds)==3]
    codes = reference(False)[:,::2]
    with ProcessPoolExecutor(4) as pool:
        list(pool.map(track,[(args.out,r,codes[int(r['prn'])-1]) for r in selected]))
    availability(args.out)
