//! Independent ranges and motion from scripts/l1_dynamic_fixture.py.
use gnss_core::{
    io::{IqFormat, IqReader},
    pvt::{PvtCandidateDisposition, PvtEpochOutput, PvtEpochSolutionKind},
    receiver::{
        AcquisitionScanKind, ChannelHealthObservation, StreamingPvtConfig, StreamingPvtEvent,
        StreamingPvtRunner,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

const FS: u64 = 5_000_000;
const START: f64 = 518_400.;
const C: f64 = 299_792_458.;
type Ecef = [f64; 3];

struct Truth {
    motion: Vec<Ecef>,
    ranges: BTreeMap<(usize, u8), [f64; 2]>,
}

fn rows(path: &Path) -> Vec<Vec<f64>> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| line.split(',').map(|v| v.trim().parse().unwrap()).collect())
        .collect()
}

impl Truth {
    fn read(dir: &Path) -> Self {
        let mut motion = vec![];
        for r in rows(&dir.join("circle.csv")) {
            assert_eq!(r[0], motion.len() as f64 / 10.);
            motion.push([r[1], r[2], r[3]]);
        }
        let mut ranges = BTreeMap::new();
        for r in rows(&dir.join("five.csv")) {
            assert_eq!(r[2], 2190.);
            assert!((r[3] - START - r[0] * 0.1).abs() < 1e-8);
            assert!(ranges
                .insert((r[0] as usize - 1, r[1] as u8), [r[4], r[5]])
                .is_none());
        }
        assert_eq!((motion.len(), ranges.len()), (3000, 14995));
        Self { motion, ranges }
    }

    fn tx(&self, prn: u8, seconds: f64) -> f64 {
        let step = seconds * 10.;
        let [a, b] = self.ranges[&(step as usize, prn)];
        START + seconds - (a + step.fract() * (b - a)) / C
    }

    fn state(&self, seconds: f64) -> (Ecef, Ecef) {
        let step = seconds * 10.;
        let i = step as usize;
        let interpolate =
            |a: Ecef, b: Ecef| std::array::from_fn(|j| a[j] + step.fract() * (b[j] - a[j]));
        // Central differences of the independent 10 Hz ECEF trajectory.
        let velocity = |n: usize| {
            std::array::from_fn(|j| (self.motion[n + 1][j] - self.motion[n - 1][j]) * 5.)
        };
        (
            interpolate(self.motion[i], self.motion[i + 1]),
            interpolate(velocity(i), velocity(i + 1)),
        )
    }
}

fn distance(a: Ecef, b: Ecef) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f64>()
        .sqrt()
}

#[derive(Default, Debug)]
struct Audit {
    fixes: BTreeSet<u64>,
    waiting: BTreeSet<u64>,
    how: usize,
    ranges: usize,
    wraps: usize,
    reacquired: BTreeSet<u8>,
    sync: BTreeSet<u64>,
    max_how_ns: f64,
    max_tx_ns: f64,
    max_position_m: f64,
    max_velocity_mps: f64,
    max_time_ns: f64,
}

impl Audit {
    fn check_fix(
        &mut self,
        p: &PvtEpochOutput,
        second: u64,
        time: f64,
        truth: &Truth,
        filtered: bool,
    ) {
        if !p.quality.converged {
            if p.candidate_statuses[0].disposition == PvtCandidateDisposition::NeedFifthSatellite {
                assert_eq!(p.quality.n_sats, 4);
                assert!(p.velocity.is_none());
                assert!(self.waiting.insert(second));
            }
            return;
        }
        assert_eq!(p.quality.n_sats, 5);
        assert_eq!(p.time.gps_week, None);
        assert_eq!(p.time.utc, None);
        assert_eq!(
            p.time.week_ambiguity,
            Some(gnss_core::pvt::continuous::WeekAmbiguity::Truncated(
                2190 % 1024
            ))
        );
        if filtered {
            assert_eq!(p.solution_kind, PvtEpochSolutionKind::Kalman);
            assert_eq!(p.candidates.len(), 3);
            assert_eq!(
                p.time.receiver_clock_bias_s,
                p.candidates[2].receiver_clock_bias_s
            );
        } else {
            assert_eq!(p.solution_kind, PvtEpochSolutionKind::Raw);
        }
        assert!(self.fixes.insert(second));
        let (x, v) = truth.state(time);
        let pos = distance(x, p.ecef);
        let vel = distance(v, p.velocity.as_ref().expect("velocity").ecef_velocity_mps);
        let dt = (p.time.corrected_gps_time_sow.unwrap() - (START + time)).abs() * 1e9;
        assert!(
            pos < 25. && vel < 0.6 && dt < 100.,
            "at {time} s: {pos} m, {vel} m/s, {dt} ns"
        );
        self.max_position_m = self.max_position_m.max(pos);
        self.max_velocity_mps = self.max_velocity_mps.max(vel);
        self.max_time_ns = self.max_time_ns.max(dt);
    }
}

