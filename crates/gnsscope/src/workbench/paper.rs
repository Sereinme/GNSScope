//! Export an immutable measurement selection, independently of display theme and LOD.
use super::*;
use crate::{Settings, config::Signal};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
pub(super) mod batch;
mod panel;
mod raster;
mod scene;
mod vector;
pub(crate) use panel::Panel;
pub(super) use panel::{comparison_tray, report_control, tray, tray_parts};
pub(super) use scene::thermal;
#[cfg(test)]
mod tests;

pub(super) type Job = Box<dyn FnOnce() -> Document + Send>;
type StreamJob = Box<dyn FnOnce(&mut dyn Write, Options, &AtomicBool) -> io::Result<()> + Send>;
pub(super) enum Export {
    Figure(Job),
    Stream(StreamJob),
    Batch(batch::Plan),
}
pub(super) type Range = [f64; 2];
#[derive(Clone, Copy, Default)]
pub(super) struct Stamp {
    pub sample: u64,
    pub elapsed: f64,
    pub gps: Option<(u16, f64)>,
}
#[derive(Default)]
pub(super) struct Datum {
    pub stamp: Stamp,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub power: Option<f64>,
    pub bin: Option<usize>,
    pub prn: Option<u8>,
    pub split: bool,
    // Tracking epochs between scheduled fixes are not failed PVT attempts.
    pub between_fixes: bool,
    pub status: &'static str,
    pub ecef: Option<[f64; 3]>,
    pub iq: Option<[f32; 2]>,
}
impl Datum {
    fn status(&self, heat: bool) -> &'static str {
        if !self.status.is_empty() {
            self.status
        } else if self.x.is_none() || self.y.is_none() || (heat && self.power.is_none()) {
            "missing"
        } else {
            "observed"
        }
    }
}

