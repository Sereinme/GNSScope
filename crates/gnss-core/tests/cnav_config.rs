//! Exercise the public configuration paths, including real loss and re-entry.
use gnss_core::{l2c, l2cm, l5, receiver::CnavConfig};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    sync::atomic::AtomicBool,
};

#[test]
fn input_geometry_and_cancellation_are_checked_before_io() {
    use gnss_core::io::{cnav::CnavInput, IqFormat};
    let missing = Path::new("missing.iq");
    for fifth in [false, true] {
        let cancel = AtomicBool::new(true);
        let input = CnavInput::native(missing, fifth);
        let err = if fifth {
            l5::process_recording(
                missing,
                input,
                CnavConfig::l5(),
                l5::HealthPolicy::Strict,
                &cancel,
                |_| unreachable!(),
            )
            .unwrap_err()
        } else {
            l2c::process_recording(
                missing,
                input,
                CnavConfig::l2c(),
                &cancel,
                |_| unreachable!(),
            )
            .unwrap_err()
        };
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        let guard = if fifth { 10_240_000. } else { 1_033_000. };
        let rate_hz = input.rate_hz * 2;
        for sign in [-1., 1.] {
            let real = CnavInput {
                rate_hz,
                if_hz: guard * sign,
                format: IqFormat::RealInt16,
            };
            let nyquist = rate_hz as f64 / 2.;
            for offset in [guard, nyquist - guard] {
                assert!(CnavInput {
                    if_hz: sign * offset,
                    ..real
                }
                .validate(fifth)
                .is_ok());
            }
            for offset in [0., guard - 1., nyquist - guard + 1., f64::NAN] {
                assert!(CnavInput {
                    if_hz: sign * offset,
                    ..real
                }
                .validate(fifth)
                .is_err());
            }
        }
        assert!(CnavInput {
            rate_hz: rate_hz + 1,
            ..input
        }
        .validate(fifth)
        .is_err());
    }
}

#[test]
#[ignore = "requires LabSat 4 L2C and L5"]
fn measured_grids_share_taps_without_changing_tracking_and_stop_at_cancellation() {
    use gnss_core::receiver::CnavProfile::*;
    use std::sync::atomic::Ordering;
    for fifth in [false, true] {
        let mut cfg = if fifth {
            CnavConfig::l5()
        } else {
            CnavConfig::l2c()
        };
        cfg.duration_ms = 627;
        cfg.prn = 28;
        cfg.search.doppler_max_hz = 500;
        let run = |profile, interrupt| {
            let mut rows = vec![];
            let mut profiles = vec![];
            let config = CnavConfig { profile, ..cfg };
            let cancel = AtomicBool::new(false);
            let mut record = |text, taps| {
                rows.push(text);
                profiles.push(taps);
                if interrupt {
                    cancel.store(true, Ordering::Release);
                }
            };
            let result = if fifth {
                let file = File::open("../../data/labsat4/File_L5.dat").unwrap();
                l5::process_with_config(file, config, l5::HealthPolicy::Strict, &cancel, |mut e| {
                    let taps = std::mem::take(&mut e.channels[0].profile);
                    record(format!("{e:?}"), taps);
                    Ok(())
                })
                .map(|_| ())
            } else {
                l2c::process_with_config(
                    Path::new("../../data/labsat4/File_L2C.dat"),
                    config,
                    &cancel,
                    |mut e| {
                        let taps = std::mem::take(&mut e.channels[0].profile);
                        record(format!("{e:?}"), taps);
                    },
                )
            };
            if interrupt {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
                assert_eq!(rows.len(), 1);
            } else {
                result.unwrap();
                assert_eq!(rows.len(), 4);
            }
            (rows, profiles)
        };
        let (baseline, empty) = run(Off, false);
        assert!(empty.iter().all(Vec::is_empty));
        let (with, narrow) = run(Standard, false);
        assert_eq!(with, baseline);
        let (with, wide) = run(Wide, false);
        assert_eq!(with, baseline);
        let pad = if fifth { 3 } else { 5 };
        for (a, b) in narrow.iter().zip(&wide) {
            assert_eq!(a.len(), if fifth { 7 } else { 21 });
            assert_eq!(b.len(), a.len() + 2 * pad);
            assert_eq!(&b[pad..b.len() - pad], a);
            assert_eq!(a.iter().copied().fold(0., f64::max), 1.);
            assert!(a[a.len() / 2] > 0.65);
        }
        if fifth {
            assert!(CnavConfig {
                profile: Fine,
                ..cfg
            }
            .validate_l5()
            .is_err());
        } else {
            for (profile, coarse) in [(Fine, narrow), (WideFine, wide)] {
                let (with, fine) = run(profile, false);
                assert_eq!(with, baseline);
                for (a, b) in coarse.iter().zip(fine) {
                    assert_eq!(b.len(), a.len() * 2 - 1);
                    let max = b.iter().copied().step_by(2).fold(0., f64::max);
                    assert!(a
                        .iter()
                        .zip(b.iter().step_by(2))
                        .all(|(x, y)| (x - y / max).abs() < 1e-12));
                }
            }
        }
        run(Wide, true);
    }
}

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

