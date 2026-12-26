use super::{Pending, acquisition_time_ms, outranks};
use crate::telemetry::{
    AcqGrid, AcqRecord, MAX_GRID_FLOATS, MAX_MISS_GRIDS, MAX_REACQUISITION_GRIDS,
};
use gnss_core::acquisition::{AcquisitionPower, AcquisitionResult};
use gnss_core::receiver::{AcquisitionScanKind, StreamingPvtEvent, StreamingPvtRunner};
use gnss_data::gps_l1ca::CODE_LENGTH;
use rustfft::num_complex::Complex;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct GridCapture {
    detections: [bool; 32],
    misses: [bool; 32],
    reacquisitions: [bool; 32],
    miss_count: usize,
    reacquisition_count: usize,
    pending: BTreeMap<u8, CapturedGrid>,
}

pub(super) struct CapturedGrid {
    grid: Arc<AcqGrid>,
    kind: AcquisitionScanKind,
}

impl GridCapture {
    pub(super) fn process(
        &self,
        runner: &mut StreamingPvtRunner,
        samples: &[Complex<f64>],
        start_sample: u64,
        samples_per_ms: usize,
        pending: &Pending,
    ) -> (Vec<StreamingPvtEvent>, BTreeMap<u8, CapturedGrid>) {
        // The workbench feeds at most one millisecond, so each PRN can only
        // have one result here. Different Doppler searches may finish in parallel.
        let captured = Mutex::new(BTreeMap::new());
        let observe = |kind, result: &AcquisitionResult, power: AcquisitionPower<'_>| {
            if !self.eligible(result.prn, result.detected, kind)
                || pending
                    .acquisitions
                    .get(&result.prn)
                    .is_some_and(|best| !outranks(result, best))
            {
                return;
            }
            let at_ms = acquisition_time_ms(result, samples_per_ms);
            if let Some(grid) = extract_grid(result.prn, at_ms, &power) {
                captured.lock().unwrap().insert(
                    result.prn,
                    CapturedGrid {
                        grid: Arc::new(grid),
                        kind,
                    },
                );
            }
        };
        let events =
            runner.process_stream_samples_observing_power(samples, start_sample, Some(&observe));
        (events, captured.into_inner().unwrap())
    }

    fn eligible(&self, prn: u8, detected: bool, kind: AcquisitionScanKind) -> bool {
        let index = usize::from(prn - 1);
        if detected {
            !self.detections[index]
                || (kind == AcquisitionScanKind::Reacquisition
                    && !self.reacquisitions[index]
                    && self.reacquisition_count < MAX_REACQUISITION_GRIDS)
        } else {
            !self.misses[index] && self.miss_count < MAX_MISS_GRIDS
        }
    }

    pub(super) fn replace(&mut self, prn: u8, captured: Option<CapturedGrid>) {
        if let Some(captured) = captured {
            self.pending.insert(prn, captured);
        } else {
            self.pending.remove(&prn);
        }
    }

    pub(super) fn take(&mut self, records: &[AcqRecord]) -> Vec<Arc<AcqGrid>> {
        let mut pending = std::mem::take(&mut self.pending);
        records
            .iter()
            .filter_map(|record| {
                let CapturedGrid { grid, kind } = pending.remove(&record.prn)?;
                if !grid.matches(record) || !self.eligible(record.prn, record.detected, kind) {
                    return None;
                }
                let index = usize::from(record.prn - 1);
                if !record.detected {
                    self.misses[index] = true;
                    self.miss_count += 1;
                } else if self.detections[index] {
                    self.reacquisitions[index] = true;
                    self.reacquisition_count += 1;
                } else {
                    self.detections[index] = true;
                }
                Some(grid)
            })
            .collect()
    }
}

