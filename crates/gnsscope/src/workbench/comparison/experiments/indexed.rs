//! L5 comparisons keep a locator, never a run-length list of channel observations.
use super::{
    Run,
    data::{Sample, Series},
    report,
};
use crate::l2c::{Snapshot, open_l5};
use std::{
    collections::BTreeSet,
    io,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub archive: u64,
    pub end: u64,
    pub step: u64,
    pub rate: u64,
    pub v01: bool,
}

#[test]
fn window_bounds_keep_one_sample_tail_separate_at_a_non_native_rate() {
    let rate = 61_380_000;
    let step = rate / 1000 * 140;
    let end = 23 * step + 1;
    let window = Window {
        archive: 1,
        end,
        rate,
        step,
        v01: false,
    };
    let full = (end - 1) as f64 / rate as f64;
    let tail = end as f64 / rate as f64;
    assert_eq!(window.bounds([full, full]), (22 * step, end - 1));
    assert_eq!(window.bounds([tail, tail]), (end - 1, end));
    assert_eq!(window.bounds([3., tail]), (21 * step, end));
    assert_eq!(window.bounds([2.94, 3.08]), (20 * step, 22 * step));
    assert_eq!(window.series().end, tail);
}
impl Window {
    pub fn new(run: &Run) -> Option<Self> {
        let s = run.l2c.as_ref()?;
        if !s.l5 {
            return None;
        }
        Some(Self {
            archive: s.archive_id?,
            end: run.samples as u64,
            step: s.step(),
            rate: s.rate(),
            v01: s.is_l5_v01(),
        })
    }
    pub fn gap(self) -> f64 {
        self.step as f64 / self.rate as f64 * 1.6
    }
    pub fn series(self) -> Series {
        Series {
            index: Some(self),
            end: self.end as f64 / self.rate as f64,
            gap: self.gap(),
            fix_gap: self.gap(),
            ..Default::default()
        }
    }
    // Find the first/last publication by comparing exactly the same quotients
    // as the statistics code. A rounded seconds * FS may miss a boundary.
    fn bounds(self, [a, b]: report::Window) -> (u64, u64) {
        let partition = |t: f64, inclusive: bool| {
            let (mut lo, mut hi) = (0, self.end.div_ceil(self.step));
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let seconds = ((mid + 1) * self.step).min(self.end) as f64 / self.rate as f64;
                if seconds < t || (inclusive && seconds == t) {
                    lo = mid + 1
                } else {
                    hi = mid
                }
            }
            (lo * self.step).min(self.end)
        };
        (partition(a, false), partition(b, true))
    }
    pub fn visit(
        self,
        window: report::Window,
        prn: Option<u8>,
        cancel: &AtomicBool,
        prns: &mut BTreeSet<u8>,
        mut emit: impl FnMut(&Sample),
    ) -> io::Result<usize> {
        self.try_visit(window, prn, cancel, prns, |s| {
            emit(s);
            Ok(())
        })
    }
    pub fn try_visit(
        self,
        window: report::Window,
        prn: Option<u8>,
        cancel: &AtomicBool,
        prns: &mut BTreeSet<u8>,
        mut emit: impl FnMut(&Sample) -> io::Result<()>,
    ) -> io::Result<usize> {
        let mut reader = open_l5(self.archive)?;
        let invalid = || io::Error::other("Invalid L5 comparison window");
        if reader.samples() != self.end || reader.step() != self.step || reader.rate() != self.rate
        {
            return Err(invalid());
        }
        let (from, through) = self.bounds(window);
        if from >= through {
            return Ok(0);
        }
        let mut previous = from;
        let mut count = 0;
        let mut check = Snapshot {
            l5: true,
            rate_hz: Some(self.rate),
            output_ms: Some((self.step / (self.rate / 1000)) as u32),
            archive_id: Some(self.archive),
            ..Default::default()
        };
        // The archive validates a requested range before the first callback.
        // Bound that preflight too, so a superseding seek can cancel promptly.
        while previous < through {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let stop = (previous + self.step * 150).min(through);
            reader.visit(previous, stop, |sample, bytes| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if sample != (previous + self.step).min(self.end) {
                    return Err(invalid());
                }
                check.epochs.clear();
                check.epochs.push(serde_json::from_slice(bytes)?);
                let epoch = &check.epochs[0];
                if epoch.sample != sample || !check.valid(sample) {
                    return Err(invalid());
                }
                emit(&Sample::cnav(
                    epoch,
                    self.rate as f64,
                    prn,
                    false,
                    true,
                    prns,
                ))?;
                previous = sample;
                count += 1;
                Ok(())
            })?;
            if previous != stop {
                return Err(invalid());
            }
        }
        Ok(count)
    }
}
