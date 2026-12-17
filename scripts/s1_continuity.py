"""Follow PRN 28 from the first PCPS only. One row per complete nominal 20 ms."""
import csv
import numpy as np
from s1_signals import NH, ROOT, Search


def follow(s, writer):
    with (ROOT/f'{s.label}_pcps.csv').open() as f:
        seed = next(csv.DictReader(f))
    assert seed['prn'] == '28' and seed['pass'] == '1'
    q = s.q
    epochs = 20 if q else 1
    size = epochs*s.n
    total = s.file.stat().st_size//2
    code = s.codes[27]
    prediction = float(seed['delay_samples'])
    freq = float(seed['hz'])
    width = 2 if q else 5
    offsets = np.arange(-width, width+1)
    nh_bank = NH[(np.arange(20)[:,None]+np.arange(20))%20]
    previous = None
    phase = 0.
    # Frequency rounded to Hz only for mixing; maintain absolute phase across blocks.
    mixer_hz = None
    block = 0
    while True:
        start = round(prediction)
        if start+size+width > total:
            break
        carrier = round(freq)
        if carrier != mixer_hz:
            mixer = np.exp(-2j*np.pi*carrier*np.arange(-width, size+width)/s.fs).astype('F')
            mixer_hz = carrier
        iq = s.read(start-width, size+2*width)
        # Move the local integration window with the code. Incoherent lag selection.
        z = iq*mixer
        def correlate(j):
            v = z[j:j+size].reshape(epochs, s.n)
            return np.einsum('ij,j->i', v, code)
        taps = np.array([correlate(j) for j in range(2*width+1)])
        power = np.sum(abs(taps)**2, axis=1)
        peak = power.argmax()
        delta = offsets[peak]
        sample = start+delta
        prompt = taps[peak]*np.exp(-2j*np.pi*phase)
        ratio = power[peak]/(np.mean(abs(iq)**2)*np.sum(code**2)*epochs)
        if q:
            # Differential phase squared removes unknown NH signs (±250 Hz).
            diff = prompt[1:]*prompt[:-1].conj()
            residual = np.angle(np.sum(diff**2))/(4*np.pi*.001)
            aligned = prompt*np.exp(-2j*np.pi*residual*np.arange(20)*.001)
            matches = nh_bank@aligned
            index = np.argmax(abs(matches))
            coherence = abs(matches[index])/np.sum(abs(aligned))
            margin = abs(matches[index])/np.partition(abs(matches), -2)[-2]
            symbol = matches[index]
        else:
            pieces = (z[peak:peak+size]*code).reshape(2,-1).sum(axis=1)
            residual = np.angle(pieces[1]*pieces[0].conj())/(2*np.pi*.01)
            coherence = abs(pieces.sum())/np.sum(abs(pieces))
            index = margin = ''
            symbol = prompt[0]
        # Transport phase from the mixing origin to the following origin.
        est = carrier+residual
        error = flip = ''
        if previous is not None:
            angle = np.angle(symbol*previous.conjugate())
            flip = int(np.cos(angle)<0)
            error = np.degrees(angle if q else np.angle(np.exp(2j*angle))/2)
        previous = symbol
        writer.writerow([block, sample, sample-block*size, delta, carrier, est, ratio,
                         coherence, index, margin, flip, error])
        # Update next center using a smoothed code correction and carrier aiding.
        freq = est if not block else .8*freq+.2*est
        prediction += .35*(sample-prediction)+size*(1-freq/(1176450000 if q else 1227600000))
        phase = (phase+carrier*(round(prediction)-start)/s.fs)%1
        block += 1


if __name__ == '__main__':
    for q in (False, True):
        s = Search(q)
        with (ROOT/f'{s.label}_28.csv').open('x') as f:
            w = csv.writer(f)
            w.writerow('block sample lag_samples correction_samples mixer_hz estimate_hz prompt_ratio coherence nh_index nh_margin polarity_change phase_error_deg'.split())
            follow(s, w)