fn extract_grid(prn: u8, at_ms: u32, search: &AcquisitionPower<'_>) -> Option<AcqGrid> {
    let rows = search.doppler_hz.len();
    let max_cols = MAX_GRID_FLOATS.checked_sub(rows)? / (rows + 1);
    let columns = if search.cols <= max_cols {
        (0..search.cols).collect::<Vec<_>>()
    } else {
        // Sample the full period and keep every original sample within two
        // chips of the peak, including across the circular phase boundary.
        let radius = (2 * search.cols).div_ceil(CODE_LENGTH).min(search.cols / 2);
        let background = max_cols.checked_sub(2 * radius + 1)?;
        if background < 2 {
            return None;
        }
        let first = (search.peak_col + search.cols - radius) % search.cols;
        let mut columns: Vec<_> = (0..background)
            .map(|index| index * (search.cols - 1) / (background - 1))
            .chain((0..=2 * radius).map(|offset| (first + offset) % search.cols))
            .collect();
        columns.sort_unstable();
        columns.dedup();
        columns
    };
    let peak_col = columns.binary_search(&search.peak_col).ok()?;
    let doppler_hz: Vec<_> = search.doppler_hz.iter().map(|&hz| hz as f32).collect();
    if !doppler_hz.iter().all(|hz| hz.is_finite())
        || doppler_hz.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return None;
    }
    let code_chips = columns
        .iter()
        .map(|&col| search.code_phase_chips(col) as f32)
        .collect();
    let mut power = Vec::with_capacity(rows * columns.len());
    for row in 0..rows {
        for &col in &columns {
            let value = search.power(row, col) as f32;
            if !value.is_finite() {
                return None;
            }
            power.push(value);
        }
    }
    Some(AcqGrid {
        prn,
        at_ms,
        doppler_hz,
        code_chips,
        power,
        peak_row: search.peak_row,
        peak_col,
        simulated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::MAX_RUN_GRIDS;
    use gnss_core::acquisition::{PcpsAcquisition, PcpsConfig};
    use gnss_data::gps_l1ca::PRN_CODES;

    #[test]
    fn oversized_grid_replays_exact_rows_and_keeps_the_circular_peak() {
        let config = PcpsConfig {
            fs: 20_460_000.,
            doppler_step: 50.,
            doppler_max: 20_500.,
            ..Default::default()
        };
        let n = 20_460;
        let samples: Vec<_> = (0..n)
            .map(|i| Complex::new(f64::from(PRN_CODES[5][((i + 1) / 20) % CODE_LENGTH]), 0.))
            .collect();
        assert!(PcpsAcquisition::try_new(PcpsConfig { fs: 17e9, ..config }).is_err());
        let mut acq = PcpsAcquisition::new(config);
        let baseline = acq.acquire_at_sample(5, &samples, 91);
        let mut observed = false;
        acq.acquire_many_observing_power(
            &[5],
            &samples,
            91,
            1,
            Some(&mut |result, search| {
                observed = true;
                assert!(search.doppler_hz.len() * n * 8 > 128 << 20);
                assert_eq!((search.peak_row, search.peak_col), (410, 1));
                assert_eq!(result.sample_index, 91);
                assert_eq!(result.code_phase_chips, baseline.code_phase_chips);
                assert_eq!(result.peak_to_mean, baseline.peak_to_mean);
                let peak = search.power(410, 1);
                let mean = (0..n)
                    .filter(|&col| (4..n - 1).contains(&col))
                    .map(|col| search.power(410, col))
                    .sum::<f64>()
                    / (n - 5) as f64;
                assert!((peak / mean / result.peak_to_mean - 1.).abs() < 1e-11);
                let grid = extract_grid(result.prn, 0, &search).unwrap();
                assert_eq!(
                    grid.code_chips[grid.peak_col],
                    result.code_phase_chips as f32
                );
                assert_eq!(grid.doppler_hz[grid.peak_row], 0.);
                assert_eq!(search.power(410, 1), peak);
                for row in [820, 0, 410, 820] {
                    for col in [0, 1, 2, n - 1] {
                        let x = search.code_phase_chips(col) as f32;
                        let index = grid.code_chips.iter().position(|v| *v == x).unwrap();
                        assert_eq!(
                            grid.power[row * grid.code_chips.len() + index],
                            search.power(row, col) as f32
                        );
                    }
                }
            }),
        );
        assert!(observed);
    }

    #[test]
    fn large_pcps_grid_keeps_original_samples_and_circular_peak_neighborhood() {
        let config = PcpsConfig {
            fs: 10_230_000.0,
            doppler_step: 250.0,
            ..Default::default()
        };
        let cols = 10_230;
        let samples: Vec<_> = (0..cols)
            .map(|index| {
                Complex::new(
                    f64::from(PRN_CODES[30][((index + 1) / 10) % CODE_LENGTH]),
                    0.0,
                )
            })
            .collect();
        let mut inspected = false;
        PcpsAcquisition::new(config).acquire_observing_power(
            30,
            &samples,
            0,
            1,
            Some(&mut |result, search| {
                inspected = true;
                assert!(result.detected);
                let grid = extract_grid(result.prn, 5, &search).unwrap();
                assert_eq!(grid.doppler_hz.len(), 81);
                assert!(grid.code_chips.len() < cols);
                assert!(
                    grid.power.len() + grid.doppler_hz.len() + grid.code_chips.len()
                        <= MAX_GRID_FLOATS
                );
                assert_eq!(
                    grid.code_chips[grid.peak_col],
                    result.code_phase_chips as f32
                );
                assert_eq!(search.peak_col, 1);
                for offset in -20..=20 {
                    let col = (search.peak_col as i32 + offset).rem_euclid(cols as i32) as usize;
                    assert!(
                        grid.code_chips
                            .binary_search_by(
                                |value| value.total_cmp(&(search.code_phase_chips(col) as f32))
                            )
                            .is_ok()
                    );
                }
                for (out_col, &phase) in grid.code_chips.iter().enumerate() {
                    let col = (phase * 10.0).round() as usize;
                    assert_eq!(phase, search.code_phase_chips(col) as f32);
                    for row in 0..grid.doppler_hz.len() {
                        assert_eq!(
                            grid.power[row * grid.code_chips.len() + out_col],
                            search.power(row, col) as f32
                        );
                    }
                }
            }),
        );
        assert!(inspected);
    }

    #[test]
    fn retention_reserves_every_first_detection_and_limits_misses_and_reacquisitions() {
        use AcquisitionScanKind::{Cold, Reacquisition};
        let mut capture = GridCapture::default();
        let mut record = AcqRecord {
            prn: 1,
            at_ms: 25,
            doppler_hz: 250.0,
            code_phase: 1.0,
            peak_ratio: 1.0,
            detected: false,
            scans: 1,
        };
        let candidate = |record: AcqRecord, kind| CapturedGrid {
            kind,
            grid: Arc::new(AcqGrid {
                prn: record.prn,
                at_ms: record.at_ms,
                doppler_hz: vec![record.doppler_hz],
                code_chips: vec![record.code_phase],
                power: vec![1.0],
                peak_row: 0,
                peak_col: 0,
                simulated: false,
            }),
        };
        capture.replace(record.prn, Some(candidate(record, Cold)));
        record.at_ms += 1;
        assert!(capture.take(&[record]).is_empty());
        assert_eq!(capture.miss_count, 0);
        let mut retained = 0;
        for (detected, kind, expected) in [
            (false, Cold, MAX_MISS_GRIDS),
            (true, Cold, 32),
            (true, Reacquisition, MAX_REACQUISITION_GRIDS),
            (true, Reacquisition, 0),
        ] {
            record.detected = detected;
            record.at_ms += 1;
            let mut count = 0;
            for prn in 1..=32 {
                record.prn = prn;
                capture.replace(prn, Some(candidate(record, kind)));
                count += capture.take(&[record]).len();
            }
            assert_eq!(count, expected);
            retained += count;
        }
        assert_eq!(retained, MAX_RUN_GRIDS);
    }
}
