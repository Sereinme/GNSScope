use super::super::matrix::{Scan, relative};
use crate::receiver::Source;
use crate::telemetry::AcqGrid;
use crate::workbench::{Icon, Theme, activate_button, icon_button};
use crate::{State, i18n};
use rune::{El, FileDialogOptions};
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const TITLE: &str = "Export selected PCPS scan as CSV";
const HEADER: &str = "source,prn,window_start_ms,doppler_hz,code_phase_chips,power,relative_db";

pub(super) fn button(t: Theme, scan: &Scan, source: Option<&Source>) -> El {
    let grid = Arc::clone(&scan.grid);
    let max = scan.max;
    let source = source_label(&grid, source);
    let button = icon_button(
        t,
        "acquisition-export-grid",
        TITLE,
        Icon::Export,
        false,
        false,
    );
    activate_button(button, move |s: &mut State, tx| {
        let options = FileDialogOptions {
            title: i18n::translated(s.ui.language, TITLE),
            file_name: Some(file_name(&grid)),
            ..Default::default()
        }
        .filter("CSV", &["csv"]);
        // Keep the exact grid and its provenance while the native dialog is open.
        let grid = Arc::clone(&grid);
        s.save_dialog(tx, options, move |s, result| {
            s.report_export(result, |path| save_csv(path, &grid, max, source));
        });
    })
}

fn source_label(grid: &AcqGrid, source: Option<&Source>) -> &'static str {
    if grid.simulated || matches!(source, Some(Source::Demo)) {
        "simulated"
    } else if matches!(source, Some(Source::Reference | Source::Zero)) {
        "synthetic_iq"
    } else {
        "recording"
    }
}

fn file_name(grid: &AcqGrid) -> String {
    format!("GNSScope-PCPS-G{:02}-{}ms.csv", grid.prn, grid.at_ms)
}

fn save_csv(path: &Path, grid: &AcqGrid, max: f32, source: &str) -> io::Result<()> {
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    // Publish only after the entire CSV has been written, including when replacing a file.
    let (temporary, file) = loop {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let temporary =
            path.with_file_name(format!(".gnsscope-pcps-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let mut writer = BufWriter::new(file);
    let written = write_csv(&mut writer, grid, max, source).and_then(|()| writer.flush());
    drop(writer);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn write_csv(out: &mut impl Write, grid: &AcqGrid, max: f32, source: &str) -> io::Result<()> {
    let AcqGrid { prn, at_ms, .. } = grid;
    writeln!(out, "{HEADER}")?;
    // The validated grid contains ascending, possibly irregular bin centers.
    for (&doppler, row) in grid
        .doppler_hz
        .iter()
        .zip(grid.power.chunks_exact(grid.code_chips.len()))
    {
        for (&code, &power) in grid.code_chips.iter().zip(row) {
            // Widen first so MATLAB doubles recover the stored f32 values exactly.
            write!(
                out,
                "{source},{prn},{at_ms},{:e},{:e},{:e},",
                f64::from(doppler),
                f64::from(code),
                f64::from(power),
            )?;
            match relative(power, max, true) {
                None => writeln!(out, "NaN")?,
                Some(f64::NEG_INFINITY) => writeln!(out, "-Inf")?,
                Some(db) => writeln!(out, "{db}")?,
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> AcqGrid {
        AcqGrid {
            prn: 7,
            at_ms: 1234,
            doppler_hz: vec![-200.1, 75.125],
            code_chips: vec![0.1, 2.25, 1022.875],
            power: vec![f32::from_bits(1), 0.0, 4.0, 16.0, 1.0, 0.5],
            peak_row: 1,
            peak_col: 0,
            simulated: false,
        }
    }

    fn csv(grid: AcqGrid, source: &Source) -> String {
        let scan = Scan::validate(&Arc::new(grid)).unwrap();
        let mut bytes = Vec::new();
        let source = source_label(&scan.grid, Some(source));
        write_csv(&mut bytes, &scan.grid, scan.max, source).unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn preserves_coordinates_and_linear_power_in_doppler_major_order() {
        let grid = grid();
        assert_eq!(file_name(&grid), "GNSScope-PCPS-G07-1234ms.csv");
        let csv = csv(grid.clone(), &Source::Reference);
        let mut lines = csv.lines();
        assert_eq!(
            lines.next(),
            Some("source,prn,window_start_ms,doppler_hz,code_phase_chips,power,relative_db")
        );
        let rows: Vec<_> = lines
            .map(|line| line.split(',').collect::<Vec<_>>())
            .collect();
        assert_eq!(rows.len(), 6);
        for (index, fields) in rows.iter().enumerate() {
            assert_eq!(fields.len(), 7);
            assert_eq!(fields[..3], ["synthetic_iq", "7", "1234"]);
            let number = |column: usize| fields[column].parse::<f64>().unwrap();
            assert_eq!(number(3), f64::from(grid.doppler_hz[index / 3]));
            assert_eq!(number(4), f64::from(grid.code_chips[index % 3]));
            assert_eq!(number(5), f64::from(grid.power[index]));
        }
        assert!(rows[0][6].parse::<f64>().unwrap() < -400.0);
        assert_eq!(rows[1][6], "-Inf");
        assert_eq!(rows[2][6].parse::<f64>().unwrap(), 10.0 * 0.25_f64.log10());
        assert_eq!(rows[3][6], "0");
    }

    #[test]
    fn exports_undefined_relative_db_for_all_zero_grid() {
        let mut grid = grid();
        grid.power.fill(0.0);
        let csv = csv(grid, &Source::Zero);
        assert_eq!(
            csv.lines()
                .skip(1)
                .filter(|line| line.ends_with(",0e0,NaN"))
                .count(),
            6
        );
    }

    #[test]
    fn propagates_write_failures() {
        let mut short_buffer = [0; 1];
        let error =
            write_csv(&mut short_buffer.as_mut_slice(), &grid(), 16.0, "recording").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WriteZero);
    }

    #[test]
    fn marks_simulated_examples_and_omits_recording_path() {
        let recording = Source::File {
            path: "private/input.iq".into(),
            format: gnss_core::io::IqFormat::Int8,
        };
        let mut grid = grid();
        let recorded = csv(grid.clone(), &recording);
        assert!(
            recorded
                .lines()
                .skip(1)
                .all(|line| line.starts_with("recording,"))
        );
        assert!(!recorded.contains("input.iq"));
        assert!(
            csv(grid.clone(), &Source::Demo)
                .lines()
                .skip(1)
                .all(|line| line.starts_with("simulated,"))
        );
        grid.simulated = true;
        assert!(
            csv(grid, &Source::Reference)
                .lines()
                .skip(1)
                .all(|line| line.starts_with("simulated,"))
        );
    }
}
