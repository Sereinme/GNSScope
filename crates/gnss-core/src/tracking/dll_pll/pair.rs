//! One lane per PRN. The carrier recurrence and all six accumulation chains
//! retain their scalar operation order, including the normalization boundary.
use super::*;
use std::arch::aarch64::*;

#[target_feature(enable = "neon")]
fn pair(a: f64, b: f64) -> float64x2_t {
    vsetq_lane_f64::<1>(b, vdupq_n_f64(a))
}

#[target_feature(enable = "neon")]
fn unpack(i: float64x2_t, q: float64x2_t) -> [Complex<f64>; 2] {
    [
        Complex::new(vgetq_lane_f64::<0>(i), vgetq_lane_f64::<0>(q)),
        Complex::new(vgetq_lane_f64::<1>(i), vgetq_lane_f64::<1>(q)),
    ]
}

#[target_feature(enable = "neon")]
pub(super) fn correlate(
    a: &mut DllPllTracking,
    b: &mut DllPllTracking,
    samples: &[Complex<f64>],
) -> [Taps; 2] {
    let x = a.correlation_params();
    let y = b.correlation_params();
    let step = pair(x.step, y.step);
    let spacing = pair(x.spacing, y.spacing);
    let mut cr = pair(x.carrier.re, y.carrier.re);
    let mut ci = pair(x.carrier.im, y.carrier.im);
    let dr = pair(x.rotation.re, y.rotation.re);
    let di = pair(x.rotation.im, y.rotation.im);
    let mut phase = pair(a.code_phase_chips, b.code_phase_chips);
    let zero = vdupq_n_f64(0.);
    let length = vdupq_n_f64(CODE_LENGTH as f64);
    let (mut er, mut ei, mut pr, mut pi, mut lr, mut li) = (zero, zero, zero, zero, zero, zero);
    macro_rules! accumulate {
        ($block:expr,$wrap:expr) => {
            for sample in $block {
                let sr = vdupq_n_f64(sample.re);
                let si = vdupq_n_f64(sample.im);
                let wr = vfmsq_f64(vmulq_f64(sr, cr), si, ci);
                let wi = vfmaq_f64(vmulq_f64(sr, ci), si, cr);
                let nr = vfmsq_f64(vmulq_f64(cr, dr), ci, di);
                ci = vfmaq_f64(vmulq_f64(cr, di), ci, dr);
                cr = nr;
                let early = vsubq_f64(phase, spacing);
                let late = vaddq_f64(phase, spacing);
                macro_rules! add {
                    ($i:ident,$q:ident,$pos:expr) => {{
                        let index = vcvtq_u64_f64($pos);
                        let ca = a.chips[vgetq_lane_u64::<0>(index) as usize];
                        let cb = b.chips[vgetq_lane_u64::<1>(index) as usize];
                        let chip = pair(ca, cb);
                        // Multiplication by +/-1 is exact, leaving one rounded addition.
                        $i = vfmaq_f64($i, wr, chip);
                        $q = vfmaq_f64($q, wi, chip);
                    }};
                }
                add!(
                    er,
                    ei,
                    if $wrap {
                        vbslq_f64(vcltq_f64(early, zero), vaddq_f64(early, length), early)
                    } else {
                        early
                    }
                );
                add!(pr, pi, phase);
                add!(
                    lr,
                    li,
                    if $wrap {
                        vbslq_f64(vcgeq_f64(late, length), vsubq_f64(late, length), late)
                    } else {
                        late
                    }
                );
                phase = vaddq_f64(phase, step);
                if $wrap {
                    phase = vbslq_f64(vcgeq_f64(phase, length), vsubq_f64(phase, length), phase);
                }
            }
        };
    }
    let limit = x.interior_limit().min(y.interior_limit());
    for block in samples.chunks(CARRIER_RENORMALIZATION_INTERVAL_SAMPLES) {
        if vminvq_f64(phase) >= 1.0 && vmaxvq_f64(phase) < limit {
            accumulate!(block, false);
        } else {
            accumulate!(block, true);
        }
        if block.len() == CARRIER_RENORMALIZATION_INTERVAL_SAMPLES {
            let [u, v] = unpack(cr, ci);
            let norm = pair(u.norm(), v.norm());
            cr = vdivq_f64(cr, norm);
            ci = vdivq_f64(ci, norm);
        }
    }
    for tracker in [a, b] {
        tracker.advance_carrier(samples.len());
    }
    let [e1, e2] = unpack(er, ei);
    let [p1, p2] = unpack(pr, pi);
    let [l1, l2] = unpack(lr, li);
    [(e1, p1, l1), (e2, p2, l2)]
}
