# GPS L5 acquisition by integration length (#34 supplement)

**The production 12 ms search nominated at least one peak in 18 of 32
noise-only streams. None produced a `Lock`.** At the same threshold, 6 ms
produced false locks in 17 of 32 streams. In 48 paired signal streams the
12 ms control matched 23 targets and the 18 ms comparison matched 24.
Only 12 ms is used in production. The 6 and 18 ms arms are experimental
comparisons at the unchanged production threshold. For the main study's
denominators and final treatment of the initial review findings, see
[l5-pfa.md](l5-pfa.md).

## Plan fixed before measurement

This independent experiment supplements [the registered design](l5-pfa.md)
at `40342fecb02a20c3a66d66ffdf40dc0455ec8803`. Keep its 2,481 trials and
all their results separate. Block K changes the time available for retries.
Here every stream is 200 ms, with just one blind 32-PRN sweep at time zero.

* Use the unmodified 12 ms receiver as control. Compare 6 and 18 ms in
  disposable builds by changing only the PCPS prefix length in `search.rs`
  and allowing the example's PCPS-only input cap to cover that prefix.
  Keep 1 ms coherent blocks, 500 Hz spacing, ±5 kHz range, the relative
  floor, NH confirmation, tracking and cancellation gates fixed. All three
  arms end PCPS before the first NH confirmation prompt at ≥20 ms.
* Reuse `l5_pfa` signed Int8 IQ at 30.69 Msps, zero IF and uniform noise
  half-width 32. In order, use 32 noise-only seeds and 16 single Q5 pilot
  seeds at each nominal 34, 36 and 40 dB-Hz. Use `trial_seed("INT34", str(c), i)`
  from `scripts/l5_pfa.py`, `c = 0` for noise, and zero-based `i` within level.
  Use `rand_prn(seed, 1)`, `amp_for_cn0(c)`, `rand_interior_delay(seed, 2)`,
  `500 * draw_int(seed, 3, -9, 9 - i%2) + 250 * (i%2)` Hz and `rand_nh(seed, 4)`.
  This gives eight grid and eight half-bin signals per level, normal polarity,
  NH20, no I5. All 80 seeds are distinct and disjoint from the registered set.
  The SHA-256 of `plan_text` for these 80 `proc` rows in order is
  `7af74fa945c692bb9989b21c36fcbc74768f6c3e05c88f1022a590a6fa20b0da`.
* Replay identical generator settings and seeds across arms. Retrieve the
  target peak's coordinates with a paired single-PRN `pcps` call and require
  equality of its reported ratio with the full sweep. Score the winning cell
  per PRN at `ratio >= max(3.4, 0.01 * max_ratio_over_32)`. Count correct
  detections only within 3 samples circularly modulo 30,690 and 250 Hz of
  injection, inclusive. Count actual `Lock` events separately. A target match
  requires both `Lock` and first `Prompt` within 3 samples, first `Prompt`
  within 100 Hz and exact injected NH20. Report wrong targets and retention
  separately. Delays are interior (579–29,208 samples) so these first-sweep
  comparisons avoid code-period ambiguity.
* Report counts and rates by length and level, conditional absolute code and
  frequency errors for correct peaks and matched locks, absent-PRN nominations
  and locks per searched absent PRN and per stream with any event. Use all
  seeds, no retuning or exclusions. Compare paired outcomes against 12 ms.
  Use stream-level 95% Wilson intervals with two-sided exact Clopper–Pearson
  limits at 0 or all successes. PRNs within a stream and lengths within a
  seed are dependent. Treat pooled PRN fractions as descriptive.

## Reproduction

The plan was committed in `6f81f26865e05e9e7c3e48842b2b7d8950aa77a1` before
measurement. To reproduce the tables, use `scripts/l5_pfa_integration.py`
from `c364554` with `scripts/l5_pfa.py` from `40342fe`. Both files are present
at `c364554`. The runner imports the helper from its own directory and does
not require the `c364554` commit object when those files are available.
If the release checkout has a different helper, place the two recorded
versions together in a separate directory and invoke that copy of the runner
from the repository root.

The first command uses `git archive` to read `Cargo.toml`, `Cargo.lock` and
`crates/` at `40342fecb02a20c3a66d66ffdf40dc0455ec8803`. Full Git history is
optional. A shallow clone must contain that commit and the required objects.
A source archive alone cannot supply them. The build also requires `tar` and
the locked Cargo dependencies cached locally. The second command uses only
the two Python scripts and the saved `.plan` and `.jsonl` files for all three
lengths under `target/l5-integration/`. It skips Git and Cargo.

```sh
python3 -B scripts/l5_pfa_integration.py
python3 -B scripts/l5_pfa_integration.py --analyze
```

