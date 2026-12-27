use super::{
    Failure, Prefs,
    data::{Moments, Sample, Series},
    truth::{Gps, Point, Truth, enu},
};
use super::{export, indexed};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const PLOTS: usize = 10;
pub(super) const STATS: usize = 17;
pub(super) type Window = [f64; 2];

// A report uses a single clock. Only the rendered coordinates use total seconds.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Time {
    Elapsed(f64),
    Absolute(Gps),
}
impl Time {
    fn axis(self) -> f64 {
        match self {
            Self::Elapsed(t) => t,
            Self::Absolute(t) => t.axis(),
        }
    }
    fn since(self, other: Self) -> f64 {
        match (self, other) {
            (Self::Elapsed(t), Self::Elapsed(prev)) => t - prev,
            (Self::Absolute(t), Self::Absolute(prev)) => t.since(prev),
            _ => unreachable!("mixed report clocks"),
        }
    }
}

pub(super) struct Report {
    pub truth: Option<Truth>,
    pub gps_bounds: Option<[(u16, f64); 2]>,
    pub window: Window,
    pub rows: Vec<Row>,
    pub prns: BTreeSet<u8>,
    pub origin: Option<Point>,
    pub ranges: [Option<[f64; 4]>; PLOTS],
}
#[derive(Default)]
pub(super) struct Row {
    pub snapshot: crate::archive::SnapshotMetadata,
    pub index: Option<indexed::Window>,
    pub publications: usize,
    pub raw: Vec<super::export::Epoch>,
    pub stats: [Option<f64>; STATS],
    pub plots: [Trace; PLOTS],
    pub timed: usize,
    pub total: usize,
    pub fixes: usize,
    pub matched: usize,
    pub simulated: bool,
}

#[derive(Default)]
pub(super) struct Trace {
    pub points: Vec<(usize, [f64; 2])>,
    segment: usize,
    last: Option<Time>,
    pub range: Option<[f64; 4]>,
}
impl Trace {
    fn push(&mut self, time: Option<Time>, value: Option<[f64; 2]>, gap: f64) {
        let Some((t, [x, y])) = time
            .zip(value)
            .filter(|(_, p)| p.iter().all(|v| v.is_finite()))
        else {
            self.last = None;
            return;
        };
        if self
            .last
            .is_none_or(|prev| t <= prev || t.since(prev) > gap)
        {
            self.segment += 1
        }
        self.last = Some(t);
        self.range = Some(union(self.range, [x, x, y, y]));
        self.points.push((self.segment, [x, y]));
    }
    // Only retain ordered extrema and endpoints for drawing. Segment IDs
    // survive decimation, including breaks shorter than a screen pixel.
    fn compact(&mut self) {
        if self.points.len() <= 2048 {
            return;
        }
        let mut kept = Vec::new();
        for bin in self.points.chunks(self.points.len().div_ceil(512)) {
            let mut ids = vec![0, bin.len() - 1];
            for k in 0..2 {
                let mut lo = 0;
                let mut hi = 0;
                for (i, (_, p)) in bin.iter().enumerate() {
                    if p[k] < bin[lo].1[k] {
                        lo = i
                    }
                    if p[k] > bin[hi].1[k] {
                        hi = i
                    }
                }
                ids.extend([lo, hi]);
            }
            ids.sort_unstable();
            ids.dedup();
            kept.extend(ids.into_iter().map(|i| bin[i]));
        }
        self.points = kept;
    }
}
fn union(old: Option<[f64; 4]>, r: [f64; 4]) -> [f64; 4] {
    old.map_or(r, |p| {
        [
            p[0].min(r[0]),
            p[1].max(r[1]),
            p[2].min(r[2]),
            p[3].max(r[3]),
        ]
    })
}

