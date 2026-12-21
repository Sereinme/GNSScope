# Receiver checks for 0.8.1

The reference is [0.8.0](https://github.com/Sereinme/GNSScope/tree/v0.8.0). The only change to production signal processing is in [Q5 tracking admission](../../../crates/gnss-core/src/l5/track.rs). The L2C work measures the existing solver.

## Q5 admission

Issues [#166](https://github.com/Sereinme/GNSScope/issues/166) and [#167](https://github.com/Sereinme/GNSScope/issues/167) concern events before the first tracked symbol. PCPS still nominates at 3.4. For each adjacent carrier hypothesis, the receiver compares NH20 against a repeated NH10 over the same five 20 ms periods. It requires the best NH20 power to exceed the best NH10 power across the grid and reach six times the input energy over 100 ms. This check precedes `Lock`. The I5 data branch still uses NH10.

| Control | Original | Candidate |
|---|---|---|
| C/559, only G21 injected | G25 locked for about 40 ms | No G25 `Lock` or `Prompt`. G21 locked at sample 8,314, first Doppler −3,499.317 Hz, NH phase 12, retained |
| F/277, only G10 injected | G15 locked for about 80 ms | No G15 `Lock` or `Prompt`. G10 locked at sample 30,688, first Doppler +4,000.207 Hz, NH phase 11, retained |
| Absent PRNs in 451 signal streams | 2 locks in 14,688 searches | 0 in 14,688. The same 281 of 13,882 PRN/stream pairs were nominated |
| G/80–87, incorrect NH10 on Q5 | 8 nominations, 3 locks, 0 losses, 3 retained | 8 nominations, 0 locks, 0 prompts, 0 losses, 0 retained |
| G/0–79 and G/88–93 | 80/80 pilot and 6/6 with I5 matched and held | Same PRNs, first prompt frequencies, delays, NH phases and end states |

All 1,978 PCPS rows matched the [registered run](../l5-pfa.md#evidence-and-replay). Across 503 process rows, removing the old events for absent PRNs and incorrect pilot codes left zero differences in the recorded fields. The independent PocketSDR replicas passed all 20 main and 8 holdout scenarios with zero `false`, `missed`, `absent_epochs`, `wrong_final` and `bad_state` in each. In block I the same 99/99 strong sources and 49/63 and 4/36 weak sources at 40 and 34 dB-Hz matched, including 25 weak matches below the initial peak threshold. Nonblank noise produced nominations in 18/48 short streams and zero locks. These short synthetic trials do not establish a rare-event bound for field operation.

## Recording orientation

For [#168](https://github.com/Sereinme/GNSScope/issues/168), use signed `Int8` pairs `I0,Q0,I1,Q1,…` at 30.69 Msps and zero IF. The complex sample is `I + jQ`. Positive Doppler rotates the carrier counterclockwise as time advances. Check the recorder manual and a reference with a known nonzero Doppler sign. Allow for oscillator offset and the 500 Hz acquisition bins. Compare several PRNs or epochs and the first tracked Doppler where available. A nomination alone cannot establish the orientation.

1. Keep the original IQ. When the recorder stores `Q,I`, swap the two components of each pair in a copy. For a confirmed `I,−Q` convention, keep I and negate Q in a wider integer, saturating to signed `Int8`. The value −128 cannot be negated exactly in this encoding. Prefer a fresh standard export if clipping matters.
2. Keep the sample order, sample rate and file length unchanged. Start a new **GPS-L5** analysis on the corrected file. Verify the carrier sign and continued Q5 tracking against the reference. The workbench leaves the old result intact. It does not infer or correct spectrum inversion.
3. `restore_known_reversed_recording` starts from the standard H/272 signal, conjugates the **quantized recording**, then restores it. On G10 with physical Doppler +1,000 Hz, the inverted copy gave −999.476 Hz and lost lock. The restored copy matched the original bytes, gave +999.476 Hz and held to 200 ms.

The [32 paired rows](l5-orientation.csv) use the original H/272–279 seeds. Each row includes the 12 ms search peak, delay, peak ratio, first lock, first prompt Doppler, loss sample and end state. Blank event fields mean the event did not occur. Each 200 ms run uses all PRNs. Source amplitude, initial phase, physical code rate, data, delay and additive noise are fixed within a group. The two transformations operate on the clean source before adding noise, so this experiment differs from conjugating an entire recording.

| Transformation | Peaks with physical sign | Lock | Loss | Retained |
|---|---:|---:|---:|---:|
| Standard | 8/8 | 8 | 0 | 8 |
| Reverse carrier rotation | 0/8 | 3 | 2 | 1 |
| Invert Q5 before rotation | 8/8 | 8 | 0 | 8 |
| Both changes | 0/8 | 3 | 2 | 1 |

All 32 peaks cleared 3.4. In both reversed-carrier groups, H/272 and H/279 lost lock at samples 3,080,009 and 3,069,532. H/274 held. This isolates carrier reversal as the change associated with the observed losses in these seeds. The original independent-seed H controls for standard, phase inversion, pre-rotation Q5 inversion and pre-rotation swap kept 8/8, 8/8, 8/8 and 7/8 matches and holds. The pre-rotation swap does not model swapping the final stored bytes. These tests do not measure pseudorange or position error.

### Replay the controls

Use Python 3.11 or newer, a new output directory for each run, and the [registered PocketSDR replicas](../l5-pfa.md#evidence-and-replay). Set `BASELINE` to a 0.8.0 run directory containing `raw/`. Omit `--compare` to run only the 96 admission controls and the paired experiment.

```sh
cargo build --release --locked -p gnss-core --example l5_pfa --example l5_acquisition
cargo test --release --locked -p gnss-core --example l5_pfa restore_known_reversed_recording -- --nocapture
python3 -B scripts/l5_pfa.py plan --out target/l5-081
python3 -B scripts/l5_pfa.py run --out target/l5-081 --threads 2 \
  --binary target/release/examples/l5_pfa --replicas "$L5_REPLICAS"
python3 -B scripts/l5_admission.py --out target/l5-081-controls --compare "$BASELINE" target/l5-081
```

Hash the block letter, LF and file bytes in `ABCDFGHIK` order as in the registration.

| Evidence | SHA-256 |
|---|---|
| Plan | `e6ad1f57fd9f059b7dd1b0f03f186a82f5043e5e030457feb6d777b3eb030b85` |
| 0.8.0 JSONL | `2137e48192d0824e755b17600402d15dbf18e380ee3c30d77e1c3ccf7ebd126a` |
| Candidate JSONL | `d339efc6c7a5c8d1a01c5ec735b64cb0178cfeee724b9e755f34f2cd48ddff08` |

## Single-satellite L2C faults

The [paired audit](../../../crates/gnss-core/src/pvt/solver/l2c_faults.rs) for [#38](https://github.com/Sereinme/GNSScope/issues/38) uses 256 geometries per satellite count and three offsets per geometry, for 5,376 pairs. A seeded independent range generator includes Earth rotation, a dry atmosphere approximation, Gaussian error and an elevation-dependent disturbance. The cold-start solvers receive identical measurements. Only the scorer knows which PRN was perturbed. The experiment covers single faults in generated pseudoranges.

Each **accepted** count is availability out of 256. A **miss** is an accepted solution using the faulty PRN. **Wrong** counts trials excluding any healthy PRN, including rejected solutions. These columns can overlap. P95 is the nearest-rank 3D ECEF error in metres among accepted solutions for each injection, including correctly excluded faults. The paired checks require identical acceptance, exclusions and used PRNs. Positions must match exactly with at most six satellites or after any exclusion.

| SVs | Clean accepted | Fault (m) | Accepted | Misses | Wrong | Screening P95 (m) | Production P95 (m) |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 4 | 232 | +85 | 232 | 232 | 0 | 383.94 | 383.94 |
| 4 | 232 | −140 | 232 | 232 | 0 | 623.51 | 623.51 |
| 5 | 252 | +85 | 216 | 215 | 7 | 308.26 | 308.26 |
| 5 | 252 | −140 | 184 | 169 | 63 | 549.99 | 549.99 |
| 6 | 256 | +85 | 205 | 189 | 12 | 299.78 | 299.78 |
| 6 | 256 | −140 | 175 | 107 | 69 | 531.56 | 531.56 |
| 7 | 256 | +85 | 193 | 160 | 6 | 177.34 | 173.67 |
| 7 | 256 | −140 | 174 | 51 | 44 | 381.26 | 381.26 |
| 8 | 256 | +85 | 204 | 135 | 7 | 168.21 | 162.65 |
| 8 | 256 | −140 | 216 | 30 | 30 | 354.92 | 354.92 |
| 10 | 256 | +85 | 195 | 72 | 4 | 127.98 | 114.14 |
| 10 | 256 | −140 | 240 | 7 | 15 | 10.80 | 10.80 |
| 12 | 256 | +85 | 197 | 39 | 0 | 78.37 | 72.83 |
| 12 | 256 | −140 | 251 | 0 | 3 | 8.01 | 8.01 |

The production reweighting added zero misses and zero incorrect exclusions. Clean cases had zero incorrect exclusions. Existing RAIM misses remain substantial, including 160 of 193 accepted seven-satellite solutions at +85 m. Four satellites give no redundancy. The earlier 198.76 to 202.23 m increase used a different batch. These results cannot rule out similar increases on other geometries. Keep the screening gate in front of the CM refinement.

```sh
cargo test --release --locked -p gnss-core --lib paired_single_satellite_faults -- --nocapture
```

## Recorded regressions

The 0.8.1 release run excluded the two test targets that require the missing `202306202155/Data202306202155(2).dat` recording (four cases). Of the remaining core tests, 229 passed by default and 31 were opt-in. Ten more opt-in checks passed, including complete serial/parallel equality and reacquisition on the CTTC recording, LabSat 4 L1 channel identity, L2C standalone positioning, L5 acquisition, dynamic cancellation, independent code tables and full-file processing. This gives 239 distinct passes. The CTTC files came from an isolated copy of the 0.8.0 verification data. The LabSat L5 recording is an unhealthy negative case. [Healthy over-the-air L5 accuracy](https://github.com/Sereinme/GNSScope/issues/33) still needs a longer recording and independent truth.