The [current runner](../../scripts/l5_pfa_integration.py) also accepts `--out target/qa/paired-01` on both commands. Use a new directory for each measurement. With `--analyze`, it recomputes the scores, compares an existing `summary.json` and preserves the original on disagreement. The pinned sources, plan and scoring rules remain the same.

The script archives the pinned Rust sources under `target/l5-integration/`,
builds offline in release mode with two jobs and runs with two Rayon threads.
In `search.rs` the minimum length, zero test and FFT input slice all use the
same prefix. Only the 18 ms `pcps` probe needs the generator's 12 ms input
cap raised. `Gen::block` depends on the seed, source and sample index, so
resetting the generator reproduces each prefix. The 200 ms `proc` driver is
unchanged. The scratch sources are discarded. Plans, raw JSONL and
`summary.json` stay under the supplement's target directory. Each length
uses 80 streams plus 48 coordinate probes. The probes add no independent
observations. The script checks each seed, duration, PRN set, peak ratio and
distance from the threshold at the driver's printed precision. A clean rebuild
replayed the first noise stream, last signal stream and corresponding probe
at each length. All reported fields agreed after renumbering the batch IDs.

## Supplementary measurements

All 240 sweeps emitted 32 original `Search` events each. All 144 target
probes matched their sweep ratios exactly to nine decimal places. The
largest ratio was 13.61549, so the threshold stayed at 3.4 throughout and
the residual search never ran. The smallest distance to the gate was
0.000726. Brackets give 95% stream intervals in percent. Each signal row
has 16 streams. A nomination is the PRN's winning cell above the gate, with
no truth test. Every target `Lock` matched and was retained at 200 ms.
There were zero wrong target locks in every row.

| PCPS ms | Q5 dB-Hz | Target nominations | Correct peak, % [95%] | Matched `Lock`, % [95%] |
|---:|---:|---:|---|---|
| 6 | 34 | 16 | 1/16, 6.25 [1.1, 28.3] | 1/16, 6.25 [1.1, 28.3] |
| 6 | 36 | 16 | 2/16, 12.5 [3.5, 36.0] | 2/16, 12.5 [3.5, 36.0] |
| 6 | 40 | 16 | 13/16, 81.25 [57.0, 93.4] | 16/16, 100 [79.4, 100] |
| **12** | 34 | 2 | 2/16, 12.5 [3.5, 36.0] | 2/16, 12.5 [3.5, 36.0] |
| **12** | 36 | 5 | 5/16, 31.25 [14.2, 55.6] | 5/16, 31.25 [14.2, 55.6] |
| **12** | 40 | 16 | 15/16, 93.75 [71.7, 98.9] | 16/16, 100 [79.4, 100] |
| 18 | 34 | 3 | 3/16, 18.75 [6.6, 43.0] | 3/16, 18.75 [6.6, 43.0] |
| 18 | 36 | 5 | 5/16, 31.25 [14.2, 55.6] | 5/16, 31.25 [14.2, 55.6] |
| 18 | 40 | 16 | 16/16, 100 [79.4, 100] | 16/16, 100 [79.4, 100] |

At 40 dB-Hz, three 6 ms peaks and one 12 ms peak had the right delay and
a 500 Hz error. `Track::acquire` tests adjacent mixers and recovered all
four. Across the 48 pairs relative to 12 ms, 6 ms gained one correct peak
and lost seven, gaining one matched lock and losing five. At 18 ms the
corresponding gains/losses were 3/1 peaks and 2/1 locks. The net gain of
one lock gives little evidence for changing production integration.

### Absent PRNs and false alarms

Noise-only streams have 32 absent PRNs each. Signal streams have 31.
PRN fractions describe the maximum over 644,490 searched cells per PRN.
The two stream columns count inputs with at least one event of that type.

