//! L5 acquisition detection and false-alarm validation driver (issue #34).
//!
//! Calls the production receiver directly: `gnss_core::l5::search` for the
//! PCPS stage and `gnss_core::l5::process` for admission, NH confirmation and
//! lock. The synthetic IQ generator below is independent of the receiver's
//! code table: it builds the IS-GPS-705 Table 3-Ia primary codes from shift
//! registers, applies the standard NH10/NH20 sequences and the physical code
//! and carrier Doppler model. Inputs are signed interleaved Int8 at 30.69 Msps,
//! zero IF, matching the production GPS-L5 input format.
//!
//! Plan file: one trial per line, fields separated by whitespace:
//! `kind seed noise ms prns sources`
//!   kind    `pcps` (search one 12 ms window) or `proc` (run `l5::process`)
//!   seed    u64 PRNG seed for the noise stream and initial carrier phase
//!   noise   non-negative Int8 noise bound; each I/Q sample adds U[-noise, noise]
//!   ms      window/stream length in milliseconds (pcps uses the first 12 ms)
//!   prns    `all` or comma-separated PRNs passed to `l5::search`
//!   sources `-` or `;`-separated `prn,amp,delay,hz,nh,data,pol,nhseq`
//!           amp f64 Int8 units, delay in samples, hz carrier Doppler,
//!           nh 0..19 NH20 block offset, data 0/1, pol one of
//!           normal|conjugate|carrier_invert|phase180|pilot_invert|swap, nhseq nh20|nh10
//!
//! Output: one JSON object per trial on stdout.
//! Usage: `l5_pfa selftest`, `l5_pfa batch PLAN [OUT]` or `l5_pfa stats SEED NOISE SOURCES`.

use gnss_core::l5::{self, Event, FS};
use num_complex::Complex32 as Z;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

const MS: usize = 30690;
const RF: f64 = 1_176_450_000.;
const TAU: f64 = std::f64::consts::TAU;

// IS-GPS-705 Table 3-Ia XB1 advances for PRN 1..=32.
const ADV_I: [usize; 32] = [
    266, 365, 804, 1138, 1509, 1559, 1756, 2084, 2170, 2303, 2527, 2687, 2930, 3471, 3940, 4132,
    4332, 4924, 5343, 5443, 5641, 5816, 5898, 5918, 5955, 6243, 6345, 6477, 6518, 6875, 7168, 7187,
];
const ADV_Q: [usize; 32] = [
    1701, 323, 5292, 2020, 5429, 7136, 1041, 5947, 4315, 148, 535, 1939, 5206, 5910, 3595, 5135,
    6082, 6990, 3546, 1523, 4548, 4484, 1893, 3961, 7106, 5299, 4660, 276, 4389, 3783, 1591, 1601,
];
const NH20: [i8; 20] = [
    1, 1, 1, 1, 1, -1, 1, 1, -1, -1, 1, -1, 1, -1, 1, 1, -1, -1, -1, 1,
];
const NH10: [i8; 10] = [1, 1, 1, 1, -1, -1, 1, -1, 1, -1];

/// Independent primary code from the two 13-bit shift registers.
fn primary(advance: usize) -> Vec<i8> {
    fn shift(r: &mut u16, taps: u16) -> u16 {
        let out = *r & 1;
        *r = (*r >> 1) | ((((*r & taps).count_ones() & 1) as u16) << 12);
        out
    }
    let (mut a, mut b) = (8191u16, 8191u16);
    for _ in 0..advance {
        shift(&mut b, 0x16e3);
    }
    (0..10230)
        .map(|k| {
            if k == 8190 {
                a = 8191;
            }
            1 - 2 * (shift(&mut a, 0x1b) ^ shift(&mut b, 0x16e3)) as i8
        })
        .collect()
}

type Codes = (Vec<Vec<i8>>, Vec<Vec<i8>>);