#[test]
#[ignore = "requires LabSat 4 L2C and L5"]
fn publication_clock_does_not_move_tracking_or_reveal_a_future_lock() {
    let l2 = Path::new("../../data/labsat4/File_L2C.dat");
    let l5 = Path::new("../../data/labsat4/File_L5.dat");
    let cancel = AtomicBool::new(false);
    for fifth in [false, true] {
        let ms = if fifth { l5::FS } else { l2cm::SAMPLE_RATE } / 1000;
        let mut cfg = if fifth {
            CnavConfig::l5()
        } else {
            CnavConfig::l2c()
        };
        cfg.duration_ms = 3217;
        cfg.prn = 28;
        cfg.search.doppler_max_hz = 500;
        let run = |options: CnavConfig| {
            let mut times = vec![];
            let mut state = vec![];
            let mut events = vec![];
            if fifth {
                l5::process_with_config(
                    File::open(l5).unwrap(),
                    options,
                    l5::HealthPolicy::Strict,
                    &cancel,
                    |e| {
                        if e.sample < 200 * ms {
                            assert!(e.channels.is_empty() && e.events.is_empty());
                        }
                        for event in e.events {
                            events.push(format!("{event:?}"));
                        }
                        times.push(e.sample);
                        if e.sample.is_multiple_of(200 * ms) || e.sample == 3217 * ms {
                            state.push(format!("{:?}", e.channels));
                        }
                        Ok(())
                    },
                )
                .unwrap();
            } else {
                l2c::process_with_config(l2, options, &cancel, |e| {
                    if e.sample < 20 * ms * options.confirmation as u64 {
                        assert!(e.channels.is_empty());
                    }
                    times.push(e.sample);
                    if e.sample.is_multiple_of(200 * ms) || e.sample == 3217 * ms {
                        state.push(format!("{:?}", e.channels));
                    }
                })
                .unwrap();
            }
            let step = u64::from(options.output_ms);
            assert_eq!(
                times,
                (1..=3217u64.div_ceil(step))
                    .map(|n| ms * (n * step).min(3217))
                    .collect::<Vec<_>>()
            );
            assert!(state.last().unwrap().contains("prn: 28"));
            (state, events)
        };
        let (default, original) = run(cfg);
        for output_ms in [20, 140, 460, 3000] {
            let (state, events) = run(CnavConfig { output_ms, ..cfg });
            if output_ms == 20 {
                assert_eq!(state, default);
            }
            assert_eq!(state.last(), default.last());
            assert_eq!(events, original);
        }
        cfg.output_ms = 20;
        if !fifth {
            cfg.confirmation = 7;
        }
        cfg.cn0_window = 4;
        cfg.average_doppler = true;
        let (changed, _) = run(cfg);
        assert_ne!(changed.last(), default.last());
    }
}

#[test]
#[ignore = "requires LabSat 4 L2C and L5"]
fn serial_and_parallel_publications_are_identical_in_both_receivers() {
    let cancel = AtomicBool::new(false);
    for fifth in [false, true] {
        let mut cfg = if fifth {
            CnavConfig::l5()
        } else {
            CnavConfig::l2c()
        };
        cfg.duration_ms = 2249;
        cfg.output_ms = 140;
        cfg.average_doppler = true;
        cfg.cn0_window = 7;
        cfg.search.doppler_max_hz = 1500;
        let run = |cfg| {
            let mut output = vec![];
            if fifth {
                let file = File::open("../../data/labsat4/File_L5.dat").unwrap();
                l5::process_with_config(file, cfg, l5::HealthPolicy::Strict, &cancel, |e| {
                    output.push(format!("{e:?}"));
                    Ok(())
                })
                .unwrap();
            } else {
                l2c::process_with_config(
                    Path::new("../../data/labsat4/File_L2C.dat"),
                    cfg,
                    &cancel,
                    |e| {
                        output.push(format!("{e:?}"));
                    },
                )
                .unwrap();
            }
            assert!(output.last().unwrap().contains("prn: 28"));
            output
        };
        let baseline = run(cfg);
        for (parallel_acquisition, parallel_tracking) in
            [(false, false), (true, false), (false, true)]
        {
            let other = run(CnavConfig {
                parallel_acquisition,
                parallel_tracking,
                ..cfg
            });
            assert_eq!(other.len(), baseline.len());
            for (e, b) in other.iter().zip(&baseline) {
                assert_eq!(e, b);
            }
        }
    }
}

