//! Optional navigation-file source configuration.

use crate::nav::ephemeris::{
    parse_rinex_ephemeris_catalog, parse_rinex_ionosphere_params, EphemerisCatalog, IonoParams,
};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULT_RINEX_NAV_ENV: &str = "GNSSCOPE_RINEX_NAV";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RinexNavSourceKind {
    ExplicitPath,
    Environment,
    Colocated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RinexNavCandidate {
    pub path: PathBuf,
    pub source_kind: RinexNavSourceKind,
    pub source_label: String,
}

#[derive(Debug, Clone)]
pub struct RinexNavConfig {
    pub explicit_path: Option<PathBuf>,
    pub use_environment: bool,
    pub environment_variable: String,
    pub auto_discover_colocated: bool,
    pub colocated_filenames: Vec<String>,
}

impl Default for RinexNavConfig {
    fn default() -> Self {
        Self {
            explicit_path: None,
            use_environment: false,
            environment_variable: DEFAULT_RINEX_NAV_ENV.to_string(),
            auto_discover_colocated: false,
            colocated_filenames: vec![
                "brdc0940.13n".to_string(),
                "BRDC00IGS_R_20130940000_01D_MN.rnx".to_string(),
            ],
        }
    }
}

impl RinexNavConfig {
    pub fn with_explicit_path(path: impl Into<PathBuf>) -> Self {
        Self {
            explicit_path: Some(path.into()),
            ..Default::default()
        }
    }

    pub fn without_environment(mut self) -> Self {
        self.use_environment = false;
        self
    }

    pub fn candidates_for_iq_path(&self, iq_path: &Path) -> Vec<RinexNavCandidate> {
        let mut candidates = Vec::new();
        if let Some(path) = self.explicit_path.clone() {
            candidates.push(RinexNavCandidate {
                path,
                source_kind: RinexNavSourceKind::ExplicitPath,
                source_label: "rinex-nav-explicit".to_string(),
            });
        }
        if self.use_environment {
            if let Ok(path) = env::var(&self.environment_variable) {
                candidates.push(RinexNavCandidate {
                    path: PathBuf::from(path),
                    source_kind: RinexNavSourceKind::Environment,
                    source_label: "rinex-nav-env".to_string(),
                });
            }
        }
        if self.auto_discover_colocated {
            if let Some(parent) = iq_path.parent() {
                for filename in &self.colocated_filenames {
                    candidates.push(RinexNavCandidate {
                        path: parent.join(filename),
                        source_kind: RinexNavSourceKind::Colocated,
                        source_label: "rinex-nav-colocated".to_string(),
                    });
                }
                for path in discover_colocated_rinex_nav_paths(parent) {
                    if candidates.iter().any(|candidate| candidate.path == path) {
                        continue;
                    }
                    candidates.push(RinexNavCandidate {
                        path,
                        source_kind: RinexNavSourceKind::Colocated,
                        source_label: "rinex-nav-colocated".to_string(),
                    });
                }
            }
        }
        candidates
    }
}

fn discover_colocated_rinex_nav_paths(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_uncompressed_rinex_nav_path(path))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

fn is_uncompressed_rinex_nav_path(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    extension == "nav"
        || extension == "rnx"
        || (extension.len() == 3
            && extension.as_bytes()[..2].iter().all(u8::is_ascii_digit)
            && extension.ends_with('n'))
}

#[derive(Debug, Clone)]
pub struct RinexIonoFallback {
    pub iono: IonoParams,
    pub candidate: RinexNavCandidate,
}

#[derive(Debug, Clone)]
pub struct RinexEphemerisFallback {
    pub catalog: EphemerisCatalog,
    pub candidate: RinexNavCandidate,
}

/// Week identification is independent of navigation fallback. Never select a
/// file by directory order, or read observation data as a navigation catalog.
pub(crate) fn adjacent_week_catalog(iq_path: &Path) -> Option<RinexEphemerisFallback> {
    let directory = iq_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut matches = discover_colocated_rinex_nav_paths(directory)
        .into_iter()
        .filter(|path| {
            let mut header = [0; 80];
            fs::File::open(path)
                .and_then(|mut file| file.read_exact(&mut header))
                .is_ok()
                && header[20] == b'N'
                && header[60..].starts_with(b"RINEX VERSION / TYPE")
                && std::str::from_utf8(&header[..9])
                    .ok()
                    .and_then(|version| version.trim().parse::<f64>().ok())
                    .is_some_and(|v| (2.0..4.0).contains(&v))
        });
    let path = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    // Bound the additional work on an unselected file in the IQ directory.
    const MAX_NAV_BYTES: u64 = 16 * 1024 * 1024;
    let file = fs::File::open(&path).ok()?;
    if file.metadata().ok()?.len() > MAX_NAV_BYTES {
        return None;
    }
    let mut contents = String::new();
    file.take(MAX_NAV_BYTES + 1)
        .read_to_string(&mut contents)
        .ok()?;
    if contents.len() as u64 > MAX_NAV_BYTES {
        return None;
    }
    let catalog = parse_rinex_ephemeris_catalog(&contents);
    (!catalog.is_empty()).then_some(RinexEphemerisFallback {
        catalog,
        candidate: RinexNavCandidate {
            path,
            source_kind: RinexNavSourceKind::Colocated,
            source_label: "rinex-week".into(),
        },
    })
}

#[derive(Debug, Clone)]
pub struct RinexNavCapabilities {
    pub iono: Option<IonoParams>,
    pub ephemeris_catalog: EphemerisCatalog,
    pub candidate: RinexNavCandidate,
}

pub fn load_optional_rinex_iono(
    iq_path: &Path,
    config: &RinexNavConfig,
) -> Option<RinexIonoFallback> {
    config
        .candidates_for_iq_path(iq_path)
        .into_iter()
        .find_map(|candidate| {
            let contents = read_optional_rinex_nav_text(&candidate.path)?;
            let iono = parse_rinex_ionosphere_params(&contents)?;
            Some(RinexIonoFallback { iono, candidate })
        })
}

pub fn load_optional_rinex_ephemeris_catalog(
    iq_path: &Path,
    config: &RinexNavConfig,
) -> Option<RinexEphemerisFallback> {
    load_optional_rinex_nav_capabilities(iq_path, config).map(|fallback| RinexEphemerisFallback {
        catalog: fallback.ephemeris_catalog,
        candidate: fallback.candidate,
    })
}

pub fn load_optional_rinex_nav_capabilities(
    iq_path: &Path,
    config: &RinexNavConfig,
) -> Option<RinexNavCapabilities> {
    config
        .candidates_for_iq_path(iq_path)
        .into_iter()
        .find_map(|candidate| {
            let contents = read_optional_rinex_nav_text(&candidate.path)?;
            let iono = parse_rinex_ionosphere_params(&contents);
            let catalog = parse_rinex_ephemeris_catalog(&contents);
            (iono.as_ref().is_some_and(|iono| iono.valid) || !catalog.is_empty()).then_some(
                RinexNavCapabilities {
                    iono,
                    ephemeris_catalog: catalog,
                    candidate,
                },
            )
        })
}

pub fn read_optional_rinex_nav_text(path: &Path) -> Option<String> {
    if !path.exists() || is_compressed_rinex_nav_path(path) {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn is_compressed_rinex_nav_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            let extension = extension.to_ascii_lowercase();
            extension == "z" || extension == "gz"
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rinex_nav_config_prefers_explicit_then_env_then_colocated() {
        let config = RinexNavConfig {
            explicit_path: Some(PathBuf::from("manual.13n")),
            environment_variable: "GNSSCOPE_TEST_RINEX_NAV_MISSING".to_string(),
            auto_discover_colocated: true,
            colocated_filenames: vec!["brdc0940.13n".to_string()],
            ..Default::default()
        };

        let candidates = config.candidates_for_iq_path(Path::new("data/example/signal.dat"));

        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].source_kind, RinexNavSourceKind::ExplicitPath);
        assert_eq!(candidates[0].path, PathBuf::from("manual.13n"));
        assert_eq!(candidates[1].source_kind, RinexNavSourceKind::Colocated);
        assert!(candidates[1]
            .path
            .ends_with(Path::new("data/example/brdc0940.13n")));
    }

    #[test]
    fn test_rinex_nav_config_can_disable_environment() {
        let config = RinexNavConfig {
            environment_variable: "PATH".to_string(),
            colocated_filenames: Vec::new(),
            ..Default::default()
        }
        .without_environment();

        assert!(config
            .candidates_for_iq_path(Path::new("signal.dat"))
            .is_empty());
    }

    #[test]
    fn test_rinex_nav_config_defaults_to_navigation_message_only() {
        let directory = env::temp_dir().join(format!(
            "gnsscope-rinex-default-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir(&directory).expect("create temporary RINEX directory");
        let iq_path = directory.join("capture.dat");
        fs::write(&iq_path, []).expect("write temporary IQ placeholder");
        fs::write(directory.join("broadcast.rnx"), []).expect("write colocated RINEX placeholder");

        let candidates = RinexNavConfig::default().candidates_for_iq_path(&iq_path);

        let _ = fs::remove_dir_all(&directory);
        assert!(
            candidates.is_empty(),
            "default receiver should derive navigation data from the signal"
        );
    }

    #[test]
    fn test_rinex_nav_config_discovers_standard_colocated_nav_files() {
        let directory = env::temp_dir().join(format!(
            "gnsscope-rinex-discovery-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir(&directory).expect("create temporary RINEX directory");
        let iq_path = directory.join("capture.dat");
        let rinex_path = directory.join("BRDC00IGS_R_20231710000_01D_MN.rnx");
        fs::write(&iq_path, []).expect("write temporary IQ placeholder");
        fs::write(
            &rinex_path,
            "\
     3.04           N: GNSS NAV DATA    M: MIXED            RINEX VERSION / TYPE
GPSA   1.7695E-08  2.2352E-08 -1.1921E-07 -1.1921E-07       IONOSPHERIC CORR
GPSB   1.2288E+05  1.6384E+05 -1.9661E+05 -2.6214E+05       IONOSPHERIC CORR
                                                            END OF HEADER
",
        )
        .expect("write temporary RINEX nav");
        fs::write(directory.join("notes.txt"), []).expect("write unrelated placeholder");
        let config = RinexNavConfig {
            use_environment: false,
            auto_discover_colocated: true,
            colocated_filenames: Vec::new(),
            ..Default::default()
        };

        let candidates = config.candidates_for_iq_path(&iq_path);

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path, rinex_path);
        assert_eq!(candidates[0].source_kind, RinexNavSourceKind::Colocated);

        let loaded = load_optional_rinex_nav_capabilities(&iq_path, &config)
            .expect("discovered colocated RINEX nav should load");
        let _ = fs::remove_dir_all(&directory);
        assert!(loaded.iono.expect("GPS ionosphere should be present").valid);
    }

    #[test]
    fn week_discovery_requires_one_supported_navigation_file_and_ignores_observations() {
        let directory = env::temp_dir().join(format!(
            "gnsscope-rinex-week-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir(&directory).unwrap();
        let iq = directory.join("capture.dat");
        let nav = directory.join("mixed.rnx");
        // Copy one known GPS issue to RINEX 3 after a four-line GLONASS record.
        let mut lines = rinex2_single_ephemeris_fixture().lines().skip(2);
        let mut text = String::from("     3.04           N: GNSS NAV DATA    M: MIXED            RINEX VERSION / TYPE\nEND OF HEADER\nR01 2013 04 04 00 00 00\n    0\n    0\n    0\nG01 2013 04 04 00 00 00");
        text.push_str(&lines.next().unwrap()[22..]);
        for line in lines {
            text.push_str("\n ");
            text.push_str(line);
        }
        fs::write(
            directory.join("obs.rnx"),
            text.replace("N: GNSS NAV DATA", "O: OBSERVATIONS "),
        )
        .unwrap();
        fs::write(directory.join("other.rnx"), text.replace("3.04", "4.00")).unwrap();
        fs::write(directory.join("compressed.nav.gz"), &text).unwrap();
        assert!(adjacent_week_catalog(&iq).is_none());
        fs::write(&nav, text).unwrap();
        let selected = adjacent_week_catalog(&iq).unwrap();
        assert_eq!(selected.candidate.path, nav);
        let gps = &selected.catalog[&1][0];
        let expected = &parse_rinex_ephemeris_catalog(rinex2_single_ephemeris_fixture())[&1][0];
        assert_eq!(gps.week_number, 1734);
        assert!(!gps.week_number_conflict);
        assert_eq!(
            (gps.toe, gps.toc, gps.tow, gps.iodc, gps.iode),
            (
                expected.toe,
                expected.toc,
                expected.tow,
                expected.iodc,
                expected.iode
            )
        );
        assert_eq!(
            (gps.m0, gps.af0, gps.sqrt_a),
            (expected.m0, expected.af0, expected.sqrt_a)
        );
        let second = directory.join("another.nav");
        fs::copy(&nav, &second).unwrap();
        assert!(adjacent_week_catalog(&iq).is_none());
        fs::remove_file(second).unwrap();

        let file = fs::OpenOptions::new().write(true).open(&nav).unwrap();
        file.set_len(16 * 1024 * 1024).unwrap();
        assert!(adjacent_week_catalog(&iq).is_some());
        file.set_len(16 * 1024 * 1024 + 1).unwrap();
        assert!(adjacent_week_catalog(&iq).is_none());
        drop(file);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn test_compressed_rinex_nav_paths_are_optional_not_errors() {
        assert!(is_compressed_rinex_nav_path(Path::new("brdc0940.13n.Z")));
        assert!(is_compressed_rinex_nav_path(Path::new(
            "BRDC00IGS_R_20130940000_01D_MN.rnx.gz"
        )));
        assert!(read_optional_rinex_nav_text(Path::new("brdc0940.13n.Z")).is_none());
    }

    #[test]
    fn test_load_optional_rinex_iono_reads_explicit_uncompressed_file() {
        let path = env::temp_dir().join(format!(
            "gnsscope-rinex-nav-{}-{}.13n",
            std::process::id(),
            fastrand::u64(..)
        ));
        let rinex = "\
     2.10           N: GPS NAV DATA                         RINEX VERSION / TYPE
 0.1212D-07  0.7451D-08 -0.5960D-07 -0.1192D-06          ION ALPHA
 0.9626D+05  0.0000D+00 -0.1966D+06 -0.6554D+05          ION BETA
                                                            END OF HEADER
";
        fs::write(&path, rinex).expect("write temporary RINEX nav");

        let config = RinexNavConfig::with_explicit_path(path.clone()).without_environment();
        let loaded = load_optional_rinex_iono(Path::new("signal.dat"), &config)
            .expect("uncompressed RINEX iono should load");

        let _ = fs::remove_file(&path);
        assert!(loaded.iono.valid);
        assert_eq!(
            loaded.candidate.source_kind,
            RinexNavSourceKind::ExplicitPath
        );
        assert!((loaded.iono.alpha[0] - 0.1212e-7).abs() < 1e-18);
    }

    #[test]
    fn test_load_optional_rinex_ephemeris_catalog_reads_explicit_file() {
        let path = env::temp_dir().join(format!(
            "gnsscope-rinex-nav-eph-{}-{}.13n",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after Unix epoch")
                .as_nanos()
        ));
        let rinex = rinex2_single_ephemeris_fixture();
        fs::write(&path, rinex).expect("write temporary RINEX nav");

        let config = RinexNavConfig::with_explicit_path(path.clone()).without_environment();
        let loaded = load_optional_rinex_ephemeris_catalog(Path::new("signal.dat"), &config)
            .expect("uncompressed RINEX ephemeris should load");

        let _ = fs::remove_file(&path);
        assert_eq!(
            loaded.candidate.source_kind,
            RinexNavSourceKind::ExplicitPath
        );
        assert_eq!(loaded.catalog[&1][0].week_number, 1734);
    }

    #[test]
    fn test_load_optional_rinex_nav_capabilities_accepts_iono_only_file() {
        let path = env::temp_dir().join(format!(
            "gnsscope-rinex-nav-cap-{}-{}.13n",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after Unix epoch")
                .as_nanos()
        ));
        let rinex = "\
     2.10           N: GPS NAV DATA                         RINEX VERSION / TYPE
 0.1212D-07  0.7451D-08 -0.5960D-07 -0.1192D-06          ION ALPHA
 0.9626D+05  0.0000D+00 -0.1966D+06 -0.6554D+05          ION BETA
                                                            END OF HEADER
";
        fs::write(&path, rinex).expect("write temporary RINEX nav");

        let config = RinexNavConfig::with_explicit_path(path.clone()).without_environment();
        let loaded = load_optional_rinex_nav_capabilities(Path::new("signal.dat"), &config)
            .expect("RINEX iono-only capabilities should load");

        let _ = fs::remove_file(&path);
        assert!(loaded.iono.expect("iono should be present").valid);
        assert!(loaded.ephemeris_catalog.is_empty());
    }

    #[test]
    fn test_repository_cttc_brdc_nav_loads_when_present() {
        let repo_brdc = env::var_os("GNSSCOPE_CTTC_IQ")
            .map(|path| PathBuf::from(path).with_file_name("brdc0940.13n"))
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../data/2013_04_04_GNSS_SIGNAL_at_CTTC_SPAIN/brdc0940.13n")
            });
        if !repo_brdc.exists() {
            return;
        }

        let config = RinexNavConfig {
            explicit_path: Some(repo_brdc),
            use_environment: false,
            auto_discover_colocated: false,
            ..Default::default()
        };
        let loaded = load_optional_rinex_nav_capabilities(Path::new("signal.dat"), &config)
            .expect("repository CTTC broadcast nav should load");

        assert!(!loaded.ephemeris_catalog.is_empty());
        assert!(
            loaded
                .ephemeris_catalog
                .values()
                .map(Vec::len)
                .sum::<usize>()
                > 10
        );
    }

    fn rinex2_single_ephemeris_fixture() -> &'static str {
        "\
     2              NAVIGATION DATA                         RINEX VERSION / TYPE
                                                            END OF HEADER
 1 13  4  4  0  0  0.0 0.130245462060D-04 0.329691829393D-11 0.000000000000D+00
    0.660000000000D+02 0.110312500000D+02 0.445589989183D-08-0.129411133012D+01
    0.603497028351D-06 0.170189398341D-02 0.977143645287D-05 0.515370147133D+04
    0.345600000000D+06-0.931322574616D-08-0.462984461481D+00-0.931322574615D-07
    0.960438103656D+00 0.193500000000D+03 0.315473100675D+00-0.795818863336D-08
    0.174292974288D-09 0.100000000000D+01 0.173400000000D+04 0.000000000000D+00
    0.200000000000D+01 0.000000000000D+00 0.838190317154D-08 0.660000000000D+02
    0.338418000000D+06 0.400000000000D+01 0.000000000000D+00 0.000000000000D+00
"
    }
}
