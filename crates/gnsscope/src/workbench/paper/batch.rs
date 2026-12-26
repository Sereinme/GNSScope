//! One immutable selection per chart. Only the current file is staged on disk.
use super::*;
use serde_json::value::RawValue;
use std::fs;

type Writer = dyn Fn(&mut dyn Write, &str, Options, &AtomicBool) -> io::Result<()> + Send;

pub(in crate::workbench) struct Plot {
    pub slug: &'static str,
    pub keep_axes: [bool; 2],
    pub write: Box<Writer>,
}

pub(in crate::workbench) enum Plan {
    Figure(Job),
    Experiments { all: bool, plots: Vec<Plot> },
}

#[derive(Default, Debug, serde::Serialize, PartialEq)]
pub(super) struct Counts {
    pub saved: usize,
    pub conflict: usize,
    pub failed: usize,
    pub cancelled: usize,
}

#[derive(serde::Serialize)]
struct Figure {
    id: &'static str,
    options: Options,
    // Re-parsing a report into Value can round measurements a second time.
    report: Option<Box<RawValue>>,
}

#[derive(serde::Serialize)]
struct Manifest {
    schema: &'static str,
    version: &'static str,
    scope: &'static str,
    overwrite: bool,
    figures: Vec<Figure>,
    items: Vec<Value>,
    counts: Counts,
}

fn free(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "File already exists",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn publish_new(
    path: &Path,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    free(path)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    {
        let mut out = io::BufWriter::new(temp.as_file_mut());
        write(&mut out)?;
        out.flush()?;
    }
    temp.as_file().sync_all()?;
    if cancel.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    // An intervening save in another process must survive the final rename.
    temp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

impl Plan {
    pub(super) fn run(
        self,
        path: &Path,
        options: Options,
        cancel: &AtomicBool,
    ) -> io::Result<Counts> {
        free(path)?;
        let stem = path
            .file_stem()
            .ok_or_else(|| io::Error::other("Missing batch name"))?;
        let (all, plots) = match self {
            Self::Figure(make) => {
                let mut doc = make();
                doc.select(options);
                let plot = Plot {
                    slug: "figure",
                    keep_axes: [true; 2],
                    write: Box::new(move |out, fmt, opts, _| {
                        if doc.curves.iter().all(|c| c.rows.is_empty()) {
                            return Err(io::Error::other("Empty interval"));
                        }
                        write_document(&doc, fmt, opts, out)
                    }),
                };
                (false, vec![plot])
            }
            Self::Experiments { all, plots } => (all, plots),
        };
        let formats: &[&str] = if all {
            &["svg"]
        } else {
            &["svg", "pdf", "png", "csv", "json"]
        };
        let mut figures = Vec::new();
        let mut items = Vec::new();
        let mut counts = Counts::default();
        for plot in plots {
            let mut opts = options;
            if !plot.keep_axes[0] {
                opts.x = None;
            }
            if !plot.keep_axes[1] {
                opts.y = None;
            }
            let mut report = Vec::new();
            let metadata = if cancel.load(Ordering::Acquire) {
                Err(io::ErrorKind::Interrupted.into())
            } else {
                (plot.write)(&mut report, "json", opts, cancel).and_then(|()| {
                    serde_json::from_slice::<Box<RawValue>>(&report).map_err(io::Error::other)
                })
            };
            for &format in formats {
                let mut filename = stem.to_os_string();
                filename.push(format!("-{}.{format}", plot.slug));
                let dest = path.with_file_name(&filename);
                let result = if cancel.load(Ordering::Acquire) {
                    Err(io::ErrorKind::Interrupted.into())
                } else if let Err(e) = &metadata {
                    Err(io::Error::other(e.to_string()))
                } else {
                    publish_new(&dest, cancel, |out| {
                        if format == "json" {
                            out.write_all(&report)
                        } else {
                            (plot.write)(out, format, opts, cancel)
                        }
                    })
                };
                let status = match &result {
                    Ok(()) => {
                        counts.saved += 1;
                        "saved"
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        counts.conflict += 1;
                        "conflict"
                    }
                    Err(e)
                        if e.kind() == io::ErrorKind::Interrupted
                            && cancel.load(Ordering::Acquire) =>
                    {
                        counts.cancelled += 1;
                        "cancelled"
                    }
                    Err(_) => {
                        counts.failed += 1;
                        "failed"
                    }
                };
                items.push(
                    json!({"figure":plot.slug,"file":filename.to_string_lossy(),"format":format,
                    "status":status,"error":result.err().map(|e|e.to_string())}),
                );
            }
            figures.push(Figure {
                id: plot.slug,
                options: opts,
                report: metadata.ok(),
            });
        }
        let manifest = Manifest {
            schema: "GNSScope.batch.v1",
            version: env!("CARGO_PKG_VERSION"),
            scope: if all {
                "available_experiment_plots"
            } else {
                "current_figure"
            },
            overwrite: false,
            figures,
            items,
            counts,
        };
        // Cancellation stops data files. The final accounting is still useful.
        publish_new(path, &AtomicBool::new(false), |out| {
            serde_json::to_writer_pretty(out, &manifest).map_err(io::Error::other)
        })?;
        Ok(manifest.counts)
    }
}
