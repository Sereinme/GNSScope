//! QA-only adapter for the unmodified Rust receiver. No UI or archive writes.
use gnss_core::{
    io::IqFormat,
    l2c, l5,
    receiver::{
        CnavConfig, StreamingPvtConfig, StreamingPvtEvent, StreamingPvtRunner, b1i, component, l1c,
    },
    signal::{SignalId, SignalKey},
};
use std::{env, fs::File, hint::black_box, path::Path, sync::atomic::AtomicBool};

#[derive(Default)]
struct Summary {
    samples: u64,
    epochs: u64,
    fixes: u64,
    first: Option<u64>,
}

impl Summary {
    fn epoch(&mut self, sample: u64, fixed: bool) {
        self.samples = sample;
        self.epochs += 1;
        if fixed {
            self.fixes += 1;
            self.first.get_or_insert(sample);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    let path = Path::new(&a[2]);
    let duration: u32 = a[3].parse()?;
    let threads = env::var("RAYON_NUM_THREADS")?.parse()?;
    let mut result = Summary::default();
    let cancel = AtomicBool::new(false);
    match a[1].as_str() {
        "cttc" | "l1ca-sky" => {
            let mut c = if a[1] == "cttc" {
                let mut c = StreamingPvtConfig::cttc_spain_real_data(path);
                c.rinex_nav.explicit_path = Some(path.with_file_name("brdc0940.13n"));
                c.channel_admission.probation_good_epochs = 1;
                c.channel_admission.min_cn0_db_hz = 0.;
                c.channel_admission.min_pll_lock_metric = 0.;
                c
            } else {
                let mut c = StreamingPvtConfig {
                    iq_path: Some(path.to_path_buf()),
                    sample_rate_hz: 10_230_000.,
                    iq_format: IqFormat::Int8,
                    chunk_ms: 20,
                    ..Default::default()
                };
                c.tracking.fs = c.sample_rate_hz;
                c.acquisition_ring_ms = c.acquisition.acq_window_ms;
                c.continuous_pvt.hatch = Some(Default::default());
                c.continuous_pvt.kalman = Some(Default::default());
                c.continuous_pvt.integer_ms_ambiguity = Some(Default::default());
                c.continuous_pvt.wls.raim_max_exclusions = 0;
                c
            };
            c.parallel_worker_threads = Some(threads);
            let per_ms = c.samples_per_ms();
            let ms = if duration == 0 {
                let bytes = if a[1] == "cttc" { 4 } else { 2 };
                (path.metadata()?.len() as usize / bytes).div_ceil(per_ms)
            } else {
                duration as usize
            };
            let mut runner = StreamingPvtRunner::new(c);
            let trace = env::var_os("GNSSCOPE_BENCH_TRACE").is_some();
            let mut last = None;
            if a[1] == "cttc" {
                assert!(!runner.nav_state().ephemeris_catalog.is_empty());
            }
            let summary = runner
                .stream_iq_file_until_ms(ms, |step| {
                    for event in &step.events {
                        if trace && result.first.is_none() {
                            match event {
                                StreamingPvtEvent::NavSubframeDecoded(frame) => eprintln!(
                                    "{} ms G{:02} SF{} HOW {} orbit {}",
                                    step.now_ms,
                                    frame.prn,
                                    frame.subframe_id,
                                    frame.tow_count,
                                    frame.ephemeris.is_some()
                                ),
                                StreamingPvtEvent::PvtOutput(p) => {
                                    let state = (p.quality.n_sats, p.quality.converged);
                                    if last != Some(state) {
                                        last = Some(state);
                                        eprintln!(
                                            "{} ms PVT {} satellites, converged {}",
                                            step.now_ms, state.0, state.1
                                        );
                                    }
                                }
                                _ => (),
                            }
                        }
                        if let StreamingPvtEvent::PvtOutput(p) = event {
                            result.epoch(step.now_ms * per_ms as u64, p.quality.converged);
                        }
                    }
                    black_box(&step);
                })
                .unwrap();
            result.samples = summary.samples_read as u64;
        }
        "s4" => {
            let mut config = CnavConfig::l2c();
            config.duration_ms = duration;
            l2c::process_with_config(path, config, &cancel, |e| {
                result.epoch(e.sample, e.solution.is_some());
                black_box(&e);
            })?;
        }
        "l5-strict" => {
            let mut config = CnavConfig::l5();
            config.duration_ms = duration;
            l5::process_with_config(
                File::open(path)?,
                config,
                l5::HealthPolicy::Strict,
                &cancel,
                |e| {
                    result.epoch(e.sample, e.solution.is_some());
                    black_box(&e);
                    Ok(())
                },
            )?;
        }
        "sjtu" | "l1c-motion" => {
            let bds = a[1] == "sjtu";
            let prns: Vec<u8> = a[4].split(',').map(str::parse).collect::<Result<_, _>>()?;
            let key = if bds {
                SignalKey::b1i(prns[0])
            } else {
                SignalKey::new(SignalId::GpsL1Cd, prns[0])
            };
            let mut cfg = component::Config::new(key.unwrap(), 6_250_000);
            cfg.chunk_samples = 125_000;
            cfg.duration_ms = duration;
            if !bds {
                cfg.if_hz = 95_625.;
                cfg.doppler_max_hz = 4500;
            }
            let iq = File::open(path)?;
            if bds {
                b1i::process(
                    iq,
                    cfg,
                    &prns,
                    true,
                    &cancel,
                    |_, _| Ok(()),
                    |e| {
                        result.epoch(e.sample, e.position.is_some());
                        black_box(&e);
                        Ok(())
                    },
                )?;
            } else {
                l1c::process(
                    iq,
                    cfg,
                    &prns,
                    true,
                    &cancel,
                    |_, _| Ok(()),
                    |e| {
                        result.epoch(e.sample, e.position.is_some());
                        black_box(&e);
                        Ok(())
                    },
                )?;
            }
        }
        _ => return Err("unexpected reference workload".into()),
    }
    println!(
        "{{\"samples\":{},\"epochs\":{},\"fixes\":{},\"first_fix_sample\":{}}}",
        result.samples,
        result.epochs,
        result.fixes,
        result.first.map_or("null".to_string(), |s| s.to_string())
    );
    Ok(())
}