#[derive(Clone)]
pub(super) struct Identity {
    pub id: Option<i64>,
    pub name: String,
    pub source: Source,
    pub settings: Settings,
    pub simulated: bool,
}
impl Identity {
    pub fn current(s: &State) -> Self {
        let id = s.completed_run_id();
        let source = s.displayed_source().cloned().unwrap_or(Source::Demo);
        let name = id
            .and_then(|i| s.projects.run_name(i))
            .map(str::to_owned)
            .unwrap_or_else(|| source.name());
        Self {
            id,
            name,
            source,
            settings: s.shown_settings(),
            simulated: s
                .display_run()
                .and_then(|r| r.epochs.get(s.cursor()))
                .is_some_and(|e| e.telemetry.simulated),
        }
    }
    pub fn component(&self) -> &'static str {
        match self.settings.signal {
            Signal::L1 => "L1 C/A",
            Signal::L2c => "L2C CM+CL",
            Signal::L5 => "L5 Q5 pilot / I5 data",
            Signal::Cm => "L2C CM",
            Signal::B1i => "B1I D1 / D2",
            Signal::L1c => "L1CD / L1CP",
        }
    }
    pub(super) fn provenance(&self) -> &'static str {
        if self.simulated || matches!(self.source, Source::Demo) {
            "simulated"
        } else if matches!(self.source, Source::Reference | Source::Zero) {
            "synthetic_iq"
        } else {
            "file_unverified"
        }
    }
    pub(super) fn metadata(&self) -> Value {
        let mut info = json!({
            "id":self.id,"name":self.name,"constellation":if self.settings.bds(){"BDS"}else{"GPS"},"signal":self.settings.signal.title(),
            "component":self.component(),"source":self.source.name(),"encoding":self.source.format(),
            "source_kind":self.provenance(),"settings":self.settings
        });
        // Missing policy means strict. Keep previously exported reports reproducible.
        if self.settings.l5() && !self.settings.l5_health_policy.strict() {
            info["l5_health_policy"] = json!(self.settings.l5_health_policy);
            info["research_only"] = json!(true);
        }
        info
    }
}
pub(super) struct Curve {
    pub run: usize,
    pub label: String,
    pub rows: Vec<Datum>,
    // Input observations of a reduced series belong in CSV, never on its trace.
    pub raw_only: bool,
}
pub(super) struct Heat {
    pub step: f64,
    pub height: f64,
    pub limits: Range,
}
pub(super) struct Document {
    pub title: String,
    pub x: &'static str,
    pub y: &'static str,
    pub clock: &'static str,
    pub runs: Vec<Identity>,
    pub curves: Vec<Curve>,
    pub baseline: Option<i64>,
    pub heat: Option<Heat>,
    pub equal: bool,
    pub details: Value,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Style {
    pub monochrome: bool,
    pub bold: bool,
    pub hide_grid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Options {
    pub width: u32,
    pub height: u32,
    pub x: Option<Range>,
    pub y: Option<Range>,
    pub style: Style,
}
pub(super) struct Csv<'a> {
    pub runs: &'a [Identity],
    pub x: &'static str,
    pub y: &'static str,
    pub clock: &'static str,
    pub baseline: Option<i64>,
    pub heat: bool,
}
impl Document {
    pub(super) fn select(&mut self, options: Options) {
        // Coordinate limits clip the figure. Only independent time/frequency
        // bounds select rows. Keep missing coordinates and all EN trajectory rows.
        for c in &mut self.curves {
            c.rows.retain(|d| {
                if self.equal {
                    return true;
                }
                within(d.x, options.x) && (self.heat.is_none() || within(d.y, options.y))
            });
        }
    }
    pub(super) fn csv(&self, w: &mut impl Write) -> io::Result<()> {
        let csv = Csv {
            runs: &self.runs,
            x: self.x,
            y: self.y,
            clock: self.clock,
            baseline: self.baseline,
            heat: self.heat.is_some(),
        };
        csv.header(w)?;
        for c in &self.curves {
            csv.curve(w, c, None)?;
        }
        Ok(())
    }
}
impl Csv<'_> {
    pub fn header(&self, w: &mut dyn Write) -> io::Result<()> {
        writeln!(
            w,
            "run_id,constellation,signal,component,source_kind,prn,series,role,time_basis,sample,elapsed_s,gps_week,gps_sow,bin,x,x_unit,y,y_unit,power_dbfs,status,break_before,ecef_x_m,ecef_y_m,ecef_z_m,prompt_i,prompt_q,baseline_id"
        )
    }
    pub fn curve(&self, w: &mut dyn Write, c: &Curve, limits: Option<Range>) -> io::Result<usize> {
        let mut count = 0;
        let r = &self.runs[c.run];
        let role = if c.raw_only { "input" } else { "trace" };
        for d in &c.rows {
            if !within(d.x, limits) {
                continue;
            }
            count += 1;
            let a = d.stamp;
            let gps = a.gps;
            let xyz = d.ecef.map(|v| v.map(Some)).unwrap_or_default();
            let iq =
                d.iq.map(|v| v.map(|x| Some(f64::from(x))))
                    .unwrap_or_default();
            writeln!(
                w,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                num(r.id),
                if r.settings.bds() { "BDS" } else { "GPS" },
                r.settings.signal.title(),
                r.component(),
                r.provenance(),
                num(d.prn),
                c.label,
                role,
                self.clock,
                a.sample,
                a.elapsed,
                num(gps.map(|p| p.0)),
                num(gps.map(|p| p.1)),
                num(d.bin),
                num(d.x),
                self.x,
                num(d.y),
                if c.raw_only && self.y == "Residual RMS (m)" {
                    "Signed residual (m)"
                } else if c.raw_only && self.x == "Code delay (chip)" {
                    "Signed component (receiver units)"
                } else {
                    self.y
                },
                num(d.power),
                d.status(self.heat),
                d.split,
                num(xyz[0]),
                num(xyz[1]),
                num(xyz[2]),
                num(iq[0]),
                num(iq[1]),
                num(self.baseline)
            )?;
        }
        Ok(count)
    }
}
#[derive(Default)]
pub(super) struct Coverage {
    pub count: usize,
    counts: std::collections::BTreeMap<&'static str, usize>,
    prns: std::collections::BTreeSet<u8>,
    breaks: usize,
    first: Option<Stamp>,
    last: Option<Stamp>,
}
impl Coverage {
    pub fn add(&mut self, d: &Datum, heat: bool) {
        self.count += 1;
        *self.counts.entry(d.status(heat)).or_default() += 1;
        self.prns.extend(d.prn);
        self.breaks += usize::from(d.split);
        if self.first.is_none_or(|s| d.stamp.sample < s.sample) {
            self.first = Some(d.stamp);
        }
        if self.last.is_none_or(|s| d.stamp.sample >= s.sample) {
            self.last = Some(d.stamp);
        }
    }
    pub fn series(&self, name: &str, run: usize, raw: bool) -> Value {
        let bounds = [self.first, self.last].map(|s| {
            s.map(|d| json!({"sample":d.sample,"elapsed_s":d.elapsed,"gps_week_sow":d.gps}))
        });
        json!({"name":name,"run_index":run,"input_only":raw,"samples":self.count,"status":self.counts,"prns":self.prns,"breaks":self.breaks,"time_bounds":bounds})
    }
}

