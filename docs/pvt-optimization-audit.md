# PVT Optimization Audit

This is the historical PVT implementation checklist and verification record.
It records CTTC evidence for positioning, velocity, and absolute time, as well
as the desktop integration exercised at the time. See the
[receiver audit](receiver-readiness-audit.md) for later receiver evidence and
gaps, the [roadmap](roadmap.md) for current priorities, and the
[UI architecture](ui-architecture.md) for current Rune behavior.

## User Checklist

| Item | Status | Evidence |
| --- | --- | --- |
| Build a real Observables layer instead of manual pseudorange assembly in tests | Done | `pvt/pseudorange.rs` defines `ObservablesInputBuilder`, `ObservablesBuilder`, `TowSample`, `TrackingTimestampObservation`, and `ObservablesSource`. `tests/pvt_e2e.rs` uses these builders for common receive epochs and continuous epochs. |
| Use common receive epoch and TOW history interpolation | Done | `interpolate_tow_sow` handles ordered TOW history and GPS week wrap. `from_tow_history_common_receive_epoch` and `from_tracking_timestamp_common_receive_epoch` form pseudoranges at common receive time. |
| Fix tracking sample counter start from acquisition stamp | Done | `AcquisitionResult::sample_index`, `PcpsAcquisition::acquire_at_sample`, and `DllPllTracking::new(..., start_sample_index)` preserve the absolute acquisition sample stamp. |
| Use `rem_code_phase_samples` for GNSS-SDR-style sub-sample receive time | Done | `TrackingOutput::rem_code_phase_samples` is produced by tracking and consumed by `TrackingTimestampObservation`; e2e records and uses the fractional sample remainder. |
| Apply NWPR C/N0 within the same navigation bit | Done | `DllPllTracking::compute_cn0_nwpr` uses narrowband/wideband prompt power. After bit sync, `cn0_window_len` clamps the estimator window to one 20 ms bit and `update_cn0` resets at bit boundaries. |
| Parse and apply Klobuchar ionosphere parameters | Done | `parse_iono` parses subframe 4 page 18; `parse_rinex_ionosphere_params` parses RINEX 2/3 iono headers; `load_optional_rinex_iono` provides optional RINEX fallback; WLS applies Klobuchar when `iono.valid` is true. |
| Keep RINEX nav optional for raw IQ-only use | Done | The audited `RinexNavConfig` supported explicit, environment, and colocated sources with IQ-only fallback. The desktop configuration showed the resolved source without requiring a nav file, and used environment variables as an override. See the [receiver audit](receiver-readiness-audit.md#labsat-full-file-height-result) for the subsequent decoded-navigation default. |
| Add elevation mask and RAIM / residual outlier rejection | Done | `WlsConfig` includes elevation mask and RAIM thresholds; `raim_exclusion_candidate` excludes residual outliers only when redundancy exists. |
| Improve C/N0-to-ranging variance model | Done | WLS uses a sigma model combining DLL thermal jitter, C/N0-scaled code floor, elevation, missing iono uncertainty, and observed tracking jitter instead of the old rough `10^((cn0-30)/10)` weight. |
| Carrier smoothing pseudorange | Done | `HatchSmoother` smooths by PRN and `ContinuousPvtRunner` validates smoothed WLS residual quality before accepting it. |
| Doppler velocity output | Done | `solve_doppler_velocity` and `PvtVelocityOutput` expose ECEF/ENU velocity, speed, heading, clock drift, residual RMS, and used PRNs. The solver now uses all observations instead of truncating to the first 12. |
| Kalman filter for continuous positioning | Done | `PositionVelocityKalman` runs from continuous PVT results and `PvtEpochOutput` prefers converged Kalman solutions. |
| Time output | Done | `PvtTimeOutput` exposes receiver/corrected GPST, GPS week, structured UTC, Unix seconds, transmit SOW bounds, receiver clock bias, and clock drift; leap seconds and truncated broadcast-week expansion are tested. |
| Streaming IQ input | Done | `StreamingPvtRunner` reads bounded chunks with reusable conversion buffers and advances acquisition, tracking, navigation, and PVT without full-file loading. |
| Parallel acquisition/tracking | Done | Acquisition is PRN-parallel and active tracking uses Rayon with deterministic PRN-ordered merge; serial/parallel tracking equivalence is tested. |
| Periodic reacquisition | Done | `AcquisitionScheduler` prioritizes `Lost` PRNs at `reacq_interval_ms`. The initial CTTC regression forced `Lost`, detected reacquisition, and restored tracking through probation to healthy. The later receiver audit records simultaneous loss and PVT recovery. |
| Parse full RINEX GPS navigation ephemerides | Done | `parse_rinex_ephemeris_catalog` parses GPS RINEX 2 `.n` records and GPS records in RINEX 3 nav files into `EphemerisCatalog`; `load_optional_rinex_nav_capabilities` resolves optional nav files while preserving IQ-only operation. |
| Multi-ephemeris selection for long RINEX/captures | Done | `EphemerisCatalog` stores multiple ephemerides per PRN; `EphemerisSelectionConfig` selects healthy, non-stale records nearest TOE/TOC; `ContinuousPvtRunner::solve_epochs_with_catalog` applies selection per epoch. |
| Desktop integration at the time | Done | The desktop integration exposed settings, receiver state, an event bridge, a PVT view model, and a deterministic screen snapshot renderer. Its navigation-source status reported ionosphere and ephemeris availability. The worker supported persistence, editable receiver configuration, historical replay, and selected-epoch Raw/Smoothed/Kalman comparison. |

## Historical verification

The recorded release and targeted library checks include the 2026-07-20 baseline.
The desktop results refer to the interface exercised in that baseline.

- `cargo fmt --check`: passed.
- `cargo test -p gnss-core --lib`: passed, 128 tests on 2026-07-20.
- Desktop library suite: 52 tests passed on 2026-07-20.
- `cargo clippy --workspace --tests -- -D warnings`: passed with no issues.
- `cargo test --release -p gnss-core --test pvt_e2e -- --nocapture`: passed on real CTTC data.
- `streaming_runner_real` passed the 60 s production stream: 5 acquisitions, 32 nav subframes, 410 PVT outputs, and UTC `2013-04-04 06:24:07.029`.

The real-data e2e covers acquisition, tracking, bit sync, nav decode, optional RINEX ionosphere fallback, observables, WLS, Doppler velocity, continuous PVT, Hatch smoothing, Kalman output, and GUI-facing PVT output conversion. RINEX ephemeris parsing is covered by fixed-width field unit tests, including glued negative fields common in broadcast nav files.

## Current Follow-up

The subsequent forced-loss/reacquisition regression verified PVT recovery.
Current sequencing is maintained in the [roadmap](roadmap.md).