| ms | Input dB-Hz | Nominated / absent PRNs | Any nomination, % [95%] | False `Lock` / absent PRNs | Any false `Lock`, % [95%] |
|---:|---:|---|---|---|---|
| 6 | noise | 1024/1024 (100%) | 32/32, 100 [89.1, 100] | 20/1024 (1.95%) | 17/32, 53.13 [36.4, 69.1] |
| 6 | 34 | 496/496 (100%) | 16/16, 100 [79.4, 100] | 5/496 (1.01%) | 5/16, 31.25 [14.2, 55.6] |
| 6 | 36 | 496/496 (100%) | 16/16, 100 [79.4, 100] | 2/496 (0.40%) | 2/16, 12.5 [3.5, 36.0] |
| 6 | 40 | 496/496 (100%) | 16/16, 100 [79.4, 100] | 4/496 (0.81%) | 4/16, 25 [10.2, 49.5] |
| **12** | noise | 24/1024 (2.34%) | 18/32, 56.25 [39.3, 71.8] | 0/1024 (0%) | 0/32, 0 [0, 10.9] |
| **12** | 34 | 13/496 (2.62%) | 6/16, 37.5 [18.5, 61.4] | 0/496 (0%) | 0/16, 0 [0, 20.6] |
| **12** | 36 | 15/496 (3.02%) | 10/16, 62.5 [38.6, 81.5] | 0/496 (0%) | 0/16, 0 [0, 20.6] |
| **12** | 40 | 10/496 (2.02%) | 7/16, 43.75 [23.1, 66.8] | 0/496 (0%) | 0/16, 0 [0, 20.6] |
| 18 | noise | 0/1024 (0%) | 0/32, 0 [0, 10.9] | 0/1024 (0%) | 0/32, 0 [0, 10.9] |
| 18 | 34 | 0/496 (0%) | 0/16, 0 [0, 20.6] | 0/496 (0%) | 0/16, 0 [0, 20.6] |
| 18 | 36 | 0/496 (0%) | 0/16, 0 [0, 20.6] | 0/496 (0%) | 0/16, 0 [0, 20.6] |
| 18 | 40 | 0/496 (0%) | 0/16, 0 [0, 20.6] | 0/496 (0%) | 0/16, 0 [0, 20.6] |

All 31 false locks in the 6 ms arm produced a `Loss` within 200 ms. Counting
only retained channels would miss every one. The noise-only median winning
ratios were 4.216, 3.000 and 2.530 at 6, 12 and 18 ms respectively. Changing
the number of noncoherent sums changes the noise distribution under a fixed
gate. The two 0/32 results each allow a stream probability up to 10.9% at
the two-sided 95% exact limit. They provide no rare-event guarantee.

### Absolute errors on correct peaks and matched locks

Each entry is mean / maximum. Code errors use samples (3 per chip), frequency
errors use Hz. `Lock` and first `Prompt` code errors were identical throughout.
The driver prints first-prompt Doppler to 0.001 Hz. The JSON summary also
contains the minima, medians and empirical 95th percentiles.

| ms | dB-Hz | Peaks | Peak samples | Peak Hz | Locks | Lock / prompt samples | First prompt Hz |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 | 34 | 1 | 0/0 | 250/250 | 1 | 0/0 | 0.864/0.864 |
| 6 | 36 | 2 | 0/0 | 0/0 | 2 | 0/0 | 0.379/0.562 |
| 6 | 40 | 13 | 0/0 | 153.846/250 | 16 | 0/0 | 0.481/1.088 |
| **12** | 34 | 2 | 0/0 | 125/250 | 2 | 0/0 | 0.809/0.864 |
| **12** | 36 | 5 | 0.2/1 | 100/250 | 5 | 0.2/1 | 0.836/1.411 |
| **12** | 40 | 15 | 0.333/1 | 133.333/250 | 16 | 0.3125/1 | 0.458/1.088 |
| 18 | 34 | 3 | 0/0 | 83.333/250 | 3 | 0/0 | 1.088/1.645 |
| 18 | 36 | 5 | 0.2/1 | 50/250 | 5 | 0.2/1 | 0.876/1.411 |
| 18 | 40 | 16 | 0.4375/1 | 125/250 | 16 | 0.4375/1 | 0.472/1.088 |

These conditional errors exclude misses. With one to five successes in
some rows they are imprecise. The design covers synthetic Q5 only, one noise
level, a fixed grid/half-bin mixture, interior delays and a single sweep.
Intervals describe each sampled group separately. They do not account for
multiple comparisons or support claims about real RF, long-run tracking,
other coherent lengths or a constant false-alarm calibration.

Raw JSONL SHA-256 on the measurement build (Rust 1.100.1, Python 3.9.6)

| ms | Digest |
|---:|---|
| 6 | `461df2f80778b7d45a60954b4fd247b760062fcad004e854c1f1bc5efff34bb2` |
| 12 | `20342a555ad456b11fc302d3828adc9051a64d97420be5d3f26aad834a31f0ee` |
| 18 | `b0f8f6872ea337c6fb7bb363bd3730e17995c5f62814c59805c592ecdaa9837c` |

## Independent review of the initial registration at `40342fe`

All findings below apply only to the initial design, driver and analysis
script at `40342fe`. The review used plan construction and fabricated output
rows. It did not run the registered trials or external 20 + 8 cases, inspect
main trial outputs or assess later revisions. See [l5-pfa.md](l5-pfa.md) for
the main study's denominators and how the findings were handled.

