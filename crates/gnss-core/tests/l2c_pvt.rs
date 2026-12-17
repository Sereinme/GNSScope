use gnss_core::{l2c, l2cm::SAMPLE_RATE};
use std::{io, path::Path, sync::atomic::AtomicBool};

#[test]
fn pre_cancelled_never_opens_input() {
    let err = l2c::process(Path::new(""), &AtomicBool::new(true), |_| {
        panic!("cancelled")
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
}

#[test]
#[ignore = "requires LabSat L2C IQ, set L2C_IQ to override path"]
fn causal_standalone_file() {
    let path =
        std::env::var_os("L2C_IQ").unwrap_or_else(|| "../../data/labsat4/File_L2C.dat".into());
    let mut last = 0;
    let mut fixes = 0;
    let mut velocities = 0;
    let mut warmup = false;
    l2c::process(Path::new(&path), &AtomicBool::new(false), |e| {
        assert!(e.sample > last && e.sample <= e.processed_samples);
        assert!(e.sample - last <= SAMPLE_RATE / 5);
        last = e.sample;
        assert!(e.channels.windows(2).all(|s| s[0].prn < s[1].prn));
        for s in &e.channels {
            assert!(s.sample.round() + SAMPLE_RATE as f64 / 50.0 <= e.sample as f64);
            if let Some(m) = s.measurement {
                assert!(s.ephemeris && s.locked && s.frames >= 3);
                assert_eq!(m.receive_time_sow, e.receiver_time.unwrap().sow);
                assert!(s.transmit_time.is_some());
            }
        }
        if let Some(p) = e.solution {
            fixes += 1;
            assert!(e.gps_time.unwrap().week > 1023);
            assert!(p.n_sats >= 4 && p.converged && p.gdop <= 15.0);
            assert!(p.used_prns.iter().all(|&prn| e
                .channels
                .iter()
                .any(|s| s.prn == prn && s.measurement.is_some())));
            if let Some(v) = e.velocity {
                assert_eq!(v.used_prns, p.used_prns);
                velocities += 1;
            }
        } else {
            assert!(e.velocity.is_none() && e.gps_time.is_none());
            warmup |= e.status == "cnav";
        }
    })
    .unwrap();
    assert_eq!(last, std::fs::metadata(path).unwrap().len() / 2);
    assert!(warmup && fixes > 100 && velocities > 100);
}