#[test]
fn config_rejects_unusable_output_or_channel_options() {
    for fifth in [true, false] {
        let cfg = if fifth {
            CnavConfig::l5()
        } else {
            CnavConfig::l2c()
        };
        for invalid in [
            CnavConfig {
                output_ms: 0,
                ..cfg
            },
            CnavConfig {
                output_ms: 201,
                ..cfg
            },
            CnavConfig {
                output_ms: 3020,
                ..cfg
            },
            CnavConfig {
                prns_per_scan: 33,
                ..cfg
            },
            CnavConfig {
                cn0_window: 0,
                ..cfg
            },
            CnavConfig {
                min_tracking_cn0: f64::NAN,
                ..cfg
            },
            CnavConfig {
                min_coherence: 0.0,
                ..cfg
            },
            CnavConfig {
                confirmation: 2,
                ..cfg
            },
            CnavConfig {
                loss_periods: 0,
                ..cfg
            },
        ] {
            assert!(if fifth {
                invalid.validate_l5()
            } else {
                invalid.validate_l2c()
            }
            .is_err());
        }
    }
}

#[test]
#[ignore = "requires LabSat 4 L2C and L5"]
fn translated_real_and_complex_inputs_keep_file_time_and_doppler() {
    use gnss_core::io::{cnav::CnavInput, IqFormat};
    use std::fs;
    let cancel = AtomicBool::new(false);
    for fifth in [false, true] {
        let (source, fs, mut cfg) = if fifth {
            ("../../data/labsat4/File_L5.dat", l5::FS, CnavConfig::l5())
        } else {
            (
                "../../data/labsat4/File_L2C.dat",
                l2cm::SAMPLE_RATE,
                CnavConfig::l2c(),
            )
        };
        cfg.prn = 28;
        cfg.output_ms = 140;
        cfg.search.doppler_max_hz = 500;
        let path = std::env::temp_dir().join(format!(
            "gnsscope-cnav-{}-{}.iq",
            std::process::id(),
            fastrand::u64(..)
        ));
        let mut raw = vec![0; (fs / 1000 * 420 + 1) as usize * 2];
        File::open(source).unwrap().read_exact(&mut raw).unwrap();
        let mut reference = None;
        for (format, direction, factor) in [
            (IqFormat::Int8, 0, 1),
            (IqFormat::Int8, 1, 1),
            (IqFormat::Int16, -1, 1),
            (IqFormat::Int16, -1, 2),
            (IqFormat::RealInt8, 1, 2),
            (IqFormat::RealInt16, -1, 2),
        ] {
            let rate_hz = fs * factor;
            let period = if fifth && factor == 1 { 8 } else { 4 };
            let input = CnavInput {
                rate_hz,
                if_hz: rate_hz as f64 * f64::from(direction) / period as f64,
                format,
            };
            let rotations: Vec<_> = (0..period)
                .map(|p| {
                    (std::f64::consts::TAU * p as f64 * f64::from(direction) / period as f64)
                        .sin_cos()
                })
                .collect();
            let len = (rate_hz / 1000 * 420 + 1) as usize;
            let mut bytes = Vec::with_capacity(len * format.bytes_per_sample() as usize);
            for n in 0..len {
                let j = n / factor as usize * 2;
                let (a, b) = (f64::from(raw[j] as i8), f64::from(raw[j + 1] as i8));
                let (s, c) = rotations[n % period];
                let (i, q) = ((a * c - b * s).round() as i8, (a * s + b * c).round() as i8);
                for x in [i, q]
                    .into_iter()
                    .take(if format.is_real() { 1 } else { 2 })
                {
                    if format.is_int16() {
                        bytes.extend_from_slice(&(i16::from(x) * 128).to_le_bytes());
                    } else {
                        bytes.push(x as u8);
                    }
                }
            }
            fs::write(&path, bytes).unwrap();
            let mut times = vec![];
            let mut last = None;
            if fifth {
                let end = l5::process_recording(
                    &path,
                    input,
                    cfg,
                    l5::HealthPolicy::Strict,
                    &cancel,
                    |e| {
                        times.push(e.sample);
                        last = e.channels.first().map(|r| (r.sample, r.doppler_hz));
                        Ok(())
                    },
                )
                .unwrap();
                assert_eq!(end, len as u64);
            } else {
                l2c::process_recording(&path, input, cfg, &cancel, |e| {
                    times.push(e.sample);
                    assert!(e.processed_samples >= e.sample && e.processed_samples <= len as u64);
                    last = e
                        .channels
                        .first()
                        .filter(|r| r.locked)
                        .map(|r| (r.sample, r.doppler_hz));
                })
                .unwrap();
            }
            assert_eq!(
                times,
                [140, 280, 420]
                    .map(|t| t * rate_hz / 1000)
                    .into_iter()
                    .chain([len as u64])
                    .collect::<Vec<_>>()
            );
            let (at, hz) = last.unwrap_or_else(|| panic!("{source} {format:?} lost G28"));
            let at = at / factor as f64;
            let (first, carrier) = *reference.get_or_insert((at, hz));
            assert!(
                (first - at).abs() < 3.,
                "{source} {format:?} {at} vs {first}"
            );
            assert!(
                (carrier - hz).abs() < 4.,
                "{source} {format:?} {hz} vs {carrier}"
            );
        }
        fs::remove_file(path).unwrap();
    }
}
