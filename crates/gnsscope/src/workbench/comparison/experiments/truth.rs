use gnss_core::pvt::ecef_to_lla;
use std::{
    io::BufRead,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) type Point = [f64; 3];
pub(super) const WEEK: f64 = 604800.;
pub(super) const GAP: f64 = 2.;

// Lexicographic ordering preserves the receiver's SOW even when two instants
// would round to the same f64 on the absolute plot axis.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(super) struct Gps {
    week: u16,
    sow: f64,
}

pub(super) fn gps(week: u16, sow: f64) -> Option<Gps> {
    (0.0..WEEK).contains(&sow).then_some(Gps { week, sow })
}

impl Gps {
    pub fn parts(self) -> (u16, f64) {
        (self.week, self.sow)
    }
    pub fn from_axis(seconds: f64) -> Option<Self> {
        let week = (seconds / WEEK).floor() as u16;
        gps(week, seconds - f64::from(week) * WEEK)
    }

    pub fn axis(self) -> f64 {
        f64::from(self.week) * WEEK + self.sow
    }

    pub fn since(self, earlier: Self) -> f64 {
        match self.week.cmp(&earlier.week) {
            std::cmp::Ordering::Equal => self.sow - earlier.sow,
            std::cmp::Ordering::Less => -earlier.since(self),
            std::cmp::Ordering::Greater => {
                let whole = self.week - earlier.week - 1;
                f64::from(whole) * WEEK + (WEEK - earlier.sow) + self.sow
            }
        }
    }
}

#[derive(Clone)]
pub(super) enum Truth {
    Static(Point),
    Dynamic(std::sync::Arc<[(Gps, Point)]>),
}

pub(super) fn point(fields: &[&str]) -> Option<Point> {
    let [x, y, z] = fields else { return None };
    let p: Point = [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?];
    let radius = p[0].hypot(p[1]).hypot(p[2]);
    (radius.is_finite() && radius > 0.).then_some(p)
}

impl Truth {
    // A single XYZ row (optional header) or strictly ordered GPS-tagged rows.
    pub(super) fn read(reader: impl BufRead, cancel: &AtomicBool) -> Result<Self, usize> {
        let mut rows = Vec::new();
        let mut stationary = None;
        let mut first = true;
        let mut dynamic = None;
        for (i, line) in reader.lines().enumerate() {
            let n = i + 1;
            if cancel.load(Ordering::Relaxed) {
                return Err(n);
            }
            let line = line.map_err(|_| n)?;
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() {
                continue;
            }
            let fields: Vec<_> = line.split(',').map(str::trim).collect();
            if first {
                first = false;
                if fields == ["x_m", "y_m", "z_m"] {
                    continue;
                }
                if fields.len() != 3 {
                    let mut columns = std::collections::BTreeMap::new();
                    for (i, &name) in fields.iter().enumerate() {
                        if name.is_empty() || columns.insert(name, i).is_some() {
                            return Err(n);
                        }
                    }
                    let indices = ["gps_week", "gps_sow", "x_m", "y_m", "z_m"]
                        .map(|name| columns.get(name).copied());
                    let [Some(w), Some(s), Some(x), Some(y), Some(z)] = indices else {
                        return Err(n);
                    };
                    dynamic = Some((fields.len(), [w, s, x, y, z]));
                    continue;
                }
            }
            if let Some((width, indices)) = dynamic {
                if fields.len() != width {
                    return Err(n);
                }
                let [w, s, x, y, z] = indices.map(|i| fields[i]);
                let t = gps(w.parse().map_err(|_| n)?, s.parse().map_err(|_| n)?).ok_or(n)?;
                if rows.last().is_some_and(|&(prev, _)| prev >= t) {
                    return Err(n);
                }
                rows.push((t, point(&[x, y, z]).ok_or(n)?));
            } else if stationary.is_none() {
                stationary = Some(point(&fields).ok_or(n)?)
            } else {
                return Err(n);
            }
        }
        if !rows.is_empty() {
            Ok(Self::Dynamic(rows.into()))
        } else {
            stationary.map(Self::Static).ok_or(1)
        }
    }

    pub(super) fn at(&self, time: Option<Gps>) -> Option<Point> {
        match self {
            Self::Static(p) => Some(*p),
            Self::Dynamic(rows) => {
                let time = time?;
                let i = rows.partition_point(|r| r.0 < time);
                let &(b, q) = rows.get(i)?;
                if b == time {
                    return Some(q);
                }
                let &(a, p) = rows.get(i.checked_sub(1)?)?;
                let span = b.since(a);
                if span > GAP {
                    return None;
                }
                let u = time.since(a) / span;
                Some(std::array::from_fn(|k| p[k] + (q[k] - p[k]) * u))
            }
        }
    }
}

pub(super) fn enu(p: Point, origin: Point) -> Point {
    let [lat, lon, _] = ecef_to_lla(origin);
    let (s, c) = lat.sin_cos();
    let (a, b) = lon.sin_cos();
    let [x, y, z] = std::array::from_fn(|i| p[i] - origin[i]);
    [
        -a * x + b * y,
        -s * (b * x + a * y) + c * z,
        c * (b * x + a * y) + s * z,
    ]
}
