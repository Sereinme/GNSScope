//! Exercise the public configuration paths, including real loss and re-entry.
use gnss_core::{l2c, l2cm, l5, receiver::CnavConfig};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    sync::atomic::AtomicBool,
};

#[test]
fn invalid_grids_fail_before_reading_input() {
    let cancel = AtomicBool::new(false);
    for mut cfg in [CnavConfig::l2c(), CnavConfig::l5()] {
        cfg.doppler_step_hz = 0;
        assert_eq!(
            l2c::process_with_config(Path::new("missing"), cfg, &cancel, |_| unreachable!())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            l5::process_with_config(
                io::empty(),
                cfg,
                l5::HealthPolicy::Strict,
                &cancel,
                |_| unreachable!()
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

#[test]
#[ignore = "requires LabSat 4 L5"]
fn l5_selected_prn_retry_after_failed_search() {
    let ms = l5::FS as usize / 1000;
    let mut bytes = vec![0; 2 * ms * 3219];
    File::open("../../data/labsat4/File_L5.dat")
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
    bytes[2 * ms * 500..2 * ms * 1250].fill(0);
    for retry_ms in [1000, 2000] {
        let mut cfg = CnavConfig {
            prn: 28,
            duration_ms: 3217,
            retry_ms,
            ..CnavConfig::l5()
        };
        cfg.search.doppler_max_hz = 500;
        let mut locks = vec![];
        let mut losses = 0;
        let end = l5::process_with_config(
            &bytes[..],
            cfg,
            l5::HealthPolicy::Strict,
            &AtomicBool::new(false),
            |e| {
                assert!(e.solution.is_none() && e.channels.iter().all(|c| c.prn == 28));
                for evt in e.events {
                    match evt {
                        l5::Event::Search { peak, .. } => assert_eq!(peak.prn, 28),
                        l5::Event::Lock {
                            sample,
                            prn,
                            segment,
                        } => locks.push((sample / l5::FS, prn, segment)),
                        l5::Event::Loss { .. } => losses += 1,
                        _ => (),
                    }
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(end, 3217 * ms as u64);
        assert_eq!(losses, 1);
        assert_eq!(locks, [(0, 28, 0), (1 + u64::from(retry_ms) / 1000, 28, 1)]);
    }
}

#[test]
#[ignore = "requires LabSat 4 L2C"]
fn l2c_selected_prn_window_and_loop_changes() {
    let input = Path::new("../../data/labsat4/File_L2C.dat");
    let mut cfg = CnavConfig {
        prn: 28,
        duration_ms: 627,
        ..CnavConfig::l2c()
    };
    cfg.search.doppler_max_hz = 500;
    let run = |c| {
        let mut epochs = vec![];
        l2c::process_with_config(input, c, &AtomicBool::new(false), |e| {
            assert!(e.solution.is_none() && e.channels.len() == 1 && e.channels[0].prn == 28);
            epochs.push(e);
        })
        .unwrap();
        assert_eq!(epochs.len(), 4);
        let last = epochs.pop().unwrap();
        assert_eq!(last.sample, 627 * l2cm::SAMPLE_RATE / 1000);
        assert_eq!(last.sample, last.processed_samples);
        last.channels[0].clone()
    };
    let default = run(cfg);
    for i in 0..4 {
        let mut edited = cfg;
        match i {
            0 => edited.loops.dll_gain = 0.15,
            1 => edited.loops.carrier_gain = 0.35,
            2 => edited.loops.tap_radius_samples = 2,
            _ => edited.loops.cn0_alpha = 0.5,
        }
        let other = run(edited);
        assert!(other.locked && other.cl_locked);
        assert_eq!(other.ratio, default.ratio);
        match i {
            0 | 2 => assert_ne!(other.sample, default.sample),
            1 => assert_ne!(other.doppler_hz, default.doppler_hz),
            _ => {
                assert_ne!(other.cn0_dbhz, default.cn0_dbhz);
                assert_eq!(other.sample, default.sample);
            }
        }
    }
}