**Inputs agree.** The receiver sources match `7dae48c5`. The six plan fields
and eight source fields agree with the Rust parser. The nine block counts
are 38, 90, 596, 596, 302, 94, 280, 447 and 38, totaling 1,978 PCPS and 503
process rows with 2,481 unique seeds. The full plan digest is
`e6ad1f57fd9f059b7dd1b0f03f186a82f5043e5e030457feb6d777b3eb030b85`.
The literal seed prefix is `0000004c35504641|` and the stratum in the hash
is the builder's seed tag, sometimes different from the displayed label.
Random phase, carrier sign under conjugation, physical code Doppler and
NH indexing agree with the generator. Both sets of 32 primary-code advances,
feedback taps and both NH sign tables agree with the receiver. `swap` acts
before carrier rotation. The optional 20 + 8 parser accepted fabricated
rows in the existing `l5_acquisition` output format.
The 3.4 gate and 1% guard apply to the searched set. The process path also
tests neighboring ±500 Hz mixers before the ±300 Hz NH refinement. Loss can
also follow three NH misses in five periods or zero energy.

**C/N₀ is nominal.** Before rounding, each component has uniform noise
variance `n²/3`. For integer `n > 0` and zero signal, rounding places half
weight at each endpoint, giving `n²/3 + 1/6` (341.5 at `n = 32`). For a fixed
unclipped signal, subtract its squared distance to the nearest integer from
this rounded variance. The script's `n²/3 + 1/12` is a quantization model.
At `n = 0` there is no random noise. Block I stays below 92 in magnitude
including noise. The two eight-source A vectors can clip after summation
despite each source's amplitude of 48. Their zero added noise does not
guarantee a linear mixture.

**Two time references affect lock truth.** `eval_proc` compares modulo delay
and NH with the injection at time zero. For sample `s`, use the nearest
injected period `j = round((s - delay) * (1 + hz/RF) / MS)` to audit the
boundary `delay + j * MS / (1 + hz/RF)` and prompt NH `(nh + j) mod 20`.
`Track::acquire` advances a zero lag to `MS` for correlation, while `Lock`
keeps zero. An ideal A/G01 prompt at `MS` therefore has NH 0, and the frozen
check expects 19. Another fabricated example, the first K/34/1200 signal,
has −4,500 Hz and delay 81. A correct first lock at 1 s plus 198 samples
is scored 117 samples away. Of 24 longer K signal streams, 23 have nonzero
Doppler. These examples demonstrate how the initial scoring rule can reject
a correct lock. They do not quantify the effect on the registered trials.
Any time-adjusted analysis should be labeled separately from the frozen scores.

**Denominators matter.** Each `search` peak maximizes over 21 Doppler rows
and 30,690 delays. A per-PRN exceedance measures selection of a winning cell.
It cannot estimate the probability for one preselected delay–Doppler cell.
Use actual pending-PRN `Search` events for exposure. Blank IQ emits none,
and K can stop blind searches after a lock. The driver keeps only a count
and maximum ratio per PRN. For repeated sweeps, `absent_nomination_rate`
divides a count of PRNs ever over 3.4 by a count of searches. This also
omits the relative guard. Use PRN-stream entries for that maximum, or keep
individual sweep peaks for a sweep rate. In A/multi the same absent counts
are copied to every source. Avoid summing them eight times. The signal
false-lock totals cover absent PRNs. Wrong targets count at most once per
injected PRN using its first lock and prompt, excluding NH10 controls.
Check any lock in those controls separately. Later segment truth cannot be
reconstructed from first/last prompts alone. Use the stream as the unit for
intervals because PRNs share IQ. The Wilson and endpoint formulas check out.

**Reporting at `40342fe`.** Fabricated rows reproduced four failures in the
initial `scripts/l5_pfa.py` even though its Python `selftest` passed.

| Location at `40342fe` | Failure | Interpretation |
|---|---|---|
| `aggregate`, line 815 | `IndexError` on `noise_long` | K has no `=` in this label. Full aggregation stops before writing a summary. |
| `render_markdown`, line 1063 | `KeyError` on `detected` | A process rows have `matched` and lock errors. |
| `render_markdown`, line 1075 | `KeyError` on `p99` | `dist_stats` only emits p50 and p95 quantiles. |
| `pct`, line 1019 | `TypeError` on a `None` rate | Blank B2 has zero search opportunities. Its per-search rate is undefined. |

The analyzer pools D frequencies within grid/half groups, F delays within
levels and C single/all-PRN trials. Preserve those distinctions when making
cell-specific claims. Check all nine raw row counts and seeds before citing
the full digest, since analysis skips absent blocks and the digest always
covers every planned block. These observations apply to `40342fe` only.

L5 `rustfmt --check` and `gnss-core --lib` Clippy with `-D warnings` passed
for all three lengths. The unmodified `l5_pfa.rs` example has pre-existing
format differences and Clippy diagnostics at lines 74, 185 and 538
(`type_complexity`, `needless_range_loop`, `collapsible_match`). This
supplement adds no Rust source or runtime option.
