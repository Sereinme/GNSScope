//! l5_replay DIRECTORY [FROM_MS [THROUGH_MS] | --verify | --synthetic SECONDS]
//! --samples FROM THROUGH uses exact file samples. --bench FROM THROUGH N
//! measures repeated visits on one reader, excluding process startup.
use gnss_core::l5::{
    archive::{Reader, Writer, DEFAULT_SPAN},
    Channel, Epoch, Event, FS,
};
use gnss_core::nav::cnav::Frame;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::Instant,
};
fn bad() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid L5 replay arguments or time overflow",
    )
}
fn number(s: &str) -> io::Result<u64> {
    s.parse().map_err(|_| bad())
}

// Synthetic telemetry only. Use the same record encoder, event ordering and
// rates as the receiver. No simulated page is input to navigation or PVT.
fn synthetic(i: u64) -> Epoch {
    let sample = i * (FS / 5);
    let mut e = Epoch {
        sample,
        channels: Vec::new(),
        events: Vec::new(),
        solution: None,
        gps_time: None,
        receiver_time: None,
        velocity: None,
        candidates: None,
    };
    for prn in [3, 10, 25, 26, 28, 32] {
        let mut c = Channel {
            profile: Vec::new(),
            prn,
            segment: 0,
            sample: 0.,
            doppler_hz: -1100.25 + f64::from(prn),
            cn0_dbhz: 39.5,
            nh20: prn % 20,
            coherent: 0.99,
            soft: 0.,
            symbols: (i - 1) * 20,
            frames: (i - 1) / 30,
            health: None,
            l1_health: None,
            ephemeris: false,
            last: None,
            code_time: None,
            pseudorange_m: None,
            toe_s: None,
            frame_start: None,
        };
        for _ in 0..10 {
            c.sample = (c.symbols * (FS / 100)) as f64;
            for _ in 0..2 {
                c.soft = if (c.symbols + u64::from(prn)).is_multiple_of(3) {
                    -0.75
                } else {
                    0.5
                };
                e.events.push(Event::Symbol {
                    sample: (c.symbols * (FS / 100)) as f64,
                    prn,
                    segment: 0,
                    soft: c.soft,
                });
                c.symbols += 1;
            }
            if c.symbols.is_multiple_of(600) {
                c.frames += 1;
                let next_tow_s = ((c.frames * 6) % 604800) as u32;
                let message_type = [10, 11, 30, 33][((c.frames - 1) % 4) as usize];
                let mut bits = [0; 300];
                for (start, width, value) in [
                    (0, 8, 0x8b),
                    (8, 6, u32::from(prn)),
                    (14, 6, u32::from(message_type)),
                    (20, 17, next_tow_s / 6),
                    (53, 1, 1),
                ] {
                    for j in 0..width {
                        bits[start + j] = ((value >> (width - j - 1)) & 1) as u8;
                    }
                }
                let mut remainder = 0u32;
                for &bit in &bits {
                    remainder = (remainder << 1) | u32::from(bit);
                    if remainder >= 1 << 24 {
                        remainder ^= 0x1864cfb;
                    }
                }
                for (j, b) in bits[276..].iter_mut().enumerate() {
                    *b = ((remainder >> (23 - j)) & 1) as u8;
                }
                e.events.push(Event::Frame(Box::new(Frame {
                    prn,
                    message_type,
                    next_tow_s,
                    start_sample: (sample - 6 * FS) as f64,
                    bits,
                })));
            }
            e.events.push(Event::Prompt(c.clone()));
        }
        if c.frames > 0 {
            c.health = Some(false);
        }
        e.channels.push(c);
    }
    e
}
fn generate(dir: &Path, seconds: u64) -> io::Result<()> {
    let end = seconds
        .checked_mul(FS)
        .filter(|_| seconds >= 2)
        .ok_or_else(bad)?;
    let mut writer = Writer::create(dir, DEFAULT_SPAN)?;
    for i in 1..=seconds * 5 {
        writer.epoch(&synthetic(i))?;
    }
    writer.finish(end)?;
    println!("synthetic archive only, {seconds} s, 6 channels, 5 Hz epochs, 50 Hz prompts, 100 Hz symbols, 6 s frames");
    Ok(())
}
fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or_else(bad)?);
    let args: Vec<_> = args.collect();
    if let [flag, s] = args.as_slice() {
        if flag == "--synthetic" {
            return generate(&dir, number(s)?);
        }
    }
    let mut reader = Reader::open(&dir)?;
    let ms = |s: &str| number(s)?.checked_mul(reader.rate() / 1000).ok_or_else(bad);
    let (from, through) = match args.as_slice() {
        [] => (0, reader.samples()),
        [v] if v == "--verify" => return reader.verify(),
        [v] => (ms(v)?, reader.samples()),
        [a, b] => (ms(a)?, ms(b)?),
        [flag, a, b] if flag == "--samples" => (number(a)?, number(b)?),
        [flag, a, b, count] if flag == "--bench" => {
            let (from, through, n) = (number(a)?, number(b)?, number(count)?);
            if !(1..=10000).contains(&n) {
                return Err(bad());
            }
            for _ in 0..n {
                let mut bytes = 0;
                let mut rows = 0;
                let now = Instant::now();
                reader.visit(from, through, |_, b| {
                    rows += 1u64;
                    bytes += b.len();
                    Ok(())
                })?;
                println!("{},{rows},{bytes}", now.elapsed().as_nanos());
            }
            return Ok(());
        }
        _ => return Err(bad()),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    reader.visit(from, through, |_, bytes| out.write_all(bytes))?;
    out.flush()
}
