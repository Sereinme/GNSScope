# GPS L5 acquisition by integration length (#34 supplement)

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