fn overlap(series: &[&Series], prefs: &Prefs) -> Result<[Time; 2], Failure> {
    let [lo, hi] = prefs.window.unwrap_or([0., f64::INFINITY]);
    if !prefs.gps {
        let end = series.iter().fold(hi, |end, s| end.min(s.end));
        if lo > end || !end.is_finite() {
            return Err(Failure::Overlap);
        }
        return Ok([Time::Elapsed(lo), Time::Elapsed(end)]);
    }
    if let Some(i) = series.iter().position(|s| s.index.is_some()) {
        return Err(Failure::NoGps(prefs.ids[i]));
    }
    let mut start = Gps::from_axis(lo).ok_or(Failure::Overlap)?;
    let mut stop = Gps::from_axis(hi);
    for (i, s) in series.iter().enumerate() {
        let mut times = s.samples.iter().filter_map(|r| r.gps);
        let first = times.next().ok_or(Failure::NoGps(prefs.ids[i]))?;
        let mut end = first;
        for t in times {
            if t <= end {
                return Err(Failure::Order(prefs.ids[i]));
            }
            end = t;
        }
        if first > start {
            start = first;
        }
        if stop.is_none_or(|limit| end < limit) {
            stop = Some(end);
        }
    }
    let stop = stop.filter(|t| *t >= start).ok_or(Failure::Overlap)?;
    Ok([Time::Absolute(start), Time::Absolute(stop)])
}

fn pair(base: &[(Time, Point)], time: Time) -> Option<Point> {
    let i = base.partition_point(|r| r.0 < time);
    let tolerance = match time {
        Time::Absolute(_) => 0.001,
        Time::Elapsed(_) => 1e-9,
    };
    base[i.saturating_sub(1)..(i + 1).min(base.len())]
        .iter()
        .min_by(|a, b| a.0.since(time).abs().total_cmp(&b.0.since(time).abs()))
        .filter(|r| r.0.since(time).abs() <= tolerance)
        .map(|r| r.1)
}

