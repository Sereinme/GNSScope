//! Driven by scripts/benchmark-receiver.py. Each process measures one workload.
use gnss_core::acquisition::{PcpsAcquisition, PcpsConfig};
use gnss_core::io::{IqFormat, IqReader};
use gnss_core::receiver::{
    ReceiverChannelState as State, StreamingPvtConfig, StreamingPvtEvent as Event,
    StreamingPvtRunner,
};
use gnss_core::tracking::{DllPllTracking, TrackingConfig};
use num_complex::Complex;
use std::env;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::hint::black_box;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn number(key: &str, default: usize) -> usize {
    let n = env::var(key).map_or(default, |v| v.parse().expect("integer setting"));
    assert!(n > 0, "{key} must be positive");
    n
}

fn input(labsat: bool) -> (StreamingPvtConfig, IqReader) {
    let key = if labsat {
        "GNSSCOPE_LABSAT4_IQ"
    } else {
        "GNSSCOPE_CTTC_IQ"
    };
    let path = PathBuf::from(env::var_os(key).unwrap_or_else(|| panic!("SKIP: set {key}")));
    let mut config = if labsat {
        // Rune Draft defaults for GPS L1 C/A, with no external navigation source.
        let mut c = StreamingPvtConfig {
            iq_path: Some(path.clone()),
            iq_format: IqFormat::Int8,
            sample_rate_hz: 10_230_000.,
            ..Default::default()
        };
        c.tracking.fs = c.sample_rate_hz;
        c.tracking.carrier_aiding = true;
        c.acquisition_ring_ms = c.acquisition.acq_window_ms;
        c.continuous_pvt.hatch = Some(Default::default());
        c.continuous_pvt.kalman = Some(Default::default());
        c.continuous_pvt.integer_ms_ambiguity = Some(Default::default());
        c.continuous_pvt.wls.raim_max_exclusions = 0;
        c
    } else {
        let mut c = StreamingPvtConfig::cttc_spain_real_data(&path);
        c.rinex_nav.explicit_path = Some(path.with_file_name("brdc0940.13n"));
        c.channel_admission.probation_good_epochs = 1;
        c.channel_admission.min_cn0_db_hz = 0.;
        c.channel_admission.min_pll_lock_metric = 0.;
        c
    };
    config.parallel_worker_threads = Some(number("B1_THREADS", 4));
    let reader = IqReader::open(path, config.iq_format).expect("SKIP: cannot open benchmark IQ");
    assert_eq!(
        reader.total_samples(),
        if labsat { 1_121_845_248 } else { 400_000_000 }
    );
    (config, reader)
}

fn window(reader: &mut IqReader, n: usize) -> Vec<Complex<f64>> {
    let mut samples = vec![Complex::default(); n];
    assert_eq!(reader.read(&mut samples, n).unwrap(), n);
    samples
}

#[test]
#[ignore = "release, LabSat 4 L1, 4 PRNs x 81 bins x 10 integrations"]
fn labsat4_pcps() {
    let (c, mut reader) = input(true);
    let samples = window(&mut reader, c.samples_per_ms() * 10);
    let config = PcpsConfig {
        fs: c.sample_rate_hz,
        if_freq: 0.,
        doppler_center_hz: 0.,
        doppler_max: 10_000.,
        doppler_step: 250.,
        coherent_integration_ms: 1.,
        noncoherent_integrations: 10,
        threshold: 3.,
    };
    let mut pcps = PcpsAcquisition::new(config);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(c.parallel_worker_threads.unwrap())
        .build()
        .unwrap();
    let scans = number("B1_SCANS", 3);
    // Zero-based indexes, matching the historical batched benchmark.
    pool.install(move || {
        let mut scan = || pcps.acquire_many_at_sample(&[9, 11, 22, 27], black_box(&samples), 0);
        let reference = scan();
        assert_eq!(reference.len(), 4);
        eprintln!("{config:?} {reference:?}");
        let start = Instant::now();
        for _ in 0..scans {
            black_box(scan());
        }
        let elapsed = start.elapsed().as_secs_f64();
        println!(
            "B1 scans={scans} seconds={elapsed} ms_per_scan={} power_payload_bytes={} samples={}",
            elapsed * 1000. / scans as f64,
            4 * 81 * c.samples_per_ms() * 8,
            samples.len()
        );
    });
}

