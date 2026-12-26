//! An offline experiment report. The small input recipe is separate from the
//! computed results. Reproduction reads only the recipe and local snapshots.
use super::*;
use crate::l2c::Number;
use report::{PLOTS, Report};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek};
use std::path::Path;

mod html;
#[cfg(test)]
mod tests;

const SCHEMA: &str = "GNSScope.experiment.v1";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const OPTIONS: paper::Options = paper::Options {
    style: paper::Style {
        monochrome: false,
        bold: false,
        hide_grid: false,
    },
    width: 2400,
    height: 1500,
    x: None,
    y: None,
};
const RECIPE: &str = "<script type=\"application/json\" id=\"gnsscope-recipe\">";
const HEADER_LIMIT: u64 = 256 * 1024;

fn hex_digest(bytes: [u8; 32]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(64);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

// A library copied from another platform can contain either path separator.
// Keep the directory out of both the visible report and its JSON blocks.
fn report_source(source: &Source) -> Source {
    match source {
        Source::File { path, format } => Source::File {
            path: path
                .to_string_lossy()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .into(),
            format: *format,
        },
        _ => source.clone(),
    }
}

#[derive(Serialize, Deserialize)]
struct RunKey {
    id: i64,
    started_at_ms: i64,
    samples: usize,
    source: String,
    declared_origin: Option<FileOrigin>,
    snapshot_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Reference {
    Baseline,
    Static { ecef_m: [Number; 3] },
    Trajectory { rows: usize, points_sha256: String },
}

#[derive(Serialize, Deserialize)]
struct Recipe {
    schema: String,
    version: String,
    language: Language,
    runs: Vec<RunKey>,
    baseline_id: i64,
    gps: bool,
    // Preserve the entered endpoints independently of clipping to the shared
    // interval and serde_json's default floating point conversion.
    requested_window_s: Option<[Number; 2]>,
    prn: Option<u8>,
    require_cl: bool,
    reference: Reference,
}

impl Recipe {
    fn new(
        p: &Prefs,
        r: &Report,
        records: &[Record],
        language: Language,
        cancel: &AtomicBool,
    ) -> io::Result<Self> {
        let reference = match &r.truth {
            None => Reference::Baseline,
            Some(truth::Truth::Static(x)) => Reference::Static {
                ecef_m: x.map(Number),
            },
            Some(truth::Truth::Dynamic(points)) => {
                let mut digest = Sha256::new();
                for (time, xyz) in points.iter() {
                    check(cancel)?;
                    let (week, sow) = time.parts();
                    digest.update(week.to_le_bytes());
                    digest.update(sow.to_le_bytes());
                    for v in xyz {
                        digest.update(v.to_le_bytes());
                    }
                }
                Reference::Trajectory {
                    rows: points.len(),
                    points_sha256: hex_digest(digest.finalize().into()),
                }
            }
        };
        let runs = records
            .iter()
            .zip(&r.rows)
            .zip(&p.ids)
            .map(|((rec, row), &id)| RunKey {
                id,
                started_at_ms: rec.started_at,
                samples: rec.samples,
                source: report_source(&rec.source).name(),
                declared_origin: p
                    .declared
                    .get(&id)
                    .copied()
                    .filter(|_| matches!(rec.source, Source::File { .. }) && !row.simulated),
                snapshot_sha256: hex_digest(row.snapshot.sha256),
            })
            .collect();
        Ok(Self {
            schema: SCHEMA.into(),
            version: VERSION.into(),
            language,
            runs,
            baseline_id: p.base.ok_or_else(|| io::Error::other("No baseline"))?,
            gps: p.gps,
            requested_window_s: p.window.map(|w| w.map(Number)),
            prn: p.prn,
            require_cl: p.require_cl,
            reference,
        })
    }

    fn read(file: &std::fs::File) -> crate::archive::Result<Self> {
        let mut header = BufReader::new(file.take(HEADER_LIMIT));
        let mut line = String::new();
        header.read_line(&mut line)?;
        if !line.starts_with("<!doctype html>") {
            return Err("Expected a GNSScope HTML report".into());
        }
        line.clear();
        header.read_line(&mut line)?;
        let raw = line
            .trim_end()
            .strip_prefix(RECIPE)
            .and_then(|v| v.strip_suffix("</script>"))
            .ok_or("Missing or oversized experiment recipe")?;
        let recipe: Self = serde_json::from_str(raw)?;
        if recipe.schema != SCHEMA || recipe.version != VERSION {
            return Err(format!("Expected {SCHEMA} from GNSScope {VERSION}").into());
        }
        Ok(recipe)
    }
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

#[derive(Default)]
struct Plot {
    lines: Vec<Envelope>,
    coverage: Vec<Value>,
}

// Count every epoch before drawing. Read each indexed window once for all
// metrics and only materialize one figure's drawing primitives at a time.
fn plots(
    r: &Report,
    p: &Prefs,
    runs: &[Identity],
    cancel: &AtomicBool,
) -> io::Result<[Plot; PLOTS]> {
    let origin = r.gps_bounds.and_then(|[(w, s), _]| truth::gps(w, s));
    let mut plots: [Plot; PLOTS] = Default::default();
    for (i, row) in r.rows.iter().enumerate() {
        let bucket = row
            .publications
            .max(row.raw.len())
            .div_ceil(OPTIONS.width as usize)
            .max(1);
        let mut lines: [Envelope; PLOTS] = Default::default();
        let mut coverage: [paper::Coverage; PLOTS] = Default::default();
        let mut n = 0usize;
        let mut values = Vec::with_capacity(1);
        visit(r, p, i, false, cancel, |epoch| {
            for (k, line) in lines.iter_mut().enumerate() {
                values.clear();
                epoch.append(k, p, origin, false, &mut values);
                let value = &values[0];
                coverage[k].add(value, false);
                if n.is_multiple_of(bucket) {
                    line.flush();
                }
                line.add(n, value);
            }
            n += 1;
            Ok(())
        })
        .map_err(|e| io::Error::new(e.kind(), format!("#{} · {e}", p.ids[i])))?;
        for (k, mut line) in lines.into_iter().enumerate() {
            line.flush();
            plots[k].lines.push(line);
            plots[k]
                .coverage
                .push(coverage[k].series(&label(k, p, runs, i), i, false));
        }
    }
    Ok(plots)
}

pub(in super::super) fn write(
    out: &mut dyn Write,
    p: &Prefs,
    r: &Report,
    records: &[Record],
    language: Language,
    cancel: &AtomicBool,
) -> io::Result<()> {
    check(cancel)?;
    if records.len() != p.ids.len() || r.rows.len() != p.ids.len() {
        return Err(io::Error::other("Incomplete experiment selection"));
    }
    let recipe = Recipe::new(p, r, records, language, cancel)?;
    let runs: Vec<_> = records
        .iter()
        .zip(&r.rows)
        .zip(&p.ids)
        .map(|((rec, row), &id)| {
            let source = report_source(&rec.source);
            Identity {
                id: Some(id),
                name: source.name(),
                settings: rec.settings,
                source,
                simulated: row.simulated,
            }
        })
        .collect();
    let plots = plots(r, p, &runs, cancel)?;
    html::render(out, &recipe, p, r, &runs, plots, cancel)
}

pub(in super::super) fn control(s: &State, t: Theme, r: &Arc<Report>) -> El {
    let report = r.clone();
    paper::report_control(s, t, move |s| {
        let p = s.experiments.prefs.clone();
        let records: Vec<_> = p
            .ids
            .iter()
            .filter_map(|&id| s.records.iter().find(|v| v.id == id).cloned())
            .collect();
        let language = s.ui.language;
        let report = report.clone();
        paper::Export::Stream(Box::new(move |out, _, cancel| {
            write(out, &p, &report, &records, language, cancel)
        }))
    })
}

pub(crate) fn recompute(args: Vec<PathBuf>) -> Result<(), String> {
    if !(2..=3).contains(&args.len()) {
        return Err(
            "Usage: gnsscope --recompute-report INPUT.html OUTPUT.html [TRAJECTORY.csv]".into(),
        );
    }
    let db = Archive::existing().map_err(|e| e.to_string())?;
    rebuild(&db, &args[0], &args[1], args.get(2).cloned()).map_err(|e| e.to_string())
}

fn rebuild(
    db: &Archive,
    input: &Path,
    output: &Path,
    csv: Option<PathBuf>,
) -> crate::archive::Result<()> {
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(std::ffi::OsStr::new("html")))
    {
        return Err("Expected an .html output path".into());
    }
    if output.try_exists()? {
        return Err("Output already exists. Choose a new .html file.".into());
    }
    let mut original = std::fs::File::open(input)?;
    let recipe = Recipe::read(&original)?;
    let reference = match (&recipe.reference, csv) {
        (Reference::Baseline, None) => Input::None,
        (Reference::Static { ecef_m }, None) => {
            let [x, y, z] = ecef_m.map(|v| v.0);
            let radius = x.hypot(y).hypot(z);
            if radius == 0. || !radius.is_finite() {
                return Err("Invalid ECEF reference".into());
            }
            Input::Static([x, y, z])
        }
        (Reference::Trajectory { .. }, Some(path)) => Input::File(path, 1),
        (Reference::Trajectory { .. }, None) => {
            return Err("Supply the original GPS trajectory CSV".into());
        }
        _ => return Err("Only a trajectory report accepts a CSV".into()),
    };
    let mut p = Prefs {
        ids: recipe.runs.iter().map(|key| key.id).collect(),
        base: Some(recipe.baseline_id),
        gps: recipe.gps,
        window: recipe.requested_window_s.map(|w| w.map(|v| v.0)),
        prn: recipe.prn,
        require_cl: recipe.require_cl,
        declared: Default::default(),
    };
    if !p.ready(reference != Input::None)
        || p.ids.len() > LIMIT
        || !p.ids.contains(&recipe.baseline_id)
        || p.ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != p.ids.len()
        || p.prn.is_some_and(|v| !(1..=32).contains(&v))
    {
        return Err("Invalid report selection".into());
    }
    let (available, _) = db.list_records()?;
    let mut records = Vec::new();
    for key in &recipe.runs {
        let mut matches = available.iter().filter(|v| {
            eligible(v)
                && v.started_at == key.started_at_ms
                && v.samples == key.samples
                && report_source(&v.source).name() == key.source
        });
        let record = matches
            .clone()
            .find(|v| v.id == key.id)
            .or_else(|| {
                let one = matches.next()?;
                matches.next().is_none().then_some(one)
            })
            .ok_or_else(|| format!("Missing or ambiguous run #{}", key.id))?;
        records.push(record.clone());
    }
    // Library IDs may change on import. Keep original labels on the new report.
    let mut local = p.clone();
    local.ids = records.iter().map(|rec| rec.id).collect();
    local.base = p
        .ids
        .iter()
        .position(|&id| id == recipe.baseline_id)
        .map(|i| local.ids[i]);
    let before = local.clone();
    local.normalize(&records);
    if local != before {
        return Err("Incompatible runs, clock, interval or channel filter".into());
    }
    let q = Request {
        prefs: local,
        settings: records.iter().map(|v| v.settings).collect(),
        input: reference,
        cancel: Arc::default(),
    };
    let r = Cache::default()
        .compute(db, &q)
        .map_err(|e| ui::error(recipe.language, e))?
        .ok_or("Empty comparison")?;
    for (key, row) in recipe.runs.iter().zip(&r.rows) {
        if key.snapshot_sha256 != hex_digest(row.snapshot.sha256) {
            return Err(format!("Snapshot mismatch for run #{}", key.id).into());
        }
        // An author declaration uses the original report ID. It has no effect
        // on the computation, including when the local library renumbered runs.
        if let Some(origin) = key.declared_origin {
            p.declared.insert(key.id, origin);
        }
    }
    let parent = output
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut out = BufWriter::new(file.as_file_mut());
        write(&mut out, &p, &r, &records, recipe.language, &q.cancel)?;
        out.flush()?;
    }
    original.rewind()?;
    file.as_file_mut().rewind()?;
    if original.metadata()?.len() != file.as_file().metadata()?.len() {
        return Err("Report differs from recomputed results or reference".into());
    }
    let (mut a, mut b) = ([0u8; 16384], [0u8; 16384]);
    loop {
        let n = original.read(&mut a)?;
        if n == 0 {
            break;
        }
        file.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Err("Report differs from recomputed results or reference".into());
        }
    }
    file.as_file().sync_all()?;
    file.persist_noclobber(output)?;
    Ok(())
}