#[cfg(test)]
pub(super) fn build(
    series: &[&Series],
    prefs: &Prefs,
    truth: Option<&Truth>,
) -> Result<Report, Failure> {
    compute(series, prefs, truth, &AtomicBool::new(false))
}
pub(super) fn compute(
    series: &[&Series],
    prefs: &Prefs,
    truth: Option<&Truth>,
    cancel: &AtomicBool,
) -> Result<Report, Failure> {
    let window = overlap(series, prefs)?;
    let inside = |t: Time| t >= window[0] && t <= window[1];
    let clock = |r: &Sample| {
        if prefs.gps {
            r.gps.map(Time::Absolute)
        } else {
            Some(Time::Elapsed(r.elapsed))
        }
    };
    let baseline = series[prefs
        .ids
        .iter()
        .position(|id| Some(*id) == prefs.base)
        .unwrap_or(0)];
    let base: Vec<_> = baseline
        .samples
        .iter()
        .filter_map(|r| clock(r).filter(|&t| inside(t)).zip(r.xyz))
        .collect();
    let origin = base.first().map(|r| r.1).or_else(|| {
        series
            .iter()
            .flat_map(|s| &s.samples)
            .find_map(|r| clock(r).filter(|&t| inside(t)).and(r.xyz))
    });
    let mut report = Report {
        truth: truth.cloned(),
        gps_bounds: match window {
            [Time::Absolute(a), Time::Absolute(b)] => Some([a.parts(), b.parts()]),
            _ => None,
        },
        window: window.map(Time::axis),
        rows: vec![],
        prns: BTreeSet::new(),
        origin,
        ranges: [None; PLOTS],
    };
    for (i, s) in series.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Library);
        }
        let mut row = Row {
            snapshot: s.snapshot.clone(),
            index: s.index,
            simulated: s.simulated,
            ..Default::default()
        };
        if let Some(index) = s.index {
            let mut moments = [Moments::default(); 10];
            let mut attempts = 0;
            let reference = truth.and_then(|t| t.at(None));
            let mut stream = Stream::new(
                report.window,
                report.origin,
                reference,
                prefs.prn,
                index.gap(),
            );
            row.publications = index
                .visit(report.window, prefs.prn, cancel, &mut report.prns, |r| {
                    let epoch = stream.push(r);
                    if let Some(n) = r.locks {
                        moments[0].add(n)
                    }
                    moments[1].merge(r.cn);
                    if r.pvt {
                        attempts += 1;
                        row.add_fix(&mut moments, r, epoch.delta);
                    }
                })
                .map_err(|_| Failure::Segments(prefs.ids[i]))?;
            report.origin = stream.origin;
            row.plots = stream.plots;
            row.summarize(moments, attempts);
            if attempts == 0 {
                row.stats[6] = None;
            }
            if moments[2].n == 0 {
                row.stats[15] = None;
            }
            if moments[1].n == 0 {
                row.stats[16] = None;
            }
            report.append(row);
            continue;
        }
        report.prns.extend(&s.prns);
        let mut peak: Option<f64> = None;
        if !prefs.gps {
            let mut scans = 0usize;
            let mut hits = 0usize;
            for a in s.scans.iter().filter(|a| inside(Time::Elapsed(a.at))) {
                scans += usize::from(a.count);
                hits += usize::from(a.detected);
                if a.peak.is_finite() {
                    peak = Some(peak.map_or(a.peak, |v| v.max(a.peak)))
                }
            }
            if scans > 0 {
                row.stats[0] = Some(scans as f64);
                row.stats[1] = Some(hits as f64)
            }
        }
        let mut moments = [Moments::default(); 10];
        let mut attempts = 0;
        for r in &s.samples {
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Library);
            }
            if r.height.is_some() {
                row.total += 1;
                row.timed += usize::from(r.gps.is_some())
            }
            let time = clock(r);
            if time.is_some_and(|t| !inside(t)) {
                continue;
            }
            if prefs.gps && !r.pvt {
                continue;
            }
            let gap = if prefs.gps { s.fix_gap } else { s.gap };
            let segments: [usize; PLOTS] = std::array::from_fn(|k| row.plots[k].segment);
            let axis = time.map(Time::axis);
            for (i, v) in [r.locks, r.cn.mean()].into_iter().enumerate() {
                row.plots[i].push(time, axis.zip(v).map(|(x, y)| [x, y]), gap)
            }
            if time.is_some() {
                let mut epoch = super::export::Epoch::new(r, prefs.prn.is_some());
                for (k, trace) in row.plots[..2].iter().enumerate() {
                    epoch.split[k] = trace.segment != segments[k]
                }
                row.raw.push(epoch);
                if let Some(x) = r.peak {
                    peak = Some(peak.map_or(x, |v| v.max(x)))
                }
                if let Some(x) = r.locks {
                    moments[0].add(x)
                }
                moments[1].merge(r.cn);
            }
            if !r.pvt {
                continue;
            }
            let residual = if prefs.prn.is_some() {
                r.residual.mean()
            } else {
                r.residual.rms()
            };
            for (i, v) in [residual, r.height, r.speed, r.pdop]
                .into_iter()
                .enumerate()
            {
                row.plots[2 + i].push(time, axis.zip(v).map(|(x, y)| [x, y]), s.fix_gap)
            }
            let xy = r.xyz.zip(origin).map(|(p, o)| {
                let [e, n, _] = enu(p, o);
                [e, n]
            });
            row.plots[9].push(time, xy, s.fix_gap);
            let delta = time.zip(r.xyz).and_then(|(t, p)| {
                let q = match truth {
                    Some(truth) => truth.at(r.gps),
                    None => pair(&base, t),
                }?;
                Some(enu(p, q)).filter(|v| v.iter().all(|x| x.is_finite()))
            });
            for i in 0..3 {
                row.plots[6 + i].push(time, axis.zip(delta).map(|(x, d)| [x, d[i]]), s.fix_gap)
            }
            if time.is_none() {
                continue;
            }
            attempts += 1;
            if let Some(epoch) = row.raw.last_mut() {
                epoch.xy = xy;
                epoch.delta = delta;
                for (k, trace) in row.plots.iter().enumerate().skip(2) {
                    epoch.split[k] = trace.segment != segments[k]
                }
            }
            row.add_fix(&mut moments, r, delta);
        }
        row.stats[2] = peak;
        row.summarize(moments, attempts);
        report.append(row);
    }
    Ok(report)
}
impl Row {
    fn add_fix(&mut self, moments: &mut [Moments; 10], r: &Sample, delta: Option<Point>) {
        self.fixes += usize::from(r.height.is_some());
        moments[2].merge(r.residual);
        for (i, x) in [r.height, r.speed, r.pdop].into_iter().enumerate() {
            if let Some(v) = x {
                moments[3 + i].add(v)
            }
        }
        if let Some([e, n, u]) = delta {
            self.matched += 1;
            for (i, x) in [e, n, u, e.hypot(n).hypot(u)].into_iter().enumerate() {
                moments[6 + i].add(x)
            }
        }
    }
    fn summarize(&mut self, moments: [Moments; 10], attempts: usize) {
        let row = self;
        row.stats[3] = moments[0].mean();
        row.stats[4] = moments[1].mean();
        row.stats[5] = moments[2].rms();
        row.stats[6] = Some(row.fixes as f64);
        row.stats[7] = (attempts > 0).then(|| row.fixes as f64 * 100. / attempts as f64);
        for i in 0..3 {
            row.stats[8 + i] = moments[3 + i].mean();
            row.stats[11 + i] = moments[6 + i].rms()
        }
        row.stats[14] = moments[9].rms();
        row.stats[15] = Some(moments[2].n as f64);
        row.stats[16] = Some(moments[1].n as f64);
    }
}
impl Report {
    pub fn static_reference(&self) -> Option<Point> {
        self.truth.as_ref()?.at(None)
    }

