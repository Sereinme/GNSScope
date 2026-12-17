//! Run via scripts/perf2.py in a dedicated process for each measurement.
use gnss_core::acquisition::{AcquisitionPower, AcquisitionResult, PcpsAcquisition, PcpsConfig};
use gnss_core::io::{IqFormat, IqReader};
use num_complex::Complex;
use std::alloc::{GlobalAlloc, Layout, System};
use std::env;
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

const PRNS: &[usize] = &[9, 11, 22, 27];
const N: usize = 10_230;
const INDEX: u64 = (1 << 40) + 123;

// At 20 ms the single contiguous power allocation is >= 16 MiB on
// both paths. Count *all* allocations in that range, across Rayon threads.
// Check counts and cumulative bytes too so layout changes fail loudly.
struct Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static HIGH: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);
fn record(ptr: *mut u8, bytes: usize) -> *mut u8 {
    if !ptr.is_null() && bytes >= 16 << 20 {
        COUNT.fetch_add(1, SeqCst);
        TOTAL.fetch_add(bytes, SeqCst);
        HIGH.fetch_max(LIVE.fetch_add(bytes, SeqCst) + bytes, SeqCst);
    }
    ptr
}
// SAFETY: forward the original layout and pointer unchanged to System.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        record(unsafe { System.alloc(l) }, l.size())
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        record(unsafe { System.alloc_zeroed(l) }, l.size())
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if l.size() >= 16 << 20 {
            LIVE.fetch_sub(l.size(), SeqCst);
        }
    }
}
#[global_allocator]
static METER: Meter = Meter;

fn reading(r: &AcquisitionResult) -> [u64; 6] {
    [
        r.prn as u64,
        r.sample_index,
        r.doppler_hz.to_bits(),
        r.code_phase_chips.to_bits(),
        r.peak_to_mean.to_bits(),
        r.detected as u64,
    ]
}

#[test]
fn ties_exclusion_and_threshold() {
    for threads in [1, 2, 4] {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| {
                for n in [1, 4, 5, 6, 17, 10230] {
                    let cfg = PcpsConfig {
                        fs: n as f64 * 1000.,
                        doppler_max: 1250.,
                        doppler_step: 500.,
                        ..Default::default()
                    };
                    let mut acq = PcpsAcquisition::new(cfg);
                    let mut samples = vec![Complex::default(); n];
                    let zero = acq.acquire_many_at_sample(&[7, 2, 7], &samples, INDEX);
                    for r in zero {
                        assert_eq!(
                            (r.doppler_hz, r.code_phase_chips, r.detected),
                            (-1250., 0., false)
                        );
                        assert!(if n == 1 {
                            r.peak_to_mean == 0.
                        } else {
                            r.peak_to_mean.is_nan()
                        });
                    }
                    // An impulse at t=0 gives identical positive peaks in all rows.
                    samples[0] = Complex::new(1., 0.);
                    let mut check = |r: &AcquisitionResult, g: AcquisitionPower<'_>| {
                        assert_eq!(g.peak_row, 0);
                        let row: Vec<_> = (0..n).map(|lag| g.power(0, (n - lag) % n)).collect();
                        let peak = row.iter().copied().fold(0., f64::max);
                        let lag = row.iter().position(|&v| v == peak).unwrap();
                        assert_eq!(g.peak_col, (n - lag) % n);
                        let excluded = if n > 5 { 2 } else { 0 };
                        let noise: Vec<_> = row
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| {
                                (i + n - lag) % n > excluded && (lag + n - i) % n > excluded
                            })
                            .map(|(_, x)| *x)
                            .collect();
                        let mean = if noise.is_empty() {
                            peak
                        } else {
                            noise.iter().sum::<f64>() / noise.len() as f64
                        };
                        assert_eq!(r.peak_to_mean.to_bits(), (peak / mean).to_bits());
                    };
                    let observed = acq.acquire_many_observing_power(
                        &[7, 2, 7],
                        &samples,
                        INDEX,
                        1,
                        Some(&mut check),
                    );
                    assert_eq!(
                        observed.iter().map(|r| r.prn).collect::<Vec<_>>(),
                        [8, 3, 8]
                    );
                    let peak = acq.acquire_many_at_sample(&[7, 2, 7], &samples, INDEX);
                    assert!(peak.iter().map(reading).eq(observed.iter().map(reading)));
                    let mut strict = PcpsAcquisition::new(PcpsConfig {
                        threshold: peak[0].peak_to_mean,
                        ..cfg
                    });
                    let single = strict.acquire_at_sample(7, &samples, INDEX);
                    assert_eq!(
                        single.peak_to_mean.to_bits(),
                        peak[0].peak_to_mean.to_bits()
                    );
                    assert!(!single.detected);
                }
            });
    }
}

