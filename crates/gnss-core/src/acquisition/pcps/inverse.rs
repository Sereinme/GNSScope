//! The rustfft 6.4 NEON plan for 10230 is mixed radix 155 × 66, with
//! Good-Thomas transforms of 6 × 11 and 5 × 31. Keep its exact butterflies
//! and twiddle order, but combine the permutations between stages. The input
//! permutation is shared across PRNs and the output one across integrations.
use num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::sync::{Arc, OnceLock};

type C = Complex<f64>;
const N: usize = 155 * 66;

pub(super) struct BatchedInverse {
    stages: [Arc<dyn Fft<f64>>; 4],
    input: Vec<usize>,
    middle: Vec<usize>,
    twiddles: Vec<C>,
    output: Vec<usize>,
}

impl BatchedInverse {
    pub fn shared(planner: &mut FftPlanner<f64>, n: usize) -> Option<&'static Self> {
        static PLAN: OnceLock<Option<BatchedInverse>> = OnceLock::new();
        if !cfg!(target_arch = "aarch64") || n != N {
            return None;
        }
        PLAN.get_or_init(|| Self::new(planner)).as_ref()
    }

    fn new(planner: &mut FftPlanner<f64>) -> Option<Self> {
        let stages = [6, 11, 5, 31].map(|len| planner.plan_fft_inverse(len));
        if stages.iter().any(|fft| fft.get_inplace_scratch_len() != 0) {
            return None;
        }
        // Good-Thomas input index (a,b) = a*h + b*w mod w*h.
        // Its output coordinates for frequency k are (k mod w, k mod h).
        let input = (0..N)
            .map(|i| {
                let j = i % 66;
                i / 66 + 155 * ((j % 6 * 11 + j / 6 * 6) % 66)
            })
            .collect();
        let mut middle = Vec::with_capacity(N);
        let mut twiddles = vec![C::default(); N];
        for i in 0..N {
            let y = i / 155;
            let j = i % 155;
            let x = (j % 5 * 31 + j / 5 * 5) % 155;
            let src = x * 66 + y % 6 * 11 + y % 11;
            middle.push(src);
            let angle = (-std::f64::consts::TAU / N as f64) * (x * y) as f64;
            twiddles[src] = C::new(angle.cos(), -angle.sin());
        }
        let output = (0..N)
            .map(|lag| {
                let x = lag / 66;
                lag % 66 * 155 + x % 5 * 31 + x % 31
            })
            .collect();
        let plan = Self {
            stages,
            input,
            middle,
            twiddles,
            output,
        };
        // A different planner recipe can change rounding. Probe it once and
        // fall back to the unmodified transform on any bit discrepancy.
        let mut input: Vec<_> = (0..N)
            .map(|i| C::new((i * 137 % 997) as f64, (i * 43 % 1237) as f64))
            .collect();
        let mut expected = input.clone();
        planner.plan_fft_inverse(N).process(&mut expected);
        let mut scratch = vec![C::default(); N];
        plan.reorder(&mut input, &mut scratch);
        let actual = plan.process(&mut input, &mut scratch);
        for (x, &i) in expected.iter().zip(&plan.output) {
            if x.re.to_bits() != actual[i].re.to_bits() || x.im.to_bits() != actual[i].im.to_bits()
            {
                return None;
            }
        }
        Some(plan)
    }

    pub fn reorder(&self, values: &mut [C], scratch: &mut [C]) {
        for (dst, &i) in scratch.iter_mut().zip(&self.input) {
            *dst = values[i];
        }
        values.copy_from_slice(&scratch[..N]);
    }

    pub fn process<'a>(&self, values: &mut [C], scratch: &'a mut [C]) -> &'a [C] {
        let tmp = &mut scratch[..N];
        self.stages[0].process_with_scratch(values, &mut []);
        transpose::<6, 11>(values, tmp);
        self.stages[1].process_with_scratch(tmp, &mut []);
        for (v, t) in tmp.iter_mut().zip(&self.twiddles) {
            *v *= t;
        }
        for (v, &idx) in values.iter_mut().zip(&self.middle) {
            *v = tmp[idx];
        }
        self.stages[2].process_with_scratch(values, &mut []);
        transpose::<5, 31>(values, tmp);
        self.stages[3].process_with_scratch(tmp, &mut []);
        tmp
    }

    pub fn restore(&self, values: &mut [f64], scratch: &mut [C]) {
        for (dst, &idx) in scratch.iter_mut().zip(&self.output) {
            dst.re = values[idx];
        }
        for (dst, x) in values.iter_mut().zip(scratch) {
            *dst = x.re;
        }
    }
}

fn transpose<const W: usize, const H: usize>(src: &[C], dst: &mut [C]) {
    for (a, b) in src.chunks_exact(W * H).zip(dst.chunks_exact_mut(W * H)) {
        for y in 0..H {
            for x in 0..W {
                b[x * H + y] = a[y * W + x];
            }
        }
    }
}