    fn append(&mut self, mut row: Row) {
        for (i, trace) in row.plots.iter_mut().enumerate() {
            if row.index.is_none() {
                trace.compact();
            }
            if let Some(r) = trace.range {
                self.ranges[i] = Some(union(self.ranges[i], r))
            }
        }
        self.rows.push(row);
    }
}

// At most six ordered points per time column (endpoints and both extrema
// of each coordinate). Segment IDs survive even a gap inside a column.
#[derive(Default)]
struct Column {
    start: usize,
    slot: usize,
}
impl Column {
    fn add(
        &mut self,
        trace: &mut Trace,
        slot: usize,
        time: Time,
        point: Option<[f64; 2]>,
        gap: f64,
    ) {
        if self.slot != slot {
            self.start = trace.points.len();
            self.slot = slot;
        }
        trace.push(Some(time), point, gap);
        let bin = &mut trace.points[self.start..];
        if bin.len() <= 6 {
            return;
        }
        let mut selected = [0; 6];
        selected[5] = bin.len() - 1;
        for k in 0..2 {
            let mut lo = 0;
            let mut hi = 0;
            for (i, (_, p)) in bin.iter().enumerate() {
                if p[k] < bin[lo].1[k] {
                    lo = i;
                }
                if p[k] > bin[hi].1[k] {
                    hi = i;
                }
            }
            selected[1 + k * 2] = lo;
            selected[2 + k * 2] = hi;
        }
        selected.sort_unstable();
        let mut end = 0;
        for (i, &idx) in selected.iter().enumerate() {
            if i == 0 || idx != selected[i - 1] {
                bin[end] = bin[idx];
                end += 1;
            }
        }
        trace.points.truncate(self.start + end);
    }
}
pub(super) struct Stream {
    plots: [Trace; PLOTS],
    columns: [Column; PLOTS],
    window: Window,
    origin: Option<Point>,
    reference: Option<Point>,
    single: bool,
    gap: f64,
}
impl Stream {
    #[cfg(test)]
    pub fn trace(&self, k: usize) -> &Trace {
        &self.plots[k]
    }
    pub fn new(
        window: Window,
        origin: Option<Point>,
        reference: Option<Point>,
        prn: Option<u8>,
        gap: f64,
    ) -> Self {
        Self {
            plots: Default::default(),
            columns: Default::default(),
            window,
            origin,
            reference,
            single: prn.is_some(),
            gap,
        }
    }
    pub fn push(&mut self, r: &Sample) -> export::Epoch {
        let mut epoch = export::Epoch::new(r, self.single);
        if let Some(p) = r.xyz {
            let [e, n, _] = enu(p, *self.origin.get_or_insert(p));
            epoch.xy = Some([e, n]);
            epoch.delta = self
                .reference
                .map(|q| enu(p, q))
                .filter(|v| v.iter().all(|n| n.is_finite()));
        }
        let [a, b] = self.window;
        let slot = (((r.elapsed - a) / (b - a) * 512.) as usize).min(511);
        for (k, trace) in self.plots.iter_mut().enumerate() {
            let before = trace.segment;
            let (x, y) = epoch.coordinate(k, None);
            self.columns[k].add(
                trace,
                slot,
                Time::Elapsed(r.elapsed),
                x.zip(y).map(|(x, y)| [x, y]),
                self.gap,
            );
            epoch.split[k] = trace.segment != before;
        }
        epoch
    }
}