impl Document {
    pub(super) fn report(&self, o: Options) -> Value {
        let curves = self
            .curves
            .iter()
            .map(|c| {
                let mut coverage = Coverage::default();
                for d in &c.rows {
                    coverage.add(d, self.heat.is_some());
                }
                coverage.series(&c.label, c.run, c.raw_only)
            })
            .collect();
        self.report_with(o, curves)
    }
    pub(super) fn report_with(&self, o: Options, curves: Vec<Value>) -> Value {
        let runs: Vec<_> = self.runs.iter().map(Identity::metadata).collect();
        json!({"schema":"GNSScope.figure.v1","version":env!("CARGO_PKG_VERSION"),"title":self.title,"runs":runs,"series":curves,"baseline_id":self.baseline,"time_basis":self.clock,"x_unit":self.x,"y_unit":self.y,"power_unit":self.heat.as_ref().map(|_|"dBFS/bin"),"x_limits":o.x,"y_limits":o.y,"size_px":[o.width,o.height],"dpi":300,"style":o.style,"selection":self.details,"missing_policy":"not_sampled = no observation at this snapshot, missing = unavailable value, break_before = segment boundary. Empty fields are not zero. No uniform resampling.","timing":"Elapsed = sample / archived sample rate. Elapsed alignment does not establish synchronization. Absolute matching requires complete corrected GPS week and SOW. No cross-frequency fusion.","source_note":"file_unverified may include synthetic IQ. Simulation cannot be inferred from file names."})
    }
}
pub(super) fn within(v: Option<f64>, limits: Option<Range>) -> bool {
    v.zip(limits).is_none_or(|(x, [a, b])| (a..=b).contains(&x))
}
fn num(v: Option<impl ToString>) -> String {
    v.map_or_else(String::new, |n| n.to_string())
}

fn save(path: &Path, format: &str, mut doc: Document, options: Options) -> io::Result<()> {
    doc.select(options);
    if doc.curves.iter().all(|c| c.rows.is_empty()) {
        return Err(io::Error::other("Empty interval"));
    }
    publish(path, &AtomicBool::new(false), |out| {
        write_document(&doc, format, options, out)
    })
}
fn write_document(
    doc: &Document,
    format: &str,
    options: Options,
    mut out: &mut dyn Write,
) -> io::Result<()> {
    match format {
        "csv" => doc.csv(&mut out)?,
        "json" => serde_json::to_writer_pretty(&mut out, &doc.report(options))?,
        _ => render(doc, format, options, out)?,
    }
    Ok(())
}
pub(super) fn render(
    doc: &Document,
    format: &str,
    options: Options,
    mut out: &mut dyn Write,
) -> io::Result<()> {
    let scene = scene::layout(doc, options)?;
    match format {
        "svg" => vector::svg(&scene, &mut out),
        "pdf" => vector::pdf(&scene, &mut out),
        "png" => raster::png(&scene, &mut out),
        _ => Err(io::Error::other("Unknown format")),
    }
}
fn publish(
    path: &Path,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut io::BufWriter<&std::fs::File>) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (tmp, file) = loop {
        let temp = parent.join(format!(
            ".gnsscope-figure-{}-{}.part",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        if temp == path {
            continue;
        }
        match std::fs::File::create_new(&temp) {
            Ok(f) => break (temp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let write = (|| -> io::Result<()> {
        let mut out = io::BufWriter::new(&file);
        write(&mut out)?;
        out.flush()?;
        file.sync_all()?;
        if cancel.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    })();
    drop(file);
    let published = write.and_then(|_| std::fs::rename(&tmp, path));
    if published.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    published
}