fn correlator(labsat: bool) {
    let (c, mut reader) = input(labsat);
    let samples = window(&mut reader, c.samples_per_ms());
    let n = number("B1_TRACK_MS", 10_000);
    let config = TrackingConfig {
        fs: c.sample_rate_hz,
        ..Default::default()
    };
    eprintln!("{config:?} G01 7250 Hz, first millisecond repeated, warmup=1000");
    let mut tracker = DllPllTracking::new(0, 7250., 0., config, 0);
    for _ in 0..1000 {
        black_box(tracker.process(black_box(&samples)));
    }
    let start = Instant::now();
    for _ in 0..n {
        black_box(tracker.process(black_box(&samples)));
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "B1 iterations={n} seconds={elapsed} us_per_channel_ms={} samples={}",
        elapsed * 1e6 / n as f64,
        samples.len()
    );
}

#[test]
#[ignore = "release, isolated single-channel correlator"]
fn labsat4_tracking() {
    correlator(true)
}
#[test]
#[ignore = "release, isolated single-channel correlator"]
fn cttc_tracking() {
    correlator(false)
}

// A same-build ordered fingerprint. Keep the hot tracking path allocation-free.
#[derive(Default)]
struct Audit {
    events: DefaultHasher,
    pvt: DefaultHasher,
    locked: [bool; 32],
    trials: usize,
    losses: usize,
    converged: usize,
}
impl Audit {
    fn observe(&mut self, event: &Event) {
        let h = &mut self.events;
        std::mem::discriminant(event).hash(h);
        if let Event::TrackingBatch(updates) = event {
            updates.len().hash(h);
            for u in updates {
                let locked = &mut self.locked[usize::from(u.prn - 1)];
                match u.state {
                    State::Healthy => *locked = true,
                    State::Lost | State::Absent => {
                        if *locked {
                            self.losses += 1;
                        } else {
                            self.trials += 1;
                        }
                        *locked = false;
                    }
                    _ => {}
                }
                (u.prn, u.now_ms, u.state as u8).hash(h);
                let o = &u.output;
                (o.sample_counter, o.tracking_sample_counter, o.ms_within_bit).hash(h);
                for value in [
                    o.prompt.re,
                    o.prompt.im,
                    o.early_mag,
                    o.late_mag,
                    o.code_phase_chips,
                    o.carrier_doppler_hz,
                    o.cn0_db_hz,
                    o.pll_lock_metric,
                    o.rem_code_phase_samples,
                    o.dll_error,
                ] {
                    h.write_u64(value.to_bits());
                }
            }
        } else {
            let text = format!("{event:?}");
            text.hash(h);
            if let Event::PvtOutput(o) = event {
                text.hash(&mut self.pvt);
                self.converged += usize::from(o.quality.converged);
            }
        }
    }
}

