//! cargo run --release -p gnss-core --example l5 -- INPUT NEW_DIR
use gnss_core::l5::{self, Event};
use std::{
    fs::File,
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::atomic::AtomicBool,
};
fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().expect("IQ file"));
    let mut input = gnss_core::io::labsat::Recording::cnav(&path, true)?;
    let dir = PathBuf::from(args.next().expect("new output directory"));
    std::fs::create_dir(&dir)?;
    let file = |s: &str| File::create_new(dir.join(s)).map(BufWriter::new);
    let mut acq = file("search.csv")?;
    let mut prompts = file("prompts.csv")?;
    let mut frames = file("frames.csv")?;
    let mut epochs = file("epochs.csv")?;
    writeln!(acq, "sample,prn,delay_samples,hz,ratio")?;
    writeln!(prompts, "sample,prn,segment,hz,cn0,coherence,nh20,soft")?;
    writeln!(frames, "sample,prn,type,next_tow_s,bits")?;
    writeln!(
        epochs,
        "sample,prn,segment,frames,health,ephemeris,code_sow,pseudorange_m"
    )?;
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--windows")) {
        for t in [0, 25, 55] {
            let start = l5::FS * t;
            input.seek(SeekFrom::Start(2 * start))?;
            let mut bytes = vec![0; 2 * 30690 * 12];
            input.read_exact(&mut bytes)?;
            let x: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| num_complex::Complex32::new(c[0] as i8 as f32, c[1] as i8 as f32))
                .collect();
            for p in l5::search(&x, &(1..=32).collect::<Vec<_>>()) {
                writeln!(acq, "{start},{},{},{},{}", p.prn, p.delay, p.hz, p.ratio)?;
            }
        }
        return acq.flush();
    }
    let mut archive =
        l5::archive::Writer::create(&dir.join("segments"), l5::archive::DEFAULT_SPAN)?;
    let expected = input.byte_len() / 2;
    let n = l5::process(input, &AtomicBool::new(false), |e| {
        archive.epoch(&e)?;
        for ev in e.events {
            match ev {
                Event::Symbol { .. } => (),
                Event::Search { sample, peak: p } => {
                    writeln!(acq, "{sample},{},{},{},{}", p.prn, p.delay, p.hz, p.ratio)?
                }
                Event::Frame(f) => writeln!(
                    frames,
                    "{},{},{},{},{}",
                    f.start_sample,
                    f.prn,
                    f.message_type,
                    f.next_tow_s,
                    f.bits
                        .iter()
                        .map(|b| char::from(b'0' + b))
                        .collect::<String>()
                )?,
                Event::Prompt(p) => writeln!(
                    prompts,
                    "{},{},{},{},{},{},{},{}",
                    p.sample,
                    p.prn,
                    p.segment,
                    p.doppler_hz,
                    p.cn0_dbhz,
                    p.coherent,
                    p.nh20,
                    p.soft
                )?,
                other => println!("{other:?}"),
            }
        }
        for r in e.channels {
            writeln!(
                epochs,
                "{},{},{},{},{},{},{},{}",
                e.sample,
                r.prn,
                r.segment,
                r.frames,
                r.health.map(|x| x.to_string()).unwrap_or_default(),
                r.ephemeris,
                r.code_time.map(|x| x.sow.to_string()).unwrap_or_default(),
                r.pseudorange_m.map(|x| x.to_string()).unwrap_or_default()
            )?;
        }
        Ok(())
    })?;
    println!("samples={n}");
    for w in [&mut acq, &mut prompts, &mut frames, &mut epochs] {
        w.flush()?;
    }
    archive.finish(expected)
}
