//! The June 2023 recording and LabSat 4 are different regression inputs.
use gnss_core::io::{IqFormat, IqReader};
use num_complex::Complex;
use std::io;
use std::path::{Path, PathBuf};

pub const SAMPLES_PER_MS: usize = 10_230;
pub const FS: f64 = (SAMPLES_PER_MS * 1_000) as f64;
pub const DURATION_MS: usize = 130_500;
const FILE_BYTES: u64 = (DURATION_MS * SAMPLES_PER_MS) as u64 * IqFormat::Int8.bytes_per_sample();

pub fn recording() -> PathBuf {
    let path = std::env::var_os("GNSSCOPE_LABSAT_2023_IQ")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../data/202306202155/Data202306202155(2).dat")
        });
    validate(&path, FILE_BYTES)
        .unwrap_or_else(|err| panic!("LabSat 2023 IQ required at {}: {err}", path.display()));
    path
}

pub fn validate(path: &Path, bytes: u64) -> io::Result<()> {
    let file = path.metadata()?;
    if !file.is_file() || file.len() != bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "expected a {bytes}-byte Int8 IQ file, got {} bytes",
                file.len()
            ),
        ));
    }
    Ok(())
}

pub fn check_count(ms: usize, actual: usize) {
    assert!((1..=DURATION_MS).contains(&ms));
    eprintln!("LabSat 2023 · {ms} ms · samples_read={actual}");
    assert_eq!(actual, ms * SAMPLES_PER_MS, "short LabSat 2023 IQ read");
}

pub fn window(path: &Path, ms: usize) -> Vec<Complex<f64>> {
    let mut reader = IqReader::open(path, IqFormat::Int8).expect("open LabSat 2023 IQ");
    assert_eq!(reader.total_samples(), path.metadata().unwrap().len() / 2);
    let count = ms * SAMPLES_PER_MS;
    let mut samples = vec![Complex::default(); count];
    check_count(
        ms,
        reader.read(&mut samples, count).expect("read IQ window"),
    );
    samples
}
