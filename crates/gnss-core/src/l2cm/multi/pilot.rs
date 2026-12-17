use super::*;

// IS-GPS-200N Table 3-IIa, CL initial register, PRNs 1..32.
const INITIAL: [u32; 32] = [
    0o624145772,
    0o506610362,
    0o220360016,
    0o710406104,
    0o001143345,
    0o053023326,
    0o652521276,
    0o206124777,
    0o015563374,
    0o561522076,
    0o023163525,
    0o117776450,
    0o606516355,
    0o003037343,
    0o046515565,
    0o671511621,
    0o605402220,
    0o002576207,
    0o525163451,
    0o266527765,
    0o006760703,
    0o501474556,
    0o743747443,
    0o615534726,
    0o763621420,
    0o720727474,
    0o700521043,
    0o222567263,
    0o132765304,
    0o746332245,
    0o102300466,
    0o255231716,
];

#[derive(Default)]
pub(super) struct Pilot {
    code: Vec<i8>,
    next: u8,
    streak: u8,
    sign: f64,
    chips: Vec<C>,
    retry: u8,
}

fn correlate(chips: &[C], code: &[i8]) -> C {
    chips.iter().zip(code).map(|(x, &c)| *x * c as f64).sum()
}

pub(super) struct Verified {
    pub index: u8,
    pub prompt: C,
    pub edges: Edges,
    pub split_hz: f64,
}

impl Pilot {
    pub fn new(prn: u8) -> Self {
        let mut register = INITIAL[prn as usize - 1];
        let code = (0..75 * CHIPS)
            .map(|_| {
                let bit = register & 1;
                register = (register >> 1) ^ (bit * 0o445112474);
                1 - 2 * bit as i8
            })
            .collect();
        Self {
            code,
            chips: vec![C::default(); CHIPS],
            ..Self::default()
        }
    }

    // CM supplies timing and carrier only. No time-of-week or CM data bit
    // enters the competition between the 75 actual CL code segments.
    pub fn measure(
        &mut self,
        block: &Block,
        start: usize,
        hz: f64,
        phase: f64,
    ) -> Option<Verified> {
        if self.retry > 0 {
            self.retry -= 1;
            return None;
        }
        let step = TAU * hz / SAMPLE_RATE as f64;
        let mut osc = C::from_polar(1., -phase - step * SLOT as f64);
        let rot = C::from_polar(1., -step * CHIP as f64);
        let mut noise = 0.;
        let mut edges = Edges::default();
        let offset = self.next as usize * CHIPS;
        for (i, x) in self.chips.iter_mut().enumerate() {
            let j = start + i * CHIP + SLOT;
            *x = block.slot(j) * osc;
            // Only the predicted segment can pass the third confirmation.
            // Drop these taps if the independent CL decision below fails.
            if self.streak >= 2 && i > 0 && i + 1 < CHIPS {
                edges.add(
                    block,
                    j,
                    DLL_RADIUS_SAMPLES,
                    osc * self.code[offset + i] as f64,
                );
            }
            noise += x.norm_sqr();
            osc *= rot;
        }
        let mut index = self.next;
        let mut prompt = C::default();
        let mut runner_up = 0_f64;
        if self.streak < 3 {
            for (i, code) in self.code.as_chunks::<CHIPS>().0.iter().enumerate() {
                let z = correlate(&self.chips, code);
                if z.norm_sqr() > prompt.norm_sqr() {
                    runner_up = prompt.norm_sqr();
                    prompt = z;
                    index = i as u8;
                } else {
                    runner_up = runner_up.max(z.norm_sqr());
                }
            }
        } else {
            let offset = index as usize * CHIPS;
            prompt = correlate(&self.chips, &self.code[offset..offset + CHIPS]);
        }
        let sign = prompt.re.signum();
        let offset = index as usize * CHIPS;
        let first = correlate(&self.chips[..CHIPS / 2], &self.code[offset..]);
        let half_power = first.norm_sqr() + (prompt - first).norm_sqr();
        let strong = prompt.norm_sqr() > noise * if self.streak < 3 { 16. } else { 8. }
            && prompt.norm_sqr() > 2. * 0.60 * half_power
            && prompt.norm_sqr() > runner_up * 2.5
            && prompt.im.abs() < prompt.re.abs();
        if !strong || (self.streak > 0 && (index != self.next || sign != self.sign)) {
            self.streak = 0;
            self.retry = 3;
            return None;
        }
        self.next = (index + 1) % 75;
        self.streak = self.streak.saturating_add(1);
        self.sign = sign;
        (self.streak >= 3).then(|| Verified {
            index,
            prompt: prompt * sign,
            edges,
            split_hz: hz + ((prompt - first) * first.conj()).arg() / (TAU * 0.01),
        })
    }
}