fn lose_lock(runner: &mut StreamingPvtRunner, ms: u64) {
    let bad = ChannelHealthObservation {
        pll_lock_metric: 0.,
        cn0_db_hz: 0.,
        dll_error_chips: 10.,
        pll_error_cycles: 1.,
        doppler_hz: 0.,
        nav_time_available: false,
        ephemeris_available: false,
    };
    let prns = runner.channels().pvt_eligible_prns();
    assert_eq!(prns.len(), 5);
    for prn in prns {
        for _ in 0..runner.config().channel_admission.lost_bad_epochs {
            runner.observe_tracking(prn, bad, ms);
        }
    }
    assert_eq!(runner.channels().reacquisition_prns().len(), 5);
}

fn run(
    dir: &Path,
    truth: &Truth,
    offset: u64,
    chunk_ms: usize,
    parallel: bool,
    loss: bool,
    filtered: bool,
) -> (u64, u64) {
    let mut cfg = StreamingPvtConfig {
        sample_rate_hz: FS as f64,
        iq_format: IqFormat::Int8,
        chunk_ms,
        parallel_acquisition: parallel,
        parallel_tracking: parallel,
        parallel_worker_threads: Some(4),
        ..Default::default()
    };
    cfg.acquisition.max_acq_prns_per_scan = 32;
    cfg.acquisition.cold_acq_interval_ms = 300_000;
    cfg.acquisition.threshold = 15.; // Suppress noiseless cross-correlation peaks.
    cfg.tracking.fs = cfg.sample_rate_hz;
    cfg.tracking.carrier_aiding = true;
    cfg.tracking.dll_bw = 4.;
    cfg.tracking.pll_bw = 50.;
    cfg.continuous_pvt.integer_ms_ambiguity = Some(Default::default());
    cfg.continuous_pvt.wls.raim_max_exclusions = 0;
    if filtered {
        cfg.continuous_pvt.hatch = Some(Default::default());
        cfg.continuous_pvt.kalman = Some(Default::default());
    }
    assert!(cfg.fixed_prns.is_none() && cfg.acquisition.fixed_prns.is_none());
    assert!(cfg.continuous_pvt.initial_position_lla_rad.is_none());
    let mut reader = IqReader::open(dir.join("five.dat"), cfg.iq_format).unwrap();
    assert_eq!(reader.total_samples(), 1_499_500_000);
    reader.seek_to_sample(offset).unwrap();
    let mut runner = StreamingPvtRunner::new(cfg);
    assert!(runner.nav_state().ephemeris_catalog.is_empty());
    runner.enable_timing();
    let mut audit = Audit::default();
    let mut hash = DefaultHasher::new();
    let mut phases = BTreeMap::<u8, f64>::new();
    let seconds = if loss {
        150
    } else {
        (reader.total_samples() - offset) / FS
    };
    for second in 1..=seconds {
        let time = second as f64 + offset as f64 / FS as f64;
        let summary = runner
            .stream_iq_reader_until_ms(&mut reader, 1000, |step| {
                for e in step.events {
                    if let StreamingPvtEvent::TrackingBatch(updates) = e {
                        for u in updates {
                            assert_eq!(u.output.sample_counter, u.now_ms * (FS / 1000));
                            let phase = u.output.code_phase_chips;
                            if phases
                                .insert(u.prn, phase)
                                .is_some_and(|old| (phase - old).abs() > 511.5)
                            {
                                audit.wraps += 1;
                            }
                            (
                                u.prn,
                                u.now_ms,
                                phase.to_bits(),
                                u.output.carrier_doppler_hz.to_bits(),
                            )
                                .hash(&mut hash);
                        }
                        continue;
                    }
                    format!("{e:?}").hash(&mut hash);
                    match e {
                        StreamingPvtEvent::BitSyncUpdated(s) => {
                            audit.sync.insert(s.now_ms);
                        }
                        StreamingPvtEvent::NavSubframeDecoded(h) => {
                            let edge = (h.rx_sample + offset) as f64 / FS as f64;
                            let dt =
                                (truth.tx(h.prn, edge) - f64::from(h.tow_count) * 6.).abs() * 1e9;
                            assert!(dt < 150., "G{} HOW at {edge}: {dt} ns", h.prn);
                            audit.how += 1;
                            audit.max_how_ns = audit.max_how_ns.max(dt);
                        }
                        StreamingPvtEvent::AcquisitionScanCompleted(scan)
                            if second > 60
                                && scan.scan.plan.kind == AcquisitionScanKind::Reacquisition =>
                        {
                            audit
                                .reacquired
                                .extend(scan.results.iter().filter(|r| r.detected).map(|r| r.prn));
                        }
                        StreamingPvtEvent::PvtOutput(p) => {
                            audit.check_fix(&p, second, time, truth, filtered)
                        }
                        _ => {}
                    }
                }
            })
            .unwrap();
        assert_eq!(summary.samples_read as u64, FS);
        assert_eq!(runner.state_snapshot().sample_index, second * FS);
        if let Some(epoch) = runner.pseudorange_epoch_at_latest_sample() {
            let common = epoch.pseudoranges[0].receive_time_sow;
            for r in epoch.pseudoranges {
                assert_eq!(r.receive_time_sow, common);
                let dt = (truth.tx(r.prn, time) - r.transmit_time_sow).abs() * 1e9;
                assert!(dt < 100., "G{} at {time}: {dt} ns", r.prn);
                audit.max_tx_ns = audit.max_tx_ns.max(dt);
                audit.ranges += 1;
            }
        }
        if loss && second == 60 {
            lose_lock(&mut runner, 60_000);
        }
    }
    let timing = runner.timing().unwrap();
    eprintln!(
        "offset={offset} chunk={chunk_ms} parallel={parallel} loss={loss} filtered={filtered} adjustments={} first={:?} fixes={} waiting={:?} HOW={} ranges={} wraps={} sync={:?} max HOW/tx/time ns={:.3}/{:.3}/{:.3} position m={:.4} velocity m/s={:.4}",
        timing.integer_ms_adjustments, audit.fixes.first(), audit.fixes.len(), audit.waiting,
        audit.how, audit.ranges, audit.wraps, audit.sync, audit.max_how_ns, audit.max_tx_ns,
        audit.max_time_ns, audit.max_position_m, audit.max_velocity_mps
    );
    assert_eq!(timing.integer_ms_adjustments, 0);
    assert_eq!(audit.ranges, timing.raw_observations);
    assert!(audit.sync.len() >= 3 && audit.how > 80);
    if loss {
        assert_eq!(audit.reacquired.len(), 5);
        assert!(audit.sync.len() >= 8);
        // A brief coast, then no expired time or four-range restart before
        // the last of the five new HOWs arrives.
        assert_eq!(
            audit.fixes,
            (41..=60).chain(63..=65).chain(83..=150).collect()
        );
        assert_eq!(audit.waiting, (77..=82).collect());
    } else {
        assert_eq!(audit.fixes, (49..=299).collect());
        if offset == 0 {
            assert!(audit.wraps >= 2);
            assert!(audit.waiting.is_empty());
        } else {
            assert_eq!(audit.waiting, (43..=48).collect());
        }
    }
    (hash.finish(), timing.observation_hash())
}

#[test]
#[ignore = "set GNSSCOPE_L1_DYNAMIC to the output of scripts/l1_dynamic_fixture.py"]
fn unaided_dynamic_lnav_time() {
    let dir =
        PathBuf::from(std::env::var_os("GNSSCOPE_L1_DYNAMIC").expect("missing dynamic fixture"));
    let truth = Truth::read(&dir);
    for filtered in [false, true] {
        let serial = run(&dir, &truth, 0, 1, false, false, filtered);
        assert_eq!(serial, run(&dir, &truth, 0, 37, true, false, filtered));
        run(&dir, &truth, 2537, 13, true, false, filtered);
        run(&dir, &truth, 37_829_961, 17, true, true, filtered);
    }
}
