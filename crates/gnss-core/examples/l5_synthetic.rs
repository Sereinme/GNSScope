//! Continuous synthetic IQ stress test. One stationary pilot and alternating
//! data symbols. No recording, ephemeris, or navigation truth is used.
use gnss_core::{
    l5::{
        self,
        archive::{Reader, Writer, DEFAULT_SPAN},
        FS, NH10, NH20,
    },
    signal::SignalId,
};
use std::{
    io::{self, Read},
    path::PathBuf,
    sync::atomic::AtomicBool,
};

struct Wave {
    cycle: Vec<u8>,
    offset: usize,
}
impl Read for Wave {
    fn read(&mut self, mut dst: &mut [u8]) -> io::Result<usize> {
        let n = dst.len();
        while !dst.is_empty() {
            let k = dst.len().min(self.cycle.len() - self.offset);
            dst[..k].copy_from_slice(&self.cycle[self.offset..self.offset + k]);
            dst = &mut dst[k..];
            self.offset = (self.offset + k) % self.cycle.len();
        }
        Ok(n)
    }
}
fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("directory"));
    let seconds: u64 = args
        .next()
        .expect("seconds")
        .parse()
        .expect("integer duration");
    let [i, q] = [SignalId::GpsL5I, SignalId::GpsL5Q].map(|id| l5::code(id, 7).unwrap());
    let mut cycle = Vec::new();
    for (ms, nh) in NH20.into_iter().enumerate() {
        for (&data, &pilot) in i.iter().zip(&q) {
            let a = data * NH10[ms % 10] * if ms < 10 { 16 } else { -16 };
            let b = pilot * nh * 16;
            for _ in 0..3 {
                cycle.extend([a as u8, b as u8]);
            }
        }
    }
    let input = Wave { cycle, offset: 0 }.take(seconds * FS * 2);
    let mut writer = Writer::create(&dir, DEFAULT_SPAN)?;
    let mut count = 0;
    let n = l5::process(input, &AtomicBool::new(false), |e| {
        assert!(e.solution.is_none());
        assert_eq!(e.channels.len(), 1, "cross-correlation false lock");
        assert!(e
            .events
            .iter()
            .all(|event| !matches!(event,l5::Event::Lock{prn,..} if *prn!=7)));
        let c = e
            .channels
            .iter()
            .find(|c| c.prn == 7)
            .expect("synthetic pilot");
        assert_eq!((c.segment, c.frames), (0, 0));
        count = c.symbols;
        writer.epoch(&e)
    })?;
    assert!(count.abs_diff(seconds * 100) <= 4);
    writer.finish(n)?;
    let mut r = Reader::open(&dir)?;
    let mut epochs = 0;
    r.visit(0, n, |_, _| {
        epochs += 1;
        Ok(())
    })?;
    assert_eq!(epochs, seconds * 5);
    println!("synthetic IQ sample_count={n} seconds={seconds} epochs={epochs} symbols={count}");
    Ok(())
}
