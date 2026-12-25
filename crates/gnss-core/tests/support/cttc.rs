//! CTTC Spain capture shared by the real-data diagnostics and streaming tests.
use std::path::PathBuf;

pub fn recording() -> PathBuf {
    if let Some(path) = std::env::var_os("GNSSCOPE_CTTC_IQ") {
        let path = PathBuf::from(path);
        assert!(
            path.is_file(),
            "missing requested CTTC IQ: {}",
            path.display()
        );
        return path;
    }
    const NAME: &str = "2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN";
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data")
        .join(NAME)
        .join(format!("{NAME}.dat"))
}
