//! Streaming CNAV front end. Delay grids stay on the receiver's native clock.
//! The original sampling clock is used at the public observation boundary.
use super::{
    labsat::{LabSat4, Recording},
    IqFormat, IqReader,
};
use crate::{l2cm, l5, receiver::CnavConfig};
use num_complex::{Complex32 as Z, Complex64};
use rayon::prelude::*;
use std::{
    f64::consts::{PI, TAU},
    io::{self, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CnavInput {
    pub rate_hz: u64,
    pub if_hz: f64,
    pub format: IqFormat,
}

impl CnavInput {
    pub fn native(path: &Path, l5: bool) -> Self {
        Self {
            rate_hz: if l5 { l5::FS } else { l2cm::SAMPLE_RATE },
            if_hz: 0.,
            format: if LabSat4::packed(path) {
                IqFormat::Ls4Int8
            } else {
                IqFormat::Int8
            },
        }
    }

    pub fn validate(self, fifth: bool) -> Result<(), &'static str> {
        let (rates, guard) = if fifth {
            (22_000_000..=80_000_000, 10_240_000.)
        } else {
            (2_500_000..=32_000_000, 1_033_000.)
        };
        if !rates.contains(&self.rate_hz) || !self.rate_hz.is_multiple_of(1000) {
            return Err(if fifth {
                "L5 sample rate must be 22000–80000 kSps."
            } else {
                "L2C sample rate must be 2500–32000 kSps."
            });
        }
        if !self.if_hz.is_finite()
            || self.if_hz.abs() + guard > self.rate_hz as f64 / 2.
            || self.format.is_real() && self.if_hz.abs() < guard
        {
            return Err(if fifth {
                "Keep the L5 IF at least 10.24 MHz from Nyquist and, for real samples, from DC."
            } else {
                "Keep the L2C IF at least 1.033 MHz from Nyquist and, for real samples, from DC."
            });
        }
        Ok(())
    }

    pub(crate) fn open(
        self,
        path: &Path,
        fifth: bool,
        config: CnavConfig,
    ) -> io::Result<(Source<'static>, Clock)> {
        self.validate(fifth).map_err(CnavConfig::invalid)?;
        let native = if fifth { l5::FS } else { l2cm::SAMPLE_RATE };
        let packed = self.format == IqFormat::Ls4Int8;
        if packed {
            let layout = LabSat4::inspect(path)?;
            let carrier = if fifth {
                1_176_450_000.
            } else {
                1_227_600_000.
            };
            if self.rate_hz != layout.sample_rate_hz
                || self.if_hz != carrier - layout.center_hz as f64
            {
                return Err(CnavConfig::invalid(super::labsat::CONFLICT));
            }
        }
        let bytes = path.metadata()?.len();
        let width = self.format.bytes_per_sample();
        if !bytes.is_multiple_of(width) || bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Expected complete CNAV samples",
            ));
        }
        let total = (bytes / width).min(config.sample_limit(self.rate_hz));
        let clock = Clock::new(total, self.rate_hz, native)?;
        let source = if self.rate_hz == native && self.if_hz == 0. && self.format.is_iq8() {
            Source::native(Recording::open(path, packed)?.take(total * 2))
        } else {
            let reader = IqReader::open(path, self.format)?;
            Source::Converted(Box::new(Converter::new(reader, self, clock)))
        };
        Ok((source, clock))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Clock {
    rate: u64,
    native: u64,
    len: u64,
    pub ticks: u64,
}

impl Clock {
    fn new(len: u64, rate: u64, native: u64) -> io::Result<Self> {
        let ticks = (u128::from(len) * u128::from(native)).div_ceil(u128::from(rate));
        let ticks = u64::try_from(ticks).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(Self {
            rate,
            native,
            len,
            ticks,
        })
    }
    pub fn native_l5() -> Self {
        Self {
            rate: l5::FS,
            native: l5::FS,
            len: u64::MAX,
            ticks: u64::MAX,
        }
    }
    pub fn scaled(self) -> bool {
        self.rate != self.native
    }
    pub fn at(self, tick: u64) -> u64 {
        if !self.scaled() {
            return tick;
        }
        if tick >= self.ticks {
            return self.len;
        }
        ((u128::from(tick) * u128::from(self.rate) + u128::from(self.native / 2))
            / u128::from(self.native)) as u64
    }
    pub fn fractional(self, tick: f64) -> f64 {
        if self.scaled() {
            tick * (self.rate as f64 / self.native as f64)
        } else {
            tick
        }
    }
    // A partial tail can end between native sample edges. Use its exact
    // duration for time propagation while keeping the integration count whole.
    pub fn correction(self, tick: u64) -> f64 {
        if !self.scaled() || tick != self.ticks {
            return 0.;
        }
        let excess = u128::from(tick) * u128::from(self.rate)
            - u128::from(self.len) * u128::from(self.native);
        -(excess as f64) / (self.rate as f64 * self.native as f64)
    }
}