fn stream(labsat: bool) {
    let (mut c, mut reader) = input(labsat);
    let mode = env::var("B1_MODE").unwrap_or_else(|_| "serial".into());
    (c.parallel_acquisition, c.parallel_tracking) = match mode.as_str() {
        "serial" => (false, false),
        "acq" => (true, false),
        "track" => (false, true),
        "both" => (true, true),
        _ => panic!("invalid mode"),
    };
    let per_ms = c.samples_per_ms();
    let total = reader.total_samples() as usize;
    let ms = number("B1_MS", total.div_ceil(per_ms));
    assert!(ms <= total.div_ceil(per_ms));
    let expected = total.min(ms * per_ms);
    eprintln!("{c:?}");
    let mut audit = Audit::default();
    let mut audit_time = Duration::ZERO;
    let start = Instant::now();
    let mut runner = StreamingPvtRunner::new(c);
    if !labsat {
        assert!(
            !runner.nav_state().ephemeris_catalog.is_empty(),
            "missing CTTC RINEX"
        );
    }
    reader.enable_timing();
    let setup = start.elapsed();
    runner.enable_timing();
    let mut next = 0;
    let summary = runner
        .stream_iq_reader_until_ms(&mut reader, ms, |step| {
            let begin = Instant::now();
            assert_eq!(step.start_sample_index, next);
            next += step.samples_read as u64;
            assert_eq!(step.state.sample_index, next);
            next.hash(&mut audit.events);
            for event in &step.events {
                audit.observe(event);
            }
            audit_time += begin.elapsed();
        })
        .unwrap();
    let wall = start.elapsed().as_secs_f64();
    assert_eq!(summary.samples_read, expected);
    let counts = summary.event_counts;
    assert!(counts.acquisition_scans_completed > 0 && counts.tracking_updates > 0);
    let t = runner.timing().unwrap();
    let (read, convert) = reader.timing().unwrap();
    let (fix_ms, fix_s) = t
        .first_fix
        .map_or(("null".into(), "null".into()), |(ms, d)| {
            (ms.to_string(), (setup + d).as_secs_f64().to_string())
        });
    let signal = expected as f64 / per_ms as f64 / 1000.;
    let mut state = DefaultHasher::new();
    format!("{:?}", summary.final_state).hash(&mut state);
    eprintln!("{counts:?}");
    println!(
        "B1 raw_observations={} observations_hash={}",
        t.raw_observations,
        t.observation_hash()
    );
    println!(
        "B1 samples={expected} signal_s={signal} full_ms={} tail_samples={} wall_s={wall} realtime={} setup_s={} read_s={} convert_s={}",
        expected/per_ms, expected%per_ms, signal/wall, setup.as_secs_f64(), read.as_secs_f64(), convert.as_secs_f64()
    );
    println!(
        "B1 pcps_s={} tracking_batch_s={} correlator_workers_sum_s={} nav_workers_sum_s={} nav_merge_s={} pvt_s={} snapshot_s={} audit_s={}",
        t.pcps.as_secs_f64(), t.tracking_batch.as_secs_f64(), t.correlator_workers.as_secs_f64(),
        t.nav_workers.as_secs_f64(), t.nav_merge.as_secs_f64(), t.pvt.as_secs_f64(),
        t.snapshot.as_secs_f64(), audit_time.as_secs_f64()
    );
    println!(
        "B1 first_fix_ms={fix_ms} first_fix_wall_s={fix_s} events={} scans={} detections={} updates={} bit_sync={} symbols={} subframes={} epochs={}",
        summary.events_emitted, counts.acquisition_scans_completed, counts.acquisition_detections,
        counts.tracking_updates, counts.bit_sync_updates, counts.nav_symbols, counts.nav_subframes, counts.pvt_outputs
    );
    println!(
        "B1 converged={} trial_stops={} lock_losses={} events_hash={} pvt_hash={} state_hash={} us_per_update={}",
        audit.converged, audit.trials, audit.losses, audit.events.finish(), audit.pvt.finish(), state.finish(),
        t.tracking_batch.as_secs_f64()*1e6/counts.tracking_updates as f64
    );
    assert_eq!(t.first_fix.is_some(), audit.converged > 0);
    if expected == total && !labsat {
        assert!(audit.converged > 0 && counts.nav_subframes > 0);
    }
}

#[test]
#[ignore = "release, LabSat 4 L1 file stream"]
fn labsat4_stream() {
    stream(true)
}
#[test]
#[ignore = "release, CTTC file stream"]
fn cttc_stream() {
    stream(false)
}