fn report(path: &str, count: usize, bytes: usize) {
    if env::var_os("PERF2_METER").is_none() {
        return;
    }
    assert_eq!(LIVE.load(SeqCst), 0);
    let peak = HIGH.swap(0, SeqCst);
    let total = TOTAL.swap(0, SeqCst);
    let allocations = COUNT.swap(0, SeqCst);
    println!("PERF2 {path} peak_bytes={peak} total_bytes={total} allocations={allocations}");
    assert_eq!((allocations, total), (count, bytes));
    assert!(peak > 0 && peak <= 128 << 20);
}

#[test]
#[ignore = "release only, LabSat 4 L1"]
fn perf2() {
    let mode = env::var("PERF2_MODE").unwrap();
    let stress = mode == "stress";
    let n = if stress { N * 20 } else { N };
    let integrations = if stress { 1 } else { 10 };
    let config = PcpsConfig {
        fs: 10_230_000.,
        doppler_step: 250.,
        coherent_integration_ms: if stress { 20. } else { 1. },
        noncoherent_integrations: integrations,
        threshold: 3.,
        ..Default::default()
    };
    let mut samples = vec![Complex::default(); n * integrations];
    let path = std::path::PathBuf::from(env::var_os("GNSSCOPE_LABSAT4_IQ").unwrap());
    let mut reader = IqReader::open(&path, IqFormat::Int8).unwrap();
    assert_eq!(
        reader.read(&mut samples, n * integrations).unwrap(),
        n * integrations
    );
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();
    pool.install(move || {
        let mut acq = PcpsAcquisition::new(config);
        let index = if mode == "time" { 0 } else { INDEX };
        let mut scan = || acq.acquire_many_at_sample(PRNS, black_box(&samples), index);
        let reference = scan();
        assert_eq!(reference.len(), 4);
        if stress {
            report("peak", 1, 4 * 4 * n * 8);
        }
        let expected: Vec<_> = reference.iter().map(reading).collect();
        println!("PERF2 results={expected:?}");
        if mode == "time" {
            let scans: usize = env::var("PERF2_SCANS").unwrap().parse().unwrap();
            let start = Instant::now();
            for _ in 0..scans {
                black_box(scan());
            }
            println!("PERF2 ns={}", start.elapsed().as_nanos());
            return;
        }
        let mut out = BufWriter::with_capacity(
            1 << 20,
            std::fs::File::create_new(env::var_os("PERF2_DUMP").unwrap()).unwrap(),
        );
        let mut seen = 0;
        let mut observe = |r: &AcquisitionResult, g: AcquisitionPower<'_>| {
            assert_eq!(reading(r), expected[seen]);
            assert_eq!((g.cols, g.doppler_hz.len()), (n, 81));
            assert_eq!(
                g.code_phase_chips(g.peak_col).to_bits(),
                r.code_phase_chips.to_bits()
            );
            assert_eq!(g.doppler_hz[g.peak_row], r.doppler_hz);
            assert_eq!(r.sample_index, INDEX);
            for x in reading(r)
                .into_iter()
                .chain([g.peak_row as u64, g.peak_col as u64])
            {
                out.write_all(&x.to_le_bytes()).unwrap();
            }
            for hz in g.doppler_hz {
                out.write_all(&hz.to_le_bytes()).unwrap();
            }
            for col in 0..n {
                out.write_all(&g.code_phase_chips(col).to_le_bytes())
                    .unwrap();
            }
            for row in 0..81 {
                for col in 0..n {
                    out.write_all(&g.power(row, col).to_le_bytes()).unwrap();
                }
            }
            seen += 1;
        };
        let results = acq.acquire_many_observing_power(
            PRNS,
            &samples,
            INDEX,
            integrations,
            Some(&mut observe),
        );
        assert_eq!(seen, 4);
        out.flush().unwrap();
        assert_eq!(results.iter().map(reading).collect::<Vec<_>>(), expected);
        if stress {
            report("matrix", 4, 4 * 81 * n * 8);
        }
    });
}
