//! Identical probe for frozen B1 and PERF1. Run via scripts/benchmark-tracking-perf1.py.
use gnss_core::io::{IqFormat, IqReader};
use gnss_core::receiver::{StreamingPvtConfig, StreamingPvtEvent as Event, StreamingPvtRunner};
use num_complex::Complex;
use std::env;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

// Preserve the bit patterns of every tracking field, including signed zero.
fn observe(events: &[Event], digest: &mut DefaultHasher) -> usize {
    let mut count = 0;
    for event in events {
        std::mem::discriminant(event).hash(digest);
        if let Event::TrackingBatch(batch) = event {
            count += batch.len();
            for u in batch {
                let o = &u.output;
                (
                    u.prn,
                    u.now_ms,
                    u.state as u8,
                    o.sample_counter,
                    o.tracking_sample_counter,
                    o.ms_within_bit,
                )
                    .hash(digest);
                for x in [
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
                    digest.write_u64(x.to_bits());
                }
            }
        } else {
            format!("{event:?}").hash(digest);
        }
    }
    count
}

#[test]
#[ignore = "release real IQ tracking comparison"]
fn tracking_perf1() {
    let dataset = env::var("PERF1_DATA").unwrap();
    let labsat = dataset == "labsat4";
    let ms: usize = env::var("PERF1_MS").unwrap().parse().unwrap();
    let warm: usize = env::var("PERF1_WARM").unwrap().parse().unwrap();
    let profile = env::var_os("PERF1_PROFILE").is_some();
    let (mut config, prns) = if labsat {
        let mut c = StreamingPvtConfig {
            sample_rate_hz: 10_230_000.,
            iq_format: IqFormat::Int8,
            ..Default::default()
        };
        c.tracking.fs = c.sample_rate_hz;
        c.acquisition_ring_ms = 10;
        (c, vec![31, 28, 3, 10, 16, 25, 26, 29, 32])
    } else {
        let mut c = StreamingPvtConfig::cttc_spain_real_data(env::var("PERF1_IQ").unwrap());
        c.channel_admission.probation_good_epochs = 1;
        c.channel_admission.min_cn0_db_hz = 0.;
        c.channel_admission.min_pll_lock_metric = 0.;
        (c, vec![1, 11, 17, 20, 32])
    };
    let rate = config.samples_per_ms();
    let mut reader = IqReader::open(env::var("PERF1_IQ").unwrap(), config.iq_format).unwrap();
    // Acquire the first real scan(s) just once. Replay each detection at its
    // original millisecond, including the scan's absolute sample index.
    let end = if labsat { 17 } else { 10 };
    let n = (end + warm + ms) * rate;
    let mut iq = vec![Complex::default(); n];
    assert_eq!(reader.read(&mut iq, n).unwrap(), n);
    let mut initial = StreamingPvtRunner::new(config.clone());
    let mut seeds = vec![];
    for (i, chunk) in iq.chunks_exact(rate).take(end).enumerate() {
        for event in initial.process_stream_samples(chunk, (i * rate) as u64) {
            if let Event::AcquisitionScanCompleted(scan) = event {
                for result in scan.results {
                    if result.detected && prns.contains(&result.prn) {
                        seeds.push((i, result));
                    }
                }
            }
        }
    }
    drop(initial);
    assert_eq!(seeds.len(), prns.len());
    let threads = env::var("PERF1_THREADS").unwrap();
    for thread in threads.split(',') {
        config.parallel_worker_threads = match thread {
            "auto" => None,
            s => Some(s.parse().unwrap()),
        };
        let workers = config.parallel_worker_threads.unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(config.acquisition.max_acq_prns_per_scan.max(4))
        });
        for channels in [1, 2, prns.len()] {
            let mut runner = StreamingPvtRunner::new(config.clone());
            let mut elapsed = Duration::ZERO;
            let mut digest = DefaultHasher::new();
            let mut updates = 0;
            for (i, chunk) in iq.chunks_exact(rate).enumerate() {
                if i < end {
                    for (at, result) in &seeds {
                        if i == *at && prns[..channels].contains(&result.prn) {
                            runner.accept_acquisition(result.clone(), i as u64 + 1);
                        }
                    }
                }
                let timed = i >= end + warm;
                if profile && i == end + warm {
                    runner.enable_timing();
                }
                let start = Instant::now();
                let events = runner.process_tracking_ms(chunk, i as u64 + 1, |_| false, |_| false);
                let span = start.elapsed();
                let count = observe(&events, &mut digest);
                if timed {
                    elapsed += span;
                    updates += count;
                }
            }
            assert_eq!(
                updates,
                channels * ms,
                "{dataset} {thread}: active channel count changed"
            );
            if let Some(timing) = runner.timing() {
                println!("PROFILE {thread} {channels} {timing:?}");
            }
            let (correlator, nav) = runner.timing().map_or((0., 0.), |t| {
                (
                    t.correlator_workers.as_secs_f64(),
                    t.nav_workers.as_secs_f64(),
                )
            });
            println!(
                "PERF1 {thread} {workers} {channels} {updates} {} {correlator} {nav} {:016x}",
                elapsed.as_secs_f64(),
                digest.finish()
            );
        }
    }
}
