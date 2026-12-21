# GPS L5 acquisition statistical validation (#34)

The [0.8.1 follow-up](0.8.1/receiver.md) replays the same registration with the new Q5 admission checks and adds paired carrier and pilot controls. The original measurements below remain the baseline.

> **Measured.** The registration at `40342fecb02a20c3a66d66ffdf40dc0455ec8803`
> is preserved below through its limitations. The [results](#results) include
> corrections to the description, the original scores and a separate audit.
> Use a fresh output directory for new runs.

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

**Noise nominated a PRN in 18/48 nonblank 200 ms streams. None locked.
Two signal streams locked an absent PRN. Three NH10 controls locked and
remained tracked.** These data give no rare-event guarantee.

### Evidence and replay

All nine batches finished before reporting failed on `noise_long` (780.8 s
from rounded log times). Replay verified the plans, 2,481 unique ordered
seeds, IDs, sample counts and PRN coverage. All 1,978 PCPS and 503 process
rows retain their original scores. The seed prefix is `0000004c35504641|`
followed by block, builder seed tag and index separated by `|`. Hash each set
of files by concatenating block letter, LF and bytes in `ABCDFGHIK` order.

| Evidence | SHA-256 |
|---|---|
| Registered plans | `e6ad1f57fd9f059b7dd1b0f03f186a82f5043e5e030457feb6d777b3eb030b85` |
| Original JSONL | `2137e48192d0824e755b17600402d15dbf18e380ee3c30d77e1c3ccf7ebd126a` |
| Archived driver binary | `2b6fa1f137e974840e18538df11038fe18f1a2efce44b8e32efc23652687fc80` |
| PocketSDR replicas, 654,750 bytes | `085dad9ad2cea9b4dbe1715c6fd0f6874645214043e0da531993f63065438c41` |

After the release build and selftest above, use a fresh directory for a new
run. `analyze` only reads saved measurements. The `independent` subcommand
can run both external suites separately.

```sh
python3 -B scripts/l5_pfa.py plan --out target/l5-new
python3 -B scripts/l5_pfa.py run --out target/l5-new --binary target/release/examples/l5_pfa \
    --replicas "$L5_REPLICAS" --threads 2
python3 -B scripts/l5_pfa.py analyze --out target/l5-new --report-dir target/l5-replay
cmp target/l5-new/summary.json target/l5-replay/summary.json
cmp target/l5-new/results.md target/l5-replay/results.md
```

The interrupted run used the archived driver and log below. `analyze` and
`run --analyze-only` produced byte-identical JSON and Markdown. Separate
driver checks reproduced 19 cases across all blocks after renumbering batch
IDs and all 38 A rows byte for byte. The independent `l5_acquisition` matrix
(20/20) and holdout (8/8) exited zero with all five error counts zero per
scenario on both invocations. Replays add no observations.

```sh
r=target/l5_pfa_recovery
python3 -B scripts/l5_pfa.py analyze --out target/l5_pfa --report-dir "$r/report" \
    --run-log target/l5_pfa_run.log --driver-source "$r/l5_pfa.rs" --binary "$r/l5_pfa" \
    --independent "$r/independent.json" --threads 2
```

### Nominations and false locks

`Search` reports the winner among 21 × 30,690 cells per PRN. Only `Lock`
counts as admission, even with a later `Loss`. The driver stores a count and
maximum per PRN. Since every repeated sweep used the 3.4 floor, the maximum
identifies **ever nominated** per PRN per stream. Per-sweep nomination counts
are unavailable. Blank IQ emitted no searches. PRNs share IQ, so their pooled
fractions are descriptive. Intervals use streams as units.

| Input | Nominated PRN-streams | Streams with any nomination | Locks / actual PRN-sweeps | Streams with any lock, 95% CI |
|---|---:|---:|---:|---|
| B1 noise, 12 ms PCPS | 27/1,280 | 22/40 (55%, 39.8–69.3%) | n/a | n/a |
| B2 noise, 200 ms | 26/1,536 | 18/48 (37.5%, 25.2–51.6%) | 0/1,536 | 0/48 (0–7.40%) |
| B2 blank, 200 ms | n/a | 0/2 | n/a | 0/2 (0–84.19%) |
| K noise, 2,200 ms | 4/64 | 1/2 | 0/192 | 0/2 (0–84.19%) |
| Signal present, absent PRNs only | 281/13,882 | 203/451 | 2/14,688 | 2/451 (0.44%, 0.12–1.60%) |

B1 peak ratios had median 3.001, p95 3.305, p99 3.468 and maximum 3.667.
In signal streams, 2,021 absent PRN-streams reached 3.4 before the relative
guard. The original counter mixed this count with sweep exposure. The two
false locks were **C/559 G25** and **F/277 G15** (zero-based JSONL IDs),
lost about 40 and 80 ms after lock. G/81, G/85 and G/87 locked G15, G09
and G06 respectively on NH10. All three failed the NH and Doppler checks
and survived to 200 ms. The original wrong-target counter excludes controls.

### Registered scores and post-run timing audit

Across 550 injected targets in 451 streams there were 433 target locks and
**414 registered matches**. No PRN locked twice in a stream. For the separate
audit, at each Lock and first Prompt sample `s`, set `r = 1 + hz/RF`,
`j = round((s - delay) * r / MS)` and compare with `delay + j * MS / r`.
Expect `(nh + j) mod 20` at the Prompt. This follows `Gen::block` and keeps
the 3-sample and 100 Hz limits. Physical code Doppler always uses `hz`.

| Stratum | Registered matches | Time-adjusted matches | Explanation |
|---|---:|---:|---|
| A locks | 3/4 | 4/4 | A/35 locked at 0. `Track::acquire` starts the Prompt at 30,690, advancing NH 19 to 0. |
| F boundary / boundary with drift | 24/30, 12/16 | 30/30, 16/16 | Ten first Prompts fell one period after the injected origin. |
| K at 34 dB-Hz, 200 / 1,200 / 2,200 ms | 0/6, 0/6, 0/6 | 0/6, 0/6, 2/6 | K/14 and K/15 first locked at the 1 s sweep. |
| K at 36 dB-Hz, same order | 5/6, 3/6, 3/6 | 5/6, 4/6, 5/6 | K/26, K/32 and K/35 first locked after 1 or 2 s. |

The five delayed locks were 26–183 samples from initial delay and within
0.61 sample of the moving boundary. The audit yields **430 matches** and
changes the noncontrol wrong-target count from 16 to 0. Counting wrong
targets, NH10 and absent locks gives 21/451 affected streams under registered
truth and 5/451 in the audit. Conditional absolute errors (median / p95 / max)
were 0/1/2 samples and 0/250/250 Hz for 1,198 correct peaks, and 0/1/1
samples for both timestamps and 0.247/1.171/7.550 Hz for 414 registered locks.

### Signal results and limits

PCPS and process use different seeds. Counts follow the listed level order.

| Block and levels | Registered PCPS detections | Registered process matches |
|---|---|---|
| A single / eight-source | 30/32, 6/16 exact | 3/4 single |
| C increasing C/N₀, separate grids above | 0, 0, 0, 7, 12, 42, 43, 40, 45, 43 of 50 each | 0/8, 0/12, 2/16, 12/16, 14/16, 12/12, 8/8, 8/8 |
| D grid / half-bin | 34 dB-Hz 13/112, 16/144 · 40 dB-Hz 93/112, 136/144 | 36/36 |
| F delay at 34 / 40 dB-Hz | 47/128, 123/128 | 36/46 at 40 |
| G NH20 / NH10 / with data | — | 80/80, 0/8, 6/6 |
| H normal, phase180, pilot invert, swap, conjugate | 34 dB-Hz 2, 4, 3, 3, 1 of 24 each · 40 dB-Hz 20, 18, 19, 21, 20 of 24 each | 8/8, 8/8, 8/8, 7/8, 3/8 |
| I weak 40, gaps 6 to 42 dB in 6 dB steps | 24, 26, 31, 4, 0, 0, 0 of 36 each | 9, 9, 9, 8, 6, 5, 3 of 9 each (49/63) |
| I weak 34, gaps 12, 24, 36, 48 dB | 2, 3, 0, 0 of 24 each | 1/9 at each gap (4/36) |

* **Peak errors.** A/G04 and G15 peaked at 0 for −500 Hz. In A/multi five
  targets missed delay, four missed frequency and eight fell below 1,000,
  with overlap. `stats SEED 0 SOURCES` found 134,937 and 139,036 clipped
  components of 736,560 each in A/32 and A/33. In C at ≥40 dB-Hz all 200
  peaks cleared the floor, yet 29 missed frequency truth. D out-of-band
  detection was impossible by design. Aliases occurred in 16/16, 14/16 and
  0/16 at absolute 5.5, 6 and 10 kHz.
* **Carrier sign.** Pre-rotation inversion and swap preserve sign. H/240
  (normal) and H/256 (pilot invert) measured −3,500.262 and −1,000.608 Hz
  for −3,500 and −1,000 Hz. Conjugation reverses the carrier while retaining
  initial phase and physical code rate. All 24 conjugate 40 dB-Hz peaks
  reversed sign. H/272 and H/279 measured −1,007.550 and +1,000.577 Hz for
  +1,000 and −1,000 Hz, then lost lock. Only H/274 remained (+500 to −500.136 Hz).
* **Near-far.** Strong sources yielded 301/348 correct peaks and 99/99
  matched locks. The table pools three frequency separations with only three
  streams per gap and spacing. In 25 weak matches the original peak fell
  below the floor, consistent with residual acquisition.

The original variance is a nominal amplitude model. For integer `n > 0`,
uniform noise has variance `n²/3` before rounding and `n²/3 + 1/6` after
rounding at zero signal (341.5 at 32). For a fixed unclipped signal subtract
its squared distance to the nearest integer from the latter. Blank input has
zero variance. Acquisition also tests adjacent ±500 Hz mixers. Loss can
follow three NH misses in five periods or zero energy. K changes dwell only.
The independent integration-length comparison at `c364554` is separate.
`summary.json` retains the C search scopes, D frequencies, F delays, per-cell
intervals, conditional errors and `lock_audit` rows. Small synthetic samples
and shared IQ limit inference across PRNs, settings and real recordings.
