//! Release checks for the public L5 search and fixed S1 PCPS oracle.
use gnss_core::l5::{search, FS};
use num_complex::Complex32 as Z;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};

const WINDOW: usize = 30690 * 12;

#[test]
fn empty_and_short_windows() {
    assert!(search(&[], &[1]).is_empty());
    assert!(search(&vec![Z::default(); WINDOW], &[1, 32]).is_empty());
    assert!(search(&vec![Z::new(1., -1.); WINDOW - 1], &[1, 32]).is_empty());
}

#[test]
#[ignore = "release independent G01–32 S1 windows and parallel determinism"]
fn three_windows() {
    let root = std::env::var_os("L5_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let mut file = File::open(root.join("data/labsat4/File_L5.dat")).unwrap();
    let oracle = std::fs::read_to_string(root.join("target/rc070/signals/Q5_pcps.csv")).unwrap();
    let pools = [1, 4].map(|n| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
    });
    let mut max_error = 0_f64;
    let mut checked = 0;
    for second in [0, 25, 55] {
        let mut bytes = vec![0; 2 * WINDOW];
        file.seek(SeekFrom::Start(second * 2 * FS)).unwrap();
        file.read_exact(&mut bytes).unwrap();
        let x: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| Z::new(p[0] as i8 as f32, p[1] as i8 as f32))
            .collect();
        let ids: Vec<_> = (1..=32).rev().collect();
        let a = pools[0].install(|| search(&x, &ids));
        let b = pools[1].install(|| search(&x, &ids));
        assert_eq!(a.len(), 32);
        assert_eq!(b.len(), 32);
        for ((p, q), prn) in a.iter().zip(&b).zip(ids) {
            assert_eq!(p.prn, prn);
            assert_eq!(
                (p.prn, p.delay, p.hz, p.ratio.to_bits()),
                (q.prn, q.delay, q.hz, q.ratio.to_bits())
            );
            let mut matches = oracle
                .lines()
                .skip(1)
                .map(|r| r.split(',').collect::<Vec<_>>())
                .filter(|r| {
                    r[0].parse::<u64>().unwrap() == second && r[2].parse::<u8>().unwrap() == prn
                });
            let r = matches.next().unwrap();
            assert!(matches.next().is_none());
            assert_eq!(p.delay as f64, r[4].parse::<f64>().unwrap());
            assert_eq!(p.hz, r[5].parse::<f64>().unwrap());
            let error = (p.ratio - r[3].parse::<f64>().unwrap()).abs();
            assert!(error < 0.001);
            max_error = max_error.max(error);
            checked += 1;
        }
    }
    eprintln!("{checked} PCPS cells checked, maximum ratio error {max_error:.9}");
}
