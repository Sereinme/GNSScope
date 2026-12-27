//! Resolve secondary phase from locked signs only. A new arc starts empty.
use crate::signal::{SignalId, SignalKey};

#[derive(Default)]
pub(super) struct Sync {
    signs: Vec<i8>,
    next: Option<(usize, Option<i8>)>,
    errors: u8,
}

impl Sync {
    pub fn push(&mut self, key: SignalKey, sign: i8) -> (Option<u16>, Option<i8>) {
        let Some(code) = key.secondary_code() else {
            return (None, None);
        };
        let pilot = key.signal() == SignalId::GpsL1Cp;
        let window = if pilot { 128 } else { 120 };
        self.signs.push(sign);
        let mut phase = self.next;
        if let Some((index, Some(polarity))) = phase {
            self.errors = if sign == polarity * code[index] {
                0
            } else {
                self.errors + 1
            };
            if self.errors >= 4 {
                *self = Self::default();
                return (None, None);
            }
        }
        if self.signs.len() == window {
            // Track L1CO against an unmodulated pilot. For NH20, maximize over
            // unknown D1 data signs separately for each complete 20 ms symbol.
            let mut best = 0;
            let mut second = 0;
            let mut winner = None;
            for start in 0..code.len() {
                let (score, polarity) = if pilot {
                    let dot: i32 = self
                        .signs
                        .iter()
                        .zip(code[start..].iter().chain(code))
                        .map(|(&s, &c)| i32::from(s * c))
                        .sum();
                    (dot.abs(), Some(dot.signum() as i8))
                } else {
                    let offset = (20 - start) % 20;
                    let sum = self.signs[offset..]
                        .as_chunks::<20>()
                        .0
                        .iter()
                        .take(5)
                        .map(|bit| {
                            bit.iter()
                                .zip(code)
                                .map(|(&s, &c)| i32::from(s * c))
                                .sum::<i32>()
                                .abs()
                        })
                        .sum();
                    (sum, None)
                };
                if score > best {
                    second = best;
                    best = score;
                    winner = Some(((start + window - 1) % code.len(), polarity));
                } else {
                    second = second.max(score);
                }
            }
            phase = if best >= if pilot { 108 } else { 84 } && best - second >= 16 {
                winner
            } else {
                None
            };
            self.signs.clear();
            self.errors = 0;
        }
        self.next = phase.map(|(i, p)| ((i + 1) % code.len(), p));
        phase.map_or((None, None), |(i, p)| (Some(i as u16), p))
    }
}

#[test]
fn secondary_phase_needs_distinct_evidence_and_tracks_wrap() {
    let pilot = SignalKey::new(SignalId::GpsL1Cp, 28).unwrap();
    let d1 = SignalKey::b1i(6).unwrap();
    for key in [pilot, d1] {
        let mut s = Sync::default();
        for _ in 0..512 {
            assert_eq!(s.push(key, 1), (None, None));
        }
        s = Sync::default();
        let c = key.secondary_code().unwrap();
        for i in 0..2140 {
            let ix = (i + 13) % c.len();
            let sign = if key == pilot || (i + 13) / 20 % 2 == 0 {
                -1
            } else {
                1
            };
            let result = s.push(key, c[ix] * sign);
            if i >= 127 {
                assert_eq!(result, (Some(ix as u16), (key == pilot).then_some(-1)));
            }
        }
    }
}
