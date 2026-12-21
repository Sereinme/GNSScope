# GPS L5 acquisition statistical validation (#34)

Status: **pre-registered** (design, thresholds, truth criteria, strata, sample
counts and seeds frozen before the confirmatory run; measured results are
appended at the end of this file).

Issue: [#34](https://github.com/Sereinme/GNSScope/issues/34). Baseline:
`7dae48c5026b9843da7980c0423739c0fe2ed93d`. Scope: acquisition statistics of
the production L5 receiver (`crates/gnss-core/src/l5.rs`,
`crates/gnss-core/src/l5/search.rs`, `crates/gnss-core/src/l5/track.rs`), not
tracking-loop or navigation performance.

## Frozen production configuration

No production file is modified. The thresholds below are read from the
baseline and are the only acceptance gates exercised:

| item | value | source |
| --- | --- | --- |
| sample rate / geometry | 30.69 Msps, 1 ms = 30,690 samples, 3 samples/chip, 10,230 chips | `l5.rs` |
| PCPS integration | 1 ms coherent x 12 ms noncoherent, first 12 ms of the window | `l5/search.rs` |
| Doppler grid | 500 Hz bins, -10..=+10 (`-5000..=+5000 Hz`) | `l5/search.rs` |
| peak statistic | `ratio = max_power * MS / sum_power` over the delay row | `l5/search.rs` |
| nomination threshold | `NOMINATION = 3.4` | `l5.rs` |
| relative floor | `RELATIVE_FLOOR = 0.01` (-20 dB), `floor = max(3.4, 0.01 * max_ratio over searched PRNs)` | `l5.rs` |
| sweep cadence | every 1 s; blind sweep every 5 s or while no channel is tracked; retry for previously seen PRNs | `l5::process` |
| NH acquisition | `sync` over 100 prompts (20..=119 ms) at 10 Hz steps within +/-300 Hz, gate `best > 4 * total` and `best > 1.25 * second` | `l5/track.rs` |
| tracking gates | `power >= 6`, `coherent >= 0.3`; loss after 3 consecutive bad periods | `l5/track.rs` |
| strong-source cancellation | when `floor > 3.4` and window >= 184 ms: subtract the strongest admitted source, skip if residual energy fraction `< 1/(20*MS)`, re-search blocked PRNs, confirm over 120..185 ms with `sum >= 6 * energy` and `phase_wins` | `l5.rs`, `l5/track.rs` |

`l5::search` always uses 1 ms coherent by 12 noncoherent; integration length is
not configurable in the frozen receiver. The integration-time stratum therefore
varies the observation dwell (number of 12 ms PCPS sweeps driven by the 1 s
process cadence), not the PCPS integration length.

## Signal model and independent generator

The driver is `crates/gnss-core/examples/l5_pfa.rs`. It generates signed Int8
interleaved IQ from its own IS-GPS-705J Table 3-Ia shift-register generator
(primary codes `I5` and `Q5`, XA reset at chip 8190, taps `0x1b` / `0x16e3`) and
its own `NH20` / `NH10` tables. The selftest asserts that all 32 independent
codes equal `l5::code(GpsL5I/GpsL5Q)`, that a noiseless grid-aligned vector
peaks exactly at its injected delay and Doppler bin with `ratio > 100`, that
`l5::process` locks at the injected sample with the true NH offset, that empty
input returns `InvalidData`, and that reruns are identical.

Per sample and per I/Q component, noise is continuous uniform on `[-n, n]`
before rounding to Int8, giving variance `sigma^2 = n^2/3 + 1/12` (dithering:
sub-LSB signal amplitudes are preserved instead of quantizing to zero).
A pilot-only source of amplitude `A` (Q5 code x NH20 on the Q component,
rotating carrier) has nominal

`C/N0 = 10 log10(A^2 * FS / (2 * sigma^2))`.

`noise = 32` (`sigma^2 = 341.4167`) is used everywhere unless the noise stratum
states otherwise. Signals are carrier phase offset `2*pi*((seed >> 8) % 1000)/1000`,
code rate `1 + hz / RF`, and chip-aligned sample delays are multiples of 3
samples. Amplitude is limited to `<= 62` per component so the strong source in
near-far strata does not clip Int8.

Polarity modes (`pol` field): `normal`; `phase180` negates I and Q (pi carrier
phase); `pilot_invert` negates Q only; `swap` exchanges I and Q; `conjugate`
conjugates the complex baseband, which maps the recorded signal to frequency
`-hz` (`hz_eff = -hz` for truth). Polarity strata carry I5 data (`data = 1`) so
the modes are distinct; a pilot-only control exists in block C.

## Frozen truth criteria

All truth uses only injected values; the receiver output is never used to
define truth.

* **PCPS peak** (for each injected source, on 12 ms `l5::search` output):
  `floor = max(3.4, 0.01 * max ratio over all PRNs in the trial)`.
  *detected* iff `ratio >= floor`, circular delay error `<= 3` samples (1 chip,
  modulo 30,690), and `|reported hz - hz_eff| <= 250 Hz` (half a Doppler bin).
  The 250 Hz tolerance includes the half-bin boundary where the nearest grid
  point is off by exactly 250 Hz.
* **Noiseless grid vector** (block A): exact delay and exact Doppler bin
  (`delay_err = 0`, `freq_err = 0`) and `ratio >= 1000`.
* **Matched lock** (`l5::process`): a `Lock` event for the injected PRN, Lock
  sample delay error `<= 3` samples (circular modulo 30,690; `sample % MS`),
  first `Prompt` delay error `<= 3` samples, first `Prompt` Doppler within
  `100 Hz` of `hz_eff`, and first `Prompt` `nh20` equal to the injected NH
  offset (`nh mod 20`). `retained` (PRN still tracked at end of stream) and the
  individual delay / Doppler / NH components are reported alongside.
* **False lock**: a `Lock` event on a PRN that was not injected, or a lock on
  an injected PRN that fails the matched-lock truth (wrong lock). In
  signal-present process trials the denominator for absent-PRN false locks is
  the number of absent-PRN search opportunities (32 minus injected PRNs, times
  sweeps).
* **Expect-miss controls**: block D out-of-range Doppler (`|hz| >= 5500 Hz`,
  outside the +/-5000 Hz search band; nearest bin error `>= 500 Hz` so the
  250 Hz truth cannot be met; band-edge aliases `alias = above floor and
  delay_ok and not freq_ok` are counted separately) and block G NH10 pilot
  sequence (pilot modulated by NH10 instead of NH20) are expected not to
  produce a matched detection/lock.
* **Errors**: delay error in samples (3 samples = 1 chip) and absolute Doppler
  error in Hz, summarized (n, min, median, p95, max, mean) conditional on the
  detection/matched-lock truth above.

Receiver-reported `cn0_dbhz` is descriptive only (first and max Prompt C/N0)
and is not part of any truth gate.

## Statistical conventions

* Proportions are reported as `k/n`, Wilson 95% score interval (primary), with
  the exact two-sided Clopper-Pearson 95% interval for `k = 0` or `k = n`
  (zero-event upper bound `1 - (0.025)^(1/n)`; all-event lower bound
  `(0.025)^(1/n)`).
* Every pre-registered trial is reported; there are no exclusions, retries or
  best-of selections.
* Continuous errors use the empirical distribution of the truth-qualified
  subset; no fitted distributions.
* Pure-noise peak ratio distributions are summarized over all 32 PRN peaks per
  trial (block B PCPS) and per-trial maximum; exceedance rates use the same
  `NOMINATION`/floor rule.
* Process false-lock rates are reported per PRN-sweep opportunity, per trial,
  and pooled across signal-present trials.

## Seeds and reproducibility

* Master seed `0x4C35504641` ("L5PFA"). Every trial seed is
  `SHA-256("ffffffff...|block|stratum|index")[0:8]` (big-endian); random
  PRN/delay/Doppler/NH values are derived from that seed by `splitmix64` draws
  documented in `scripts/l5_pfa.py`. The seed is written in each plan line.
* Trial seeds are unique across all blocks; the plan digest over all nine plan
  files is recorded in the results. The generator selftest run is recorded.
* Receiver source file SHA-256 digests, driver source digest, driver binary
  SHA-256 and the baseline commit are recorded in the summary; the run is
  executed with `RAYON_NUM_THREADS=2` and release binaries built with
  `cargo build --locked --offline --release -j 2`.
* Commands (from the repository root; output directory is a build artifact and
  is not committed):

```bash
cargo build --locked --offline --release -j 2 -p gnss-core --example l5_pfa --example l5_acquisition
python3 -B scripts/l5_pfa.py selftest --binary target/release/examples/l5_pfa
python3 -B scripts/l5_pfa.py run --binary target/release/examples/l5_pfa \
    --out target/l5_pfa --replicas "$L5_REPLICAS" --threads 2
```

`L5_REPLICAS` is the external PocketSDR `replicas.bin` (NH10, NH20,
interleaved I5/Q5); only its SHA-256 and byte size are recorded, never its
path. No real RF recording is used or referenced by this validation.

## Frozen strata and sample sizes

All trials are 12 ms (`pcps`, one `l5::search` call) or a `proc` stream of the
stated length (multiples of 200 ms; `l5::process` searches all 32 PRNs unless
stated). "single" PRN-list trials search only the injected PRN; "all" searches
all 32. Chip-aligned interior delays are drawn per seed in 20..=10,209 chips
(60..=30,627 samples). Random Doppler values are uniform grid bins
`500 * k`, `k = -10..=10`.

| block | purpose | strata | per-stratum n | trials |
| --- | --- | --- | --- | --- |
| A | noiseless grid vectors | 32 PRNs, one single-PRN trial each: `delay = 3*((p*953) mod 10230)`, `hz = 500*((p mod 11)-5)`, `nh = 7p mod 20`, amp 48 | 1 | 32 |
| A | noiseless multi-signal | 2 all-32 trials with 8 sources each (amp 48) | 2 | 2 |
| A | noiseless process lock | 4 all-32 trials: (7, 301, 0, 2), (1, 0, 1500, 19), (32, MS-1, -5000, 10), (19, MS/2, -2500, 0) | 1 | 4 |
| B1 | pure-noise PCPS | noise 8 / 32 / 64 / 120, all-32, 12 ms | 12 / 12 / 12 / 4 | 40 |
| B2 | pure-noise process | noise 8 / 32 / 64 / 0 (blank), all-32, 200 ms | 16 / 16 / 16 / 2 | 50 |
| C pcps | C/N0 sweep | C/N0 26, 30, 32, 34, 36, 38, 40, 42, 46, 50 dB-Hz; 48 single-PRN + 2 all-32 per level, pilot-only normal | 50 | 500 |
| C proc | C/N0 sweep | C/N0 28(8), 32(12), 34(16), 36(16), 38(16), 40(12), 44(8), 50(8), 200 ms | 8..16 | 96 |
| D pcps grid | grid-aligned Doppler | hz {-5000,-2500,-500,0,500,2500,5000} x C/N0 {34, 40}, single-PRN | 16 | 224 |
| D pcps half | half-bin Doppler | hz {+-250, +-750, +-1250, +-2250, +-3250, +-4750} x C/N0 {34, 40}, single-PRN | 12 | 288 |
| D pcps out | out-of-range | hz {+-5500, +-6000, +-10000} at 48 dB-Hz, single-PRN, expect miss | 8 | 48 |
| D proc | Doppler at lock | hz {-5000, -2250, 0, 250, 3250, 5000} at 40 dB-Hz, 200 ms | 6 | 36 |
| F pcps | code-period boundary | delays {0, 1, 2, 3, MS-3, MS-2, MS-1, MS/2} x C/N0 {34, 40}, single-PRN | 16 | 256 |
| F proc | code-period boundary | delays {0, 1, 2, MS-1, MS/2} at 40 dB-Hz, 200 ms | 6 | 30 |
| F proc | boundary + Doppler drift | (delay, hz) {(0, +4750), (0, -4750), (MS-1, +4750), (MS-1, -4750)} at 40 dB-Hz | 4 | 16 |
| G proc | NH alignment | nh = 0..19 at 40 dB-Hz, 200 ms | 4 | 80 |
| G proc | NH10 negative control | pilot modulated by NH10 at 44 dB-Hz, expect miss | 8 | 8 |
| G proc | I5 data present | normal NH20 pilot + I5 data at 40 dB-Hz | 6 | 6 |
| H pcps | polarity | modes {normal, phase180, pilot_invert, swap, conjugate} x C/N0 {34, 40}, data=1, single-PRN; conjugate hz nonzero grid | 24 | 240 |
| H proc | polarity | same 5 modes at 40 dB-Hz, 200 ms, data=1 | 8 | 40 |
| I pcps | near-far, weak 40 dB-Hz | delta {6, 12, 18, 24, 30, 36, 42} dB x df {0, 500, 2500} Hz, both PRNs searched | 12 | 252 |
| I proc | near-far, weak 40 dB-Hz | same 7 x 3 cells, 200 ms | 3 | 63 |
| I pcps | near-far, weak 34 dB-Hz | delta {12, 24, 36, 48} dB x df {0, 500, 2500} Hz | 8 | 96 |
| I proc | near-far, weak 34 dB-Hz | same 4 x 3 cells, 200 ms | 3 | 36 |
| K proc | dwell / repeated sweeps | C/N0 {34, 36} x dwell {200, 1200, 2200} ms, single signal at interior delay, random grid hz | 6 | 36 |
| K proc | long pure noise | noise 32, 2200 ms, no signal | 2 | 2 |

Total: 2,481 pre-registered trials (38 + 90 + 596 + 596 + 302 + 94 + 280 +
447 + 38). In near-far pairs the weak source is `weak_cn0`, the strong source
is `weak_cn0 + delta`; both are pilot-only normal polarity, random distinct
PRNs, random interior delays and NH offsets, strong base Doppler from
`{-4000, -2000, 0, 2000} Hz` and weak Doppler `base + df` (within +/-5000 Hz).
Weak 40 dB-Hz with delta 42 gives strong 82 dB-Hz (`A = 59.4`), the largest
Int8-representable strong level without clipping; weak 34 dB-Hz with delta 48
gives strong 82 dB-Hz (`A = 59.4`).

Independent 20 + 8 scenarios are preserved and re-run through the existing
`l5_acquisition` example (`matrix` = 20 scenarios, `holdout` = 8 scenarios)
with the external replicas file when supplied; per-scenario counts and totals
are recorded in the results.

## Pilot disclosure (instrument checks only)

Before freezing this document, small pilot runs of the harness were used to
validate the generator and size the design: code/NH replication against
`l5::code`, continuous-noise dithering (needed so sub-LSB signals survive Int8
rounding), nominal C/N0 against receiver Prompt `cn0_dbhz`, polarity semantics
(complex conjugation inverts carrier frequency), and per-trial wall time.
Pilot seeds are not part of the pre-registered derivation and none of the
pilot rows are included in results. Pilot observations of the detection
transition (~34-36 dB-Hz for PCPS nomination) and of the strong-signal floor
behavior informed the choice of C/N0 levels, delta values, sample sizes and
the Int8 amplitude cap; production thresholds, truth tolerances, statistical
methods and all seeds/strata above were fixed before the confirmatory run.

## Limitations recorded in advance

* Synthetic Int8 IQ with additive continuous uniform noise only; no real RF
  recording, multipath, interference, front-end filtering or clock effects.
* Production PCPS integration is fixed (1 ms coherent x 12); the integration
  stratum varies process dwell and the number of independent 12 ms sweeps, not
  coherent/noncoherent integration length.
* Process trials are at most 2.2 s, so the 5 s blind re-sweep cadence and long
  reacquisition are not exercised (only the 1 s no-track sweep cadence).
* Near-far strong-source C/N0 is capped at 82 dB-Hz by Int8 range; weak
  sources are 34 or 40 dB-Hz.
* Receiver `cn0_dbhz` saturates near `10 log10(20*MS/0.02) = 74.9 dB-Hz` for
  pilot-only signals and is depressed on a weak channel when a strong source
  shares the energy denominator; it is descriptive only.
* The independent 20 + 8 scenarios require the external PocketSDR replicas
  file; if it is not provided, that section is reported as skipped.

## Results

Appended after the confirmatory run (see below).
