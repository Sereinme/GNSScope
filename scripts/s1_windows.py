"""Check independent 200 ms after each scan without reseeding from later windows."""
import csv
import numpy as np
from s1_signals import ROOT, NH, Search


def verify(s, row):
    q = s.q
    hz = float(row['hz'])
    lag = int(float(row['delay_samples']))
    t = int(row['start_s'])
    code = s.codes[int(row['prn'])-1]
    # Start 60 ms later, past both acquisition dwells. Project from the scan peak.
    dt = s.n/s.fs
    times = .060+np.arange(200 if q else 10)*dt
    sample = t*s.fs+lag+np.rint(times*s.fs*(1-hz/(1176450000 if q else 1227600000))).astype(int)
    mixer = np.exp(-2j*np.pi*hz*np.arange(s.n)/s.fs).astype('F')*code
    iq = s.read(sample[0], sample[-1]+s.n-sample[0])
    gain = np.mean(abs(iq)**2)*np.sum(code**2)
    values = []
    for start in sample-sample[0]:
        wiped = iq[start:start+s.n]*mixer
        values.append(wiped.reshape(1 if q else 2,-1).sum(axis=1))
    v = np.array(values)
    ratio = abs(v.sum(axis=1))**2/gain
    if q:
        # Compare every NH rotation at every residual frequency, including wrap at ±500 Hz.
        bank = NH[(np.arange(20)[:,None]+np.arange(20))%20]
        # Within-epoch mixers restart at zero. Remove their elapsed phase too.
        blocks = (v.ravel()*np.exp(-2j*np.pi*hz*(sample-sample[0])/s.fs)).reshape(10,20)
        power = abs(np.fft.fft(blocks[:,None,:]*bank, n=200))**2
        scores = power.sum(axis=0)
        index, f = np.unravel_index(scores.argmax(), scores.shape)
        refined = hz+np.fft.fftfreq(200,.001)[f]
        margin = scores[index,f]/np.partition(scores.max(axis=1),-2)[-2]
        agree = (power[:,:,f].argmax(axis=1)==index).sum()
        coherence = abs(np.fft.fft(blocks*bank[index], n=200)[:,f])/abs(blocks).sum(axis=1)
    else:
        d = v[:,1]*v[:,0].conj()
        residual = np.angle(d.sum())/(2*np.pi*.01)
        refined = hz+residual
        coherence = abs(v[:,0]+v[:,1]*np.exp(-2j*np.pi*.01*residual))/abs(v).sum(axis=1)
        index = margin = agree = ''
    return [s.label,t,row['prn'],row['pass'],sample[0],sample[-1]+s.n,refined,
            np.median(ratio),np.median(coherence),index,margin,agree]


if __name__ == '__main__':
    with (ROOT/'holdout.csv').open('x') as f:
        w = csv.writer(f)
        w.writerow('signal scan_s prn scan_pass begin_sample end_exclusive hz median_prompt_ratio median_coherence nh_index nh_power_margin nh_agree_of_10'.split())
        for q in [False,True]:
            s = Search(q)
            with (ROOT/f'{s.label}_pcps.csv').open() as src:
                rows = list(csv.DictReader(src))
            candidates = {r['prn'] for r in rows if r['pass']=='1'}
            for row in rows:
                if row['prn'] in candidates:
                    w.writerow(verify(s, row))