fn codes() -> &'static Codes {
    static CODES: OnceLock<Codes> = OnceLock::new();
    CODES.get_or_init(|| {
        (
            ADV_I.iter().map(|&a| primary(a)).collect(),
            ADV_Q.iter().map(|&a| primary(a)).collect(),
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pol {
    Normal,
    CarrierInvert,
    Conjugate,
    PilotInvert,
    Phase180,
    Swap,
}

impl Pol {
    fn parse(s: &str) -> Pol {
        match s {
            "normal" => Pol::Normal,
            "carrier_invert" => Pol::CarrierInvert,
            "conjugate" => Pol::Conjugate,
            "pilot_invert" => Pol::PilotInvert,
            "phase180" => Pol::Phase180,
            "swap" => Pol::Swap,
            _ => panic!("unknown polarity {s}"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NhSeq {
    Nh20,
    Nh10,
}

#[derive(Clone)]
struct Source {
    prn: u8,
    amp: f64,
    delay: usize,
    hz: f64,
    nh: i64,
    data: bool,
    pol: Pol,
    nhseq: NhSeq,
}

fn parse_sources(text: &str) -> Vec<Source> {
    if text == "-" {
        return vec![];
    }
    text.split(';')
        .map(|item| {
            let f: Vec<&str> = item.split(',').collect();
            assert_eq!(f.len(), 8, "source fields: {item}");
            Source {
                prn: f[0].parse().unwrap(),
                amp: f[1].parse().unwrap(),
                delay: f[2].parse().unwrap(),
                hz: f[3].parse().unwrap(),
                nh: f[4].parse().unwrap(),
                data: f[5] == "1",
                pol: Pol::parse(f[6]),
                nhseq: match f[7] {
                    "nh10" => NhSeq::Nh10,
                    "nh20" => NhSeq::Nh20,
                    other => panic!("unknown secondary code {other}"),
                },
            }
        })
        .collect()
}

struct Gen {
    sources: Vec<Source>,
    noise: i16,
    rng: fastrand::Rng,
    phase0: f64,
    ms_total: usize,
    acc: Vec<(f64, f64)>,
}

impl Gen {
    fn new(sources: Vec<Source>, noise: i16, seed: u64, ms_total: usize) -> Gen {
        // Fixed, documented initial carrier phase derived from the seed.
        let phase0 = TAU * ((seed >> 8) % 1000) as f64 / 1000.;
        Gen {
            sources,
            noise,
            rng: fastrand::Rng::with_seed(seed),
            phase0,
            ms_total,
            acc: vec![(0., 0.); MS],
        }
    }

    /// Produce one millisecond (2*MS bytes) of signed interleaved Int8 IQ.
    fn block(&mut self, m: usize, out: &mut [u8]) {
        assert_eq!(out.len(), 2 * MS);
        let (i_codes, q_codes) = codes();
        self.acc.fill((0., 0.));
        for s in &self.sources {
            let i_code = &i_codes[s.prn as usize - 1];
            let q_code = &q_codes[s.prn as usize - 1];
            let rate = 1. + s.hz / RF;
            // Reverse carrier rotation independently of the physical code rate
            // and initial phase. Conjugate also reverses Q before rotation.
            let hz = if matches!(s.pol, Pol::Conjugate | Pol::CarrierInvert) {
                -s.hz
            } else {
                s.hz
            };
            let phase = TAU * hz / FS as f64;
            let start = self.phase0 + phase * (m * MS) as f64;
            let mut rotor = (s.amp * start.cos(), s.amp * start.sin());
            let step = (phase.cos(), phase.sin());
            for (k, acc) in self.acc.iter_mut().enumerate() {
                let n = (m * MS + k) as f64;
                let t = ((n - s.delay as f64) * rate).round() as i64;
                let chip = t.rem_euclid(MS as i64) as usize / 3;
                let j = t.div_euclid(MS as i64) + s.nh + 40;
                let pilot = q_code[chip] as f64
                    * match s.nhseq {
                        NhSeq::Nh20 => NH20[j.rem_euclid(20) as usize],
                        NhSeq::Nh10 => NH10[j.rem_euclid(10) as usize],
                    } as f64;
                let data = if s.data {
                    i_code[chip] as f64
                        * NH10[j.rem_euclid(10) as usize] as f64
                        * if j.div_euclid(10).rem_euclid(3) == 0 {
                            -1.
                        } else {
                            1.
                        }
                } else {
                    0.
                };
                let (mut i, mut q) = (data, pilot);
                match s.pol {
                    Pol::Normal | Pol::CarrierInvert => {}
                    Pol::Conjugate | Pol::PilotInvert => q = -q,
                    Pol::Phase180 => {
                        i = -i;
                        q = -q;
                    }
                    Pol::Swap => std::mem::swap(&mut i, &mut q),
                }
                let (re, im) = rotor;
                acc.0 += re * i - im * q;
                acc.1 += re * q + im * i;
                rotor = (re * step.0 - im * step.1, re * step.1 + im * step.0);
            }
        }
        let noise = self.noise;
        for k in 0..MS {
            let (mut re, mut im) = self.acc[k];
            if noise > 0 {
                // Continuous uniform noise before Int8 rounding so weak
                // sub-LSB signals are dithered rather than quantized away.
                re += (self.rng.f64() * 2. - 1.) * noise as f64;
                im += (self.rng.f64() * 2. - 1.) * noise as f64;
            }
            out[2 * k] = re.round().clamp(-128., 127.) as i8 as u8;
            out[2 * k + 1] = im.round().clamp(-128., 127.) as i8 as u8;
        }
    }

    fn window(&mut self, ms: usize) -> Vec<Z> {
        let mut bytes = vec![0u8; ms * 2 * MS];
        for m in 0..ms.min(self.ms_total) {
            self.block(m, &mut bytes[m * 2 * MS..(m + 1) * 2 * MS]);
        }
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| Z::new(p[0] as i8 as f32, p[1] as i8 as f32))
            .collect()
    }
}

struct Stream {
    gen: Gen,
    ms_done: usize,
    buf: Vec<u8>,
    off: usize,
}

impl Read for Stream {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        while written < dst.len() {
            if self.off == self.buf.len() {
                if self.ms_done >= self.gen.ms_total {
                    break;
                }
                let m = self.ms_done;
                self.gen.block(m, &mut self.buf);
                self.ms_done += 1;
                self.off = 0;
            }
            let k = (self.buf.len() - self.off).min(dst.len() - written);
            dst[written..written + k].copy_from_slice(&self.buf[self.off..self.off + k]);
            written += k;
            self.off += k;
        }
        Ok(written)
    }
}

#[derive(Clone, Copy)]
struct PromptRow {
    sample: f64,
    doppler_hz: f64,
    nh20: u8,
    cn0_dbhz: f64,
    coherent: f64,
}

struct Trial {
    kind: String,
    seed: u64,
    noise: i16,
    ms: usize,
    prns: Vec<u8>,
    sources: Vec<Source>,
}

fn parse_line(line: &str) -> Trial {
    let f: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(f.len(), 6, "plan fields: {line}");
    let prns = if f[4] == "all" {
        (1..=32).collect()
    } else {
        f[4].split(',').map(|p| p.parse().unwrap()).collect()
    };
    Trial {
        kind: f[0].to_string(),
        seed: f[1].parse().unwrap(),
        noise: f[2].parse().unwrap(),
        ms: f[3].parse().unwrap(),
        prns,
        sources: parse_sources(f[5]),
    }
}

// H/272 with a known, standard front end. Unlike the signal-only transforms
// in the paired experiment, this conjugates the recorded noise and phase too.
#[test]
fn restore_known_reversed_recording() -> io::Result<()> {
    let t = parse_line(
        "proc 2199516623774131059 32 200 all 10,0.471692437,11007,1000.000,5,1,normal,nh20",
    );
    let mut generator = Gen::new(t.sources, t.noise, t.seed, t.ms);
    let mut original = vec![0u8; 2 * MS * t.ms];
    for (m, block) in original.chunks_exact_mut(2 * MS).enumerate() {
        generator.block(m, block);
    }
    let conjugate = |data: &mut [u8]| {
        for pair in data.chunks_exact_mut(2) {
            pair[1] = (pair[1] as i8).saturating_neg() as u8;
        }
    };
    let mut copy = original.clone();
    for sign in [-1., 1.] {
        conjugate(&mut copy);
        let mut first = None;
        let mut held = false;
        l5::process(copy.as_slice(), &AtomicBool::new(false), |e| {
            for event in &e.events {
                if let Event::Prompt(ch) = event {
                    if ch.prn == 10 {
                        first.get_or_insert(ch.doppler_hz);
                    }
                }
            }
            held = e.channels.iter().any(|ch| ch.prn == 10);
            Ok(())
        })?;
        println!("carrier sign {sign}, first Doppler {first:?}, retained {held}");
        if sign > 0. {
            assert!(copy == original);
            assert!(held && (first.unwrap() - 1000.).abs() < 1.);
        }
    }
    Ok(())
}

fn run_pcps(t: &Trial, id: usize, out: &mut impl Write) -> io::Result<()> {
    let mut g = Gen::new(t.sources.clone(), t.noise, t.seed, t.ms);
    let iq = g.window(t.ms.min(12));
    let peaks = l5::search(&iq, &t.prns);
    write!(
        out,
        "{{\"id\":{id},\"kind\":\"pcps\",\"seed\":{},\"noise\":{},\"ms\":{},\"peaks\":[",
        t.seed, t.noise, t.ms
    )?;
    for (k, p) in peaks.iter().enumerate() {
        if k > 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"prn\":{},\"delay\":{},\"hz\":{:.1},\"ratio\":{:.9}}}",
            p.prn, p.delay, p.hz, p.ratio
        )?;
    }
    writeln!(out, "]}}")
}

fn run_proc(t: &Trial, id: usize, out: &mut impl Write) -> io::Result<()> {
    let gen = Gen::new(t.sources.clone(), t.noise, t.seed, t.ms);
    let mut stream = Stream {
        gen,
        ms_done: 0,
        buf: vec![0u8; 2 * MS],
        off: 2 * MS,
    };
    let mut locks: Vec<(u8, u64, u64)> = vec![];
    let mut losses: Vec<(u8, u64)> = vec![];
    let mut searches: BTreeMap<u8, (usize, f64)> = BTreeMap::new();
    let mut first: BTreeMap<u8, PromptRow> = BTreeMap::new();
    let mut last: BTreeMap<u8, PromptRow> = BTreeMap::new();
    let mut max_cn0: BTreeMap<u8, f64> = BTreeMap::new();
    let mut retained: Vec<u8> = vec![];
    let cancel = AtomicBool::new(false);
    let samples = l5::process(&mut stream, &cancel, |e| {
        for ev in &e.events {
            match ev {
                Event::Search { peak, .. } => {
                    let entry = searches.entry(peak.prn).or_insert((0, 0.));
                    entry.0 += 1;
                    if peak.ratio > entry.1 {
                        entry.1 = peak.ratio;
                    }
                }
                Event::Lock {
                    prn,
                    sample,
                    segment,
                } => locks.push((*prn, *sample, *segment)),
                Event::Loss { prn, sample } => losses.push((*prn, *sample)),
                Event::Prompt(ch) => {
                    let row = PromptRow {
                        sample: ch.sample,
                        doppler_hz: ch.doppler_hz,
                        nh20: ch.nh20,
                        cn0_dbhz: ch.cn0_dbhz,
                        coherent: ch.coherent,
                    };
                    first.entry(ch.prn).or_insert(row);
                    last.insert(ch.prn, row);
                    let m = max_cn0.entry(ch.prn).or_insert(f64::MIN);
                    if ch.cn0_dbhz > *m {
                        *m = ch.cn0_dbhz;
                    }
                }
                _ => {}
            }
        }
        retained = e.channels.iter().map(|c| c.prn).collect();
        Ok(())
    })?;
    write!(
        out,
        "{{\"id\":{id},\"kind\":\"proc\",\"seed\":{},\"noise\":{},\"ms\":{},\"samples\":{samples},\"locks\":[",
        t.seed, t.noise, t.ms
    )?;
    for (k, (prn, sample, segment)) in locks.iter().enumerate() {
        if k > 0 {
            write!(out, ",")?;
        }
        write!(
            out,
            "{{\"prn\":{prn},\"sample\":{sample},\"segment\":{segment}}}"
        )?;
    }
    write!(out, "],\"losses\":[")?;
    for (k, (prn, sample)) in losses.iter().enumerate() {
        if k > 0 {
            write!(out, ",")?;
        }
        write!(out, "{{\"prn\":{prn},\"sample\":{sample}}}")?;
    }
    write!(out, "],\"searches\":{{")?;
    for (k, (prn, (count, max))) in searches.iter().enumerate() {
        if k > 0 {
            write!(out, ",")?;
        }
        write!(out, "\"{prn}\":[{count},{max:.9}]")?;
    }
    write!(out, "}},\"prompts\":[")?;
    let mut first_out = true;
    for (prn, f) in &first {
        let l = last.get(prn).unwrap_or(f);
        let m = max_cn0.get(prn).copied().unwrap_or(f.cn0_dbhz);
        if !first_out {
            write!(out, ",")?;
        }
        first_out = false;
        write!(
            out,
            "{{\"prn\":{prn},\"first_sample\":{:.3},\"first_doppler\":{:.3},\"first_nh20\":{},\"first_cn0\":{:.3},\"first_coherent\":{:.4},\"last_sample\":{:.3},\"last_doppler\":{:.3},\"last_nh20\":{},\"last_cn0\":{:.3},\"last_coherent\":{:.4},\"max_cn0\":{:.3}}}",
            f.sample, f.doppler_hz, f.nh20, f.cn0_dbhz, f.coherent,
            l.sample, l.doppler_hz, l.nh20, l.cn0_dbhz, l.coherent, m
        )?;
    }
    write!(out, "],\"retained\":[")?;
    for (k, prn) in retained.iter().enumerate() {
        if k > 0 {
            write!(out, ",")?;
        }
        write!(out, "{prn}")?;
    }
    writeln!(out, "]}}")
}

fn batch(plan: &str, output: Option<&str>) -> io::Result<()> {
    let reader = BufReader::new(File::open(plan)?);
    let stdout = io::stdout();
    let mut out: Box<dyn Write> = match output {
        Some(path) => Box::new(BufWriter::new(File::create_new(path)?)),
        None => Box::new(BufWriter::new(stdout.lock())),
    };
    let mut id = 0usize;
    for line in reader.lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let t = parse_line(line);
        match t.kind.as_str() {
            "pcps" => run_pcps(&t, id, &mut out)?,
            "proc" => run_proc(&t, id, &mut out)?,
            other => panic!("unknown kind {other}"),
        }
        id += 1;
    }
    out.flush()
}

fn source_line(s: &Source) -> String {
    format!(
        "{},{:.9},{},{:.3},{},{},{},{}",
        s.prn,
        s.amp,
        s.delay,
        s.hz,
        s.nh,
        u8::from(s.data),
        match s.pol {
            Pol::Normal => "normal",
            Pol::CarrierInvert => "carrier_invert",
            Pol::Conjugate => "conjugate",
            Pol::PilotInvert => "pilot_invert",
            Pol::Phase180 => "phase180",
            Pol::Swap => "swap",
        },
        match s.nhseq {
            NhSeq::Nh20 => "nh20",
            NhSeq::Nh10 => "nh10",
        }
    )
}

fn selftest() -> io::Result<()> {
    use gnss_core::signal::SignalId;
    // 1. Independent generator agrees with the receiver table for all PRNs.
    let (ic, qc) = codes();
    for prn in 1..=32u8 {
        let ri: Vec<i8> = l5::code(SignalId::GpsL5I, prn).unwrap();
        let rq: Vec<i8> = l5::code(SignalId::GpsL5Q, prn).unwrap();
        assert_eq!(ic[prn as usize - 1], ri, "I code PRN {prn}");
        assert_eq!(qc[prn as usize - 1], rq, "Q code PRN {prn}");
    }
    // 2. Noiseless grid-aligned vector: exact PRN, delay and Doppler bin.
    let s = Source {
        prn: 7,
        amp: 48.,
        delay: 301,
        hz: 0.,
        nh: 2,
        data: true,
        pol: Pol::Normal,
        nhseq: NhSeq::Nh20,
    };
    let mut g = Gen::new(vec![s.clone()], 0, 11, 200);
    let iq = g.window(12);
    let peaks = l5::search(&iq, &(1..=32).collect::<Vec<_>>());
    let p = peaks.iter().find(|p| p.prn == 7).unwrap();
    assert_eq!(p.delay, 301);
    assert_eq!(p.hz, 0.);
    assert!(p.ratio > 100., "noiseless ratio {}", p.ratio);
    let best_other = peaks
        .iter()
        .filter(|p| p.prn != 7)
        .map(|p| p.ratio)
        .fold(0., f64::max);
    assert!(best_other < p.ratio / 10.);
    // 3. Receiver lock on the same vector.
    let gen = Gen::new(vec![s.clone()], 0, 11, 200);
    let mut stream = Stream {
        gen,
        ms_done: 0,
        buf: vec![0u8; 2 * MS],
        off: 2 * MS,
    };
    let mut locked = vec![];
    let mut first: Option<(f64, u8)> = None;
    l5::process(&mut stream, &AtomicBool::new(false), |e| {
        for ev in &e.events {
            match ev {
                Event::Lock { prn, sample, .. } => locked.push((*prn, *sample)),
                Event::Prompt(c) if first.is_none() => {
                    first = Some((c.doppler_hz, c.nh20));
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    assert_eq!(locked, vec![(7, 301)]);
    let (hz, nh) = first.unwrap();
    assert!(hz.abs() < 20., "lock Doppler {hz}");
    assert_eq!(nh, 2);
    // 4. Empty input is rejected.
    assert_eq!(
        l5::process(io::empty(), &AtomicBool::new(false), |_| Ok(()))
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    // 5. Deterministic reproduction of a noise window.
    let mut a = Gen::new(vec![], 32, 99, 12);
    let mut b = Gen::new(vec![], 32, 99, 12);
    let (xa, xb) = (a.window(12), b.window(12));
    assert!(xa == xb);
    let pa = l5::search(&xa, &[3, 17]);
    let pb = l5::search(&xb, &[3, 17]);
    for (x, y) in pa.iter().zip(&pb) {
        assert_eq!(
            (x.prn, x.delay, x.hz.to_bits(), x.ratio.to_bits()),
            (y.prn, y.delay, y.hz.to_bits(), y.ratio.to_bits())
        );
    }
    // 6. Preserve the original pilot-only half-bin checks.
    let sc = Source {
        hz: 1250.,
        data: false,
        ..s.clone()
    };
    for (pol, expected) in [(Pol::Conjugate, -1250.), (Pol::PilotInvert, 1250.)] {
        let mut generator = Gen::new(vec![Source { pol, ..sc.clone() }], 0, 11, 12);
        let peak = l5::search(&generator.window(12), &[7])[0];
        assert!((peak.hz - expected).abs() <= 250., "half-bin {}", peak.hz);
    }
    // 7. Check both Doppler signs with data present for every polarity.
    for hz in [-1500., 1500.] {
        for pol in [
            Pol::Normal,
            Pol::CarrierInvert,
            Pol::Phase180,
            Pol::PilotInvert,
            Pol::Swap,
            Pol::Conjugate,
        ] {
            let src = Source {
                pol,
                hz,
                ..s.clone()
            };
            let text = source_line(&src);
            let mut generator = Gen::new(parse_sources(&text), 0, 11, 12);
            let peak = l5::search(&generator.window(12), &[7])[0];
            assert_eq!(
                peak.hz,
                if matches!(pol, Pol::Conjugate | Pol::CarrierInvert) {
                    -hz
                } else {
                    hz
                },
                "{text}"
            );
        }
    }
    eprintln!("selftest ok: codes=32 prns, vector ratio ok, lock=(7,301), deterministic");
    Ok(())
}

fn stats(args: &[String]) -> io::Result<()> {
    let seed: u64 = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(1);
    let noise: i16 = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(32);
    let sources = parse_sources(args.get(3).map(String::as_str).unwrap_or("-"));
    let mut g = Gen::new(sources, noise, seed, 12);
    let mut sum = [0f64; 4];
    let mut clipped = 0;
    let mut n = 0f64;
    let mut bytes = vec![0u8; 2 * MS];
    for m in 0..12 {
        g.block(m, &mut bytes);
        // The accumulator precedes added noise. Only noiseless inputs expose
        // the exact values at the Int8 clamp through this diagnostic.
        if noise == 0 {
            clipped += g
                .acc
                .iter()
                .flat_map(|&(i, q)| [i, q])
                .filter(|v| !(-128.0..=127.0).contains(&v.round()))
                .count();
        }
        for p in bytes.as_chunks::<2>().0 {
            let i = p[0] as i8 as f64;
            let q = p[1] as i8 as f64;
            sum[0] += i * i;
            sum[1] += q * q;
            sum[2] += i * q;
            sum[3] += (i * i + q * q) / 2.;
            n += 1.;
        }
    }
    let clipped = if noise == 0 {
        clipped.to_string()
    } else {
        "null".to_owned()
    };
    println!(
        "{{\"mean_i2\":{:.4},\"mean_q2\":{:.4},\"mean_iq\":{:.4},\"mean_power\":{:.4},\"clipped_components\":{clipped}}}",
        sum[0] / n,
        sum[1] / n,
        sum[2] / n,
        sum[3] / n
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("stats") => stats(&args),
        Some("selftest") => selftest(),
        Some("batch") => {
            let plan = args.get(1).expect("plan path");
            let output = args.get(2).map(String::as_str);
            batch(plan, output)
        }
        _ => {
            eprintln!("usage: l5_pfa selftest | l5_pfa batch PLAN [OUT]");
            std::process::exit(2);
        }
    }
}
