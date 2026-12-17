//! Rate 1/2, K=7, continuous encoder (IS-GPS-200N Fig. 3-14).
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub(super) struct Trellis {
    metric: [f64; 64],
    best: usize,
    // Each bit selects the low bit of one survivor's predecessor.
    history: VecDeque<(f64, u64)>,
}

impl Default for Trellis {
    fn default() -> Self {
        Self {
            metric: [0.0; 64],
            best: 0,
            history: VecDeque::with_capacity(300),
        }
    }
}

impl Trellis {
    pub(super) fn advance(&mut self, sample: f64, a: f64, b: f64) {
        let mut next = [0.0; 64];
        let mut decisions = 0;
        let mut maximum = f64::NEG_INFINITY;
        for (state, score) in next.iter_mut().enumerate() {
            // Newest bit is the MSB. Both generators include the oldest
            // bit, so the two incoming branches have opposite correlations.
            let reg = state << 1;
            let sign = |mask: usize, x: f64| {
                if (reg & mask).count_ones().is_multiple_of(2) {
                    -x
                } else {
                    x
                }
            };
            let corr = sign(0o171, a) + sign(0o133, b);
            let even = self.metric[reg & 63] + corr;
            let odd = self.metric[(reg & 63) + 1] - corr;
            decisions |= u64::from(odd > even) << state;
            *score = even.max(odd);
            if *score > maximum {
                maximum = *score;
                self.best = state;
            }
        }
        self.metric = next.map(|x| x - maximum);
        if self.history.len() == 300 {
            self.history.pop_front();
        }
        self.history.push_back((sample, decisions));
    }

    pub(super) fn message(&self) -> Option<(f64, [u8; 300])> {
        if self.history.len() < 300 {
            return None;
        }
        let mut bits = [0; 300];
        let mut state = self.best;
        for (bit, &(_, mask)) in bits.iter_mut().zip(&self.history).rev() {
            *bit = (state >> 5) as u8;
            state = (state * 2 + ((mask >> state) & 1) as usize) & 63;
        }
        // Both generator polynomials have odd weight. Complementing the
        // entire input and initial state complements both output symbols.
        let preamble = bits[..8].iter().fold(0u8, |x, b| (x << 1) | b);
        match preamble {
            0x8b => (),
            0x74 => bits.iter_mut().for_each(|b| *b ^= 1),
            _ => return None,
        }
        let mut crc = 0u32;
        for &bit in &bits {
            crc = (crc << 1) | u32::from(bit);
            if crc & (1 << 24) != 0 {
                crc ^= 0x1864cfb;
            }
        }
        (crc == 0).then(|| (self.history[0].0, bits))
    }
}