pub(crate) enum Source<'a> {
    Native(Box<dyn Read + 'a>, Vec<u8>),
    Converted(Box<Converter>),
}
impl<'a> Source<'a> {
    pub fn native(input: impl Read + 'a) -> Self {
        Self::Native(Box::new(input), Vec::new())
    }
    pub fn read(
        &mut self,
        out: &mut [Z],
        parallel: bool,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        let (input, bytes) = match self {
            Self::Native(input, bytes) => (input, bytes),
            Self::Converted(c) => return c.read(out, cancel),
        };
        bytes.resize(out.len() * 2, 0);
        let mut used = 0;
        while used < bytes.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = input.read(&mut bytes[used..])?;
            if n == 0 {
                break;
            }
            used += n;
        }
        if used % 2 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected complete L5 IQ pairs",
            ));
        }
        let convert = |(dst, src): (&mut [Z], &[u8])| {
            for (z, p) in dst.iter_mut().zip(src.as_chunks::<2>().0) {
                *z = Z::new(p[0] as i8 as f32, p[1] as i8 as f32);
            }
        };
        if parallel {
            out.par_chunks_mut(30_690)
                .zip(bytes[..used].par_chunks(61_380))
                .for_each(convert);
        } else {
            convert((out, &bytes[..used]));
        }
        Ok(used / 2)
    }
}

const HALF: usize = 24;
const TAPS: usize = 2 * HALF;
const PHASES: usize = 1024;

pub(crate) struct Converter {
    file: IqReader,
    clock: Clock,
    rotation: Complex64,
    phase: Complex64,
    kernel: Vec<[f32; TAPS]>,
    raw: Vec<Complex64>,
    mixed: Vec<Z>,
    read: u64,
    block: u64,
    offset: usize,
}

impl Converter {
    fn new(file: IqReader, input: CnavInput, clock: Clock) -> Self {
        let rate = input.rate_hz as f64;
        let half_band = if clock.native == l5::FS {
            12_000_000.
        } else {
            2_000_000.
        };
        let cutoff = (half_band / rate).min(0.45).min(if input.format.is_real() {
            (input.if_hz.abs() / rate).min(0.5 - input.if_hz.abs() / rate)
        } else {
            0.5
        });
        // Centred polyphase low pass, unity DC gain for every fractional delay.
        // The support straddles each output sample, so there is no group delay.
        let kernel = if !clock.scaled() && !input.format.is_real() {
            // A complex mixer at the native rate has no image to reject.
            Vec::new()
        } else {
            (0..=PHASES)
                .map(|p| {
                    let coeff: [f64; TAPS] = std::array::from_fn(|i| {
                        let t = i as f64 + 1. - HALF as f64 - p as f64 / PHASES as f64;
                        let a = PI * t / HALF as f64;
                        let sinc = if t == 0. {
                            2. * cutoff
                        } else {
                            (TAU * cutoff * t).sin() / (PI * t)
                        };
                        sinc * (0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos())
                    });
                    let sum = coeff.iter().sum::<f64>();
                    coeff.map(|x| (x / sum) as f32)
                })
                .collect()
        };
        let width = (clock.rate / 1000) as usize;
        Self {
            file,
            clock,
            rotation: Complex64::from_polar(1., -TAU * input.if_hz / rate),
            phase: Complex64::new(1., 0.),
            kernel,
            raw: vec![Complex64::default(); width + HALF],
            mixed: vec![Z::default(); width + TAPS - 1],
            read: 0,
            block: 0,
            offset: 0,
        }
    }

    fn load(&mut self) -> io::Result<()> {
        let width = (self.clock.rate / 1000) as usize;
        let start = if self.block == 0 {
            HALF - 1
        } else {
            self.mixed.copy_within(width.., 0);
            TAPS - 1
        };
        let n = (self.clock.len - self.read).min((self.mixed.len() - start) as u64) as usize;
        if n != 0 && self.file.read(&mut self.raw, n)? != n {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        for (x, z) in self.raw[..n].iter().zip(&mut self.mixed[start..]) {
            let v = x * self.phase;
            *z = Z::new(v.re as f32, v.im as f32);
            self.phase *= self.rotation;
        }
        self.phase /= self.phase.norm();
        self.mixed[start + n..].fill(Z::default());
        self.read += n as u64;
        Ok(())
    }

    fn read(&mut self, mut out: &mut [Z], cancel: &AtomicBool) -> io::Result<usize> {
        let mut count = 0;
        let step = (self.clock.native / 1000) as usize;
        let width = (self.clock.rate / 1000) as usize;
        while !out.is_empty() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let at = self.block * step as u64 + self.offset as u64;
            if at == self.clock.ticks {
                break;
            }
            if self.offset == 0 {
                self.load()?;
            }
            let len = (step - self.offset)
                .min(out.len())
                .min((self.clock.ticks - at) as usize);
            if self.kernel.is_empty() {
                let start = self.offset + HALF - 1;
                out[..len].copy_from_slice(&self.mixed[start..start + len]);
            } else {
                for (k, dst) in out[..len].iter_mut().enumerate() {
                    let pos = (self.offset + k) * width;
                    let phase = (pos % step * PHASES + step / 2) / step;
                    let src = &self.mixed[pos / step..][..TAPS];
                    let mut z = Z::default();
                    for (x, c) in src.iter().zip(&self.kernel[phase]) {
                        z += x * c;
                    }
                    *dst = z;
                }
            }
            count += len;
            out = &mut out[len..];
            self.offset += len;
            if self.offset == step {
                self.block += 1;
                self.offset = 0;
            }
        }
        Ok(count)
    }
}
