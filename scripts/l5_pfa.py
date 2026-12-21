#!/usr/bin/env python3
"""Pre-registered L5 acquisition statistical validation (#34).

Calls the production receiver (`crates/gnss-core/src/l5.rs`, frozen at
7dae48c5026b9843da7980c0423739c0fe2ed93d) through the standalone example
`crates/gnss-core/examples/l5_pfa.rs`. The generator, truth criteria, strata,
sample counts and seeds in this file are frozen before the confirmatory run;
see `docs/validation/l5-pfa.md`.

Subcommands:
  selftest  internal statistics/plan checks and the Rust generator selftest
  plan      write the deterministic per-block plan files and their digests
  run       execute the plans with the receiver binary, analyze, render tables
  analyze   re-analyze existing raw JSONL output without running the receiver
  independent  run just the external matrix and holdout regressions

Only repository-relative paths and hashes of external files are written to the
summary; no local machine paths are recorded.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

# --------------------------------------------------------------------------
# Frozen production thresholds (crates/gnss-core/src/l5.rs, l5/search.rs,
# l5/track.rs at baseline 7dae48c5026b9843da7980c0423739c0fe2ed93d).
# --------------------------------------------------------------------------
BASELINE = "7dae48c5026b9843da7980c0423739c0fe2ed93d"
REGISTERED_PLAN = "e6ad1f57fd9f059b7dd1b0f03f186a82f5043e5e030457feb6d777b3eb030b85"
FS = 30_690_000
MS = 30_690                      # 3 samples/chip, 10230 chips
RF = 1_176_450_000.0
NOMINATION = 3.4                 # l5.rs NOMINATION
RELATIVE_FLOOR = 0.01            # l5.rs RELATIVE_FLOOR (20 dB)
DOPPLER_STEP_HZ = 500.0          # l5/search.rs bin step
DOPPLER_BINS = tuple(range(-10, 11))  # -5000..=+5000 Hz
COHERENT_MS = 1
NONCOHERENT = 12
SEARCH_WINDOW_MS = COHERENT_MS * NONCOHERENT
PROCESS_CHUNK_MS = 200
NH_SYNC_WINDOW_MS = 100          # 20..=119 ms in Track::acquire
NH_SYNC_HZ_STEP = 10.0
NH_SYNC_HZ_RANGE = 300.0
TRACK_POWER_GATE = 6.0           # Track::run: power < 6
TRACK_COHERENT_GATE = 0.3        # Track::run: coh < 0.3
CONFIRM_ENERGY_RATIO = 6.0       # Track::confirms: sum >= 6 * energy
CANCEL_RESIDUAL_FRACTION = 1.0 / (20 * MS)

# --------------------------------------------------------------------------
# Frozen truth criteria and statistical conventions.
# --------------------------------------------------------------------------
DELAY_TOL_SAMPLES = 3            # 1 chip = 3 samples, circular modulo MS
PCPS_FREQ_TOL_HZ = 250.0         # half of the 500 Hz Doppler bin
LOCK_FREQ_TOL_HZ = 100.0         # first Prompt Doppler vs true Doppler
GRID_RATIO_MIN = 1000.0          # noiseless grid vector ratio floor
CI_Z = 1.959963984540054         # 95% normal quantile
ALPHA = 0.05

# Master seed and derivation; every trial seed is printed in the plan.
MASTER_SEED = 0x4C35504641       # ASCII "L5PFA"
MASK64 = (1 << 64) - 1

BLOCKS = ("A", "B", "C", "D", "F", "G", "H", "I", "K")
NOISE_LEVEL = 32                 # Int8 uniform half-width used unless stated


def sigma2(noise: int) -> float:
    """Frozen nominal variance model used for amplitude labels only."""
    return noise * noise / 3.0 + 1.0 / 12.0


def amp_for_cn0(cn0_dbhz: float, noise: int = NOISE_LEVEL) -> float:
    """Pilot amplitude for C/N0 = 10 log10(A^2 FS / (2 sigma^2))."""
    return math.sqrt(10.0 ** (cn0_dbhz / 10.0) * 2.0 * sigma2(noise) / FS)


# --------------------------------------------------------------------------
# Deterministic seed and draw helpers.
# --------------------------------------------------------------------------
def splitmix64(x: int) -> int:
    x = (x + 0x9E3779B97F4A7C15) & MASK64
    z = x
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
    return (z ^ (z >> 31)) & MASK64


def trial_seed(block: str, stratum: str, index: int) -> int:
    text = f"{MASTER_SEED:016x}|{block}|{stratum}|{index}".encode()
    return int.from_bytes(hashlib.sha256(text).digest()[:8], "big")


def draw(seed: int, salt: int) -> float:
    x = (seed ^ ((salt * 0x9E3779B97F4A7C15) & MASK64)
         ^ 0xD1B54A32D192ED03) & MASK64
    return splitmix64(x) / float(1 << 64)


def draw_int(seed: int, salt: int, lo: int, hi: int) -> int:
    return lo + int(draw(seed, salt) * (hi - lo + 1))


def rand_prn(seed: int, salt: int) -> int:
    return draw_int(seed, salt, 1, 32)


def rand_grid_hz(seed: int, salt: int, k_lo: int = -10, k_hi: int = 10) -> float:
    return DOPPLER_STEP_HZ * draw_int(seed, salt, k_lo, k_hi)


def rand_nh(seed: int, salt: int) -> int:
    return draw_int(seed, salt, 0, 19)


def rand_interior_delay(seed: int, salt: int) -> int:
    """Chip-aligned sample delay at least 20 chips from either boundary."""
    return 3 * draw_int(seed, salt, 20, 10209)


# --------------------------------------------------------------------------
# Plan model.
# --------------------------------------------------------------------------
@dataclass(frozen=True)
class Source:
    prn: int
    amp: float
    delay: int
    hz: float
    nh: int
    data: bool = False
    pol: str = "normal"
    nhseq: str = "nh20"

    def line(self) -> str:
        return (f"{self.prn},{self.amp:.9f},{self.delay},{self.hz:.3f},"
                f"{self.nh},{int(self.data)},{self.pol},{self.nhseq}")


@dataclass
class Trial:
    block: str
    stratum: str
    seed: int
    kind: str                    # "pcps" or "proc"
    noise: int
    ms: int
    prns: list[int] | None       # None means all 32
    sources: list[Source]
    truth: dict = field(default_factory=dict)

    def plan_line(self) -> str:
        prn_text = "all" if self.prns is None else ",".join(map(str, self.prns))
        src_text = ";".join(s.line() for s in self.sources) if self.sources else "-"
        return f"{self.kind} {self.seed} {self.noise} {self.ms} {prn_text} {src_text}"


def single(block, stratum, seed, trial_kind, noise, ms, prns_override, src, **truth):
    prns = ([src.prn] if prns_override == "single" else
            None if prns_override == "all" else [src.prn])
    return Trial(block, stratum, seed, trial_kind, noise, ms, prns, [src], truth)


# --------------------------------------------------------------------------
# Frozen block definitions.
# --------------------------------------------------------------------------
def block_a() -> list[Trial]:
    """A: noiseless, grid-aligned independent vector check."""
    trials: list[Trial] = []
    for p in range(1, 33):
        seed = trial_seed("A", "vector", p - 1)
        delay = 3 * ((p * 953) % 10230)
        hz = DOPPLER_STEP_HZ * ((p % 11) - 5)
        nh = (p * 7) % 20
        src = Source(p, 48.0, delay, hz, nh, False, "normal", "nh20")
        trials.append(Trial(
            "A", "vector", seed, "pcps", 0, SEARCH_WINDOW_MS, [p], [src],
            {"kind": "vector", "prn": p, "delay": delay, "hz_eff": hz, "nh": nh}))
    for k in range(2):
        seed = trial_seed("A", "multi", k)
        used: set[int] = set()
        sources: list[Source] = []
        for j in range(8):
            p = draw_int(seed, 100 + j, 1, 32)
            while p in used:
                p = p % 32 + 1
            used.add(p)
            sources.append(Source(
                p, 48.0, rand_interior_delay(seed, 200 + j),
                rand_grid_hz(seed, 300 + j), rand_nh(seed, 400 + j)))
        trials.append(Trial(
            "A", "multi", seed, "pcps", 0, SEARCH_WINDOW_MS, None, sources,
            {"kind": "vector", "prns": [s.prn for s in sources]}))
    configs = [
        (7, 301, 0.0, 2),
        (1, 0, 1500.0, 19),
        (32, MS - 1, -5000.0, 10),
        (19, MS // 2, -2500.0, 0),
    ]
    for k, (p, delay, hz, nh) in enumerate(configs):
        seed = trial_seed("A", "lock", k)
        src = Source(p, 48.0, delay, hz, nh)
        trials.append(Trial(
            "A", "lock", seed, "proc", 0, PROCESS_CHUNK_MS, None, [src],
            {"kind": "single", "prn": p, "delay": delay, "hz_eff": hz, "nh": nh}))
    return trials


def block_b() -> list[Trial]:
    """B: pure noise, PCPS exceedance and process false locks."""
    trials: list[Trial] = []
    for noise, n in ((8, 12), (32, 12), (64, 12), (120, 4)):
        for k in range(n):
            seed = trial_seed("B", f"noise_pcps_{noise}", k)
            trials.append(Trial(
                "B", f"noise={noise}", seed, "pcps", noise, SEARCH_WINDOW_MS,
                None, [], {"kind": "noise"}))
    for noise, n in ((8, 16), (32, 16), (64, 16), (0, 2)):
        for k in range(n):
            seed = trial_seed("B", f"noise_proc_{noise}", k)
            trials.append(Trial(
                "B", f"noise={noise}", seed, "proc", noise, PROCESS_CHUNK_MS,
                None, [], {"kind": "noise"}))
    return trials


def block_c() -> list[Trial]:
    """C: single pilot, normal polarity, C/N0 sweep (PCPS and process)."""
    trials: list[Trial] = []
    for i, cn0 in enumerate((26, 30, 32, 34, 36, 38, 40, 42, 46, 50)):
        stratum = f"cn0={cn0}"
        for k in range(48):
            seed = trial_seed("C", f"pcps_single_{cn0}", k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                         rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                         rand_nh(seed, 4))
            trials.append(single("C", stratum, seed, "pcps", NOISE_LEVEL,
                                 SEARCH_WINDOW_MS, "single", src,
                                 kind="single", cn0=cn0, delay=src.delay,
                                 hz_eff=src.hz, nh=src.nh, mode="single"))
        for k in range(2):
            seed = trial_seed("C", f"pcps_all_{cn0}", k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                         rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                         rand_nh(seed, 4))
            trials.append(single("C", stratum, seed, "pcps", NOISE_LEVEL,
                                 SEARCH_WINDOW_MS, "all", src,
                                 kind="single", cn0=cn0, delay=src.delay,
                                 hz_eff=src.hz, nh=src.nh, mode="all32"))
    for cn0, n in ((28, 8), (32, 12), (34, 16), (36, 16), (38, 16),
                   (40, 12), (44, 8), (50, 8)):
        for k in range(n):
            seed = trial_seed("C", f"proc_{cn0}", k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                         rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                         rand_nh(seed, 4))
            trials.append(single("C", f"cn0={cn0}", seed, "proc", NOISE_LEVEL,
                                 PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=cn0, delay=src.delay,
                                 hz_eff=src.hz, nh=src.nh))
    return trials


def block_d() -> list[Trial]:
    """D/E: Doppler grid, half-bin offsets, out-of-range band edges."""
    trials: list[Trial] = []
    grid = (-5000.0, -2500.0, -500.0, 0.0, 500.0, 2500.0, 5000.0)
    half = (-4750.0, -3250.0, -2250.0, -1250.0, -750.0, -250.0,
            250.0, 750.0, 1250.0, 2250.0, 3250.0, 4750.0)
    for cn0 in (34, 40):
        for i, hz in enumerate(grid):
            for k in range(16):
                seed = trial_seed("D", f"grid_pcps_{cn0}", i * 1000 + k)
                src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                             rand_interior_delay(seed, 2), hz, rand_nh(seed, 4))
                trials.append(single("D", f"grid_cn0={cn0}", seed, "pcps",
                                     NOISE_LEVEL, SEARCH_WINDOW_MS, "single", src,
                                     kind="single", cn0=cn0, delay=src.delay,
                                     hz_eff=hz, nh=src.nh))
        for i, hz in enumerate(half):
            for k in range(12):
                seed = trial_seed("D", f"half_pcps_{cn0}", i * 1000 + k)
                src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                             rand_interior_delay(seed, 2), hz, rand_nh(seed, 4))
                trials.append(single("D", f"half_cn0={cn0}", seed, "pcps",
                                     NOISE_LEVEL, SEARCH_WINDOW_MS, "single", src,
                                     kind="single", cn0=cn0, delay=src.delay,
                                     hz_eff=hz, nh=src.nh))
    for i, hz in enumerate((-10000.0, -6000.0, -5500.0, 5500.0, 6000.0, 10000.0)):
        for k in range(8):
            seed = trial_seed("D", "out_pcps", i * 1000 + k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(48),
                         rand_interior_delay(seed, 2), hz, rand_nh(seed, 4))
            trials.append(single("D", "out_of_range", seed, "pcps", NOISE_LEVEL,
                                 SEARCH_WINDOW_MS, "single", src,
                                 kind="single", cn0=48, delay=src.delay,
                                 hz_eff=hz, nh=src.nh, expect_miss=True))
    for i, hz in enumerate((-5000.0, -2250.0, 0.0, 250.0, 3250.0, 5000.0)):
        for k in range(6):
            seed = trial_seed("D", "proc_hz", i * 1000 + k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(40),
                         rand_interior_delay(seed, 2), hz, rand_nh(seed, 4))
            trials.append(single("D", "proc_hz", seed, "proc", NOISE_LEVEL,
                                 PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=40, delay=src.delay,
                                 hz_eff=hz, nh=src.nh))
    return trials


def block_f() -> list[Trial]:
    """F: code-period boundary delays, with and without Doppler code drift."""
    trials: list[Trial] = []
    delays = (0, 1, 2, 3, MS - 3, MS - 2, MS - 1, MS // 2)
    for cn0 in (34, 40):
        for i, delay in enumerate(delays):
            for k in range(16):
                seed = trial_seed("F", f"pcps_{cn0}", i * 1000 + k)
                src = Source(rand_prn(seed, 1), amp_for_cn0(cn0), delay,
                             rand_grid_hz(seed, 3), rand_nh(seed, 4))
                trials.append(single("F", f"delay_cn0={cn0}", seed, "pcps",
                                     NOISE_LEVEL, SEARCH_WINDOW_MS, "single", src,
                                     kind="single", cn0=cn0, delay=delay,
                                     hz_eff=src.hz, nh=src.nh))
    for i, delay in enumerate((0, 1, 2, MS - 1, MS // 2)):
        for k in range(6):
            seed = trial_seed("F", "proc_delay", i * 1000 + k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(40), delay,
                         rand_grid_hz(seed, 3), rand_nh(seed, 4))
            trials.append(single("F", "proc_delay", seed, "proc", NOISE_LEVEL,
                                 PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=40, delay=delay,
                                 hz_eff=src.hz, nh=src.nh))
    combos = ((0, 4750.0), (0, -4750.0), (MS - 1, 4750.0), (MS - 1, -4750.0))
    for i, (delay, hz) in enumerate(combos):
        for k in range(4):
            seed = trial_seed("F", "proc_delay_doppler", i * 1000 + k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(40), delay, hz,
                         rand_nh(seed, 4))
            trials.append(single("F", "proc_delay_doppler", seed, "proc",
                                 NOISE_LEVEL, PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=40, delay=delay,
                                 hz_eff=hz, nh=src.nh))
    return trials


def block_g() -> list[Trial]:
    """G: all 20 NH offsets, NH10 negative control, I5-data-present control."""
    trials: list[Trial] = []
    for nh in range(20):
        for k in range(4):
            seed = trial_seed("G", "nh_offsets", nh * 1000 + k)
            src = Source(rand_prn(seed, 1), amp_for_cn0(40),
                         rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                         nh)
            trials.append(single("G", f"nh={nh}", seed, "proc", NOISE_LEVEL,
                                 PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=40, delay=src.delay,
                                 hz_eff=src.hz, nh=nh))
    for k in range(8):
        seed = trial_seed("G", "nh10_negative", k)
        nh = rand_nh(seed, 4)
        src = Source(rand_prn(seed, 1), amp_for_cn0(44),
                     rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                     nh, False, "normal", "nh10")
        trials.append(single("G", "nh10_negative", seed, "proc", NOISE_LEVEL,
                             PROCESS_CHUNK_MS, "all", src,
                             kind="single", cn0=44, delay=src.delay,
                             hz_eff=src.hz, nh=nh, expect_miss=True))
    for k in range(6):
        seed = trial_seed("G", "data_present", k)
        nh = rand_nh(seed, 4)
        src = Source(rand_prn(seed, 1), amp_for_cn0(40),
                     rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                     nh, True)
        trials.append(single("G", "data_present", seed, "proc", NOISE_LEVEL,
                             PROCESS_CHUNK_MS, "all", src,
                             kind="single", cn0=40, delay=src.delay,
                             hz_eff=src.hz, nh=nh))
    return trials


def _polarity_source(seed: int, cn0: float, mode: str) -> Source:
    prn = rand_prn(seed, 1)
    delay = rand_interior_delay(seed, 2)
    nh = rand_nh(seed, 4)
    if mode == "conjugate":
        sign = 1 if draw(seed, 5) < 0.5 else -1
        hz = DOPPLER_STEP_HZ * sign * draw_int(seed, 3, 1, 10)
    else:
        hz = rand_grid_hz(seed, 3)
    return Source(prn, amp_for_cn0(cn0), delay, hz, nh, True, mode, "nh20")


def block_h() -> list[Trial]:
    """H: I/Q polarity variants with I5 data present."""
    trials: list[Trial] = []
    modes = ("normal", "phase180", "pilot_invert", "swap", "conjugate")
    for cn0 in (34, 40):
        for mi, mode in enumerate(modes):
            for k in range(24):
                seed = trial_seed("H", f"pcps_{mode}_{cn0}", k)
                src = _polarity_source(seed, cn0, mode)
                hz_eff = -src.hz if mode == "conjugate" else src.hz
                trials.append(single("H", f"mode={mode},cn0={cn0}", seed, "pcps",
                                     NOISE_LEVEL, SEARCH_WINDOW_MS, "single", src,
                                     kind="single", cn0=cn0, delay=src.delay,
                                     hz_eff=hz_eff, nh=src.nh, pol=mode))
    for mi, mode in enumerate(modes):
        for k in range(8):
            seed = trial_seed("H", f"proc_{mode}", k)
            src = _polarity_source(seed, 40, mode)
            hz_eff = -src.hz if mode == "conjugate" else src.hz
            trials.append(single("H", f"mode={mode},proc", seed, "proc",
                                 NOISE_LEVEL, PROCESS_CHUNK_MS, "all", src,
                                 kind="single", cn0=40, delay=src.delay,
                                 hz_eff=hz_eff, nh=src.nh, pol=mode))
    return trials


def _pair(block: str, stratum: str, seed: int, kind: str, ms: int,
          weak_cn0: float, delta: float, df: float) -> Trial:
    prn_w = rand_prn(seed, 1)
    prn_s = rand_prn(seed, 2)
    if prn_s == prn_w:
        prn_s = prn_s % 32 + 1
    delay_w = rand_interior_delay(seed, 10)
    delay_s = rand_interior_delay(seed, 11)
    nh_w = rand_nh(seed, 20)
    nh_s = rand_nh(seed, 21)
    base = (-4000.0, -2000.0, 0.0, 2000.0)[draw_int(seed, 30, 0, 3)]
    hz_s = base
    hz_w = base + df
    assert -5000.0 <= hz_s <= 5000.0 and -5000.0 <= hz_w <= 5000.0
    amp_w = amp_for_cn0(weak_cn0)
    amp_s = amp_for_cn0(weak_cn0 + delta)
    assert amp_s <= 62.0, "strong amplitude must stay below Int8 clipping"
    weak = Source(prn_w, amp_w, delay_w, hz_w, nh_w)
    strong = Source(prn_s, amp_s, delay_s, hz_s, nh_s)
    prns = None if kind == "proc" else [prn_w, prn_s]
    return Trial(
        block, stratum, seed, kind, NOISE_LEVEL, ms, prns, [weak, strong],
        {"kind": "pair", "weak_cn0": weak_cn0, "delta": delta, "df": df,
         "roles": {str(prn_w): "weak", str(prn_s): "strong"},
         "targets": {str(prn_w): {"delay": delay_w, "hz_eff": hz_w, "nh": nh_w},
                     str(prn_s): {"delay": delay_s, "hz_eff": hz_s, "nh": nh_s}}})


def block_i() -> list[Trial]:
    """I: near-far strong/weak pairs."""
    trials: list[Trial] = []
    for i, delta in enumerate((6, 12, 18, 24, 30, 36, 42)):
        for fi, df in enumerate((0.0, 500.0, 2500.0)):
            stratum = f"weak40,delta={delta},df={int(df)}"
            for k in range(12):
                seed = trial_seed("I", f"pcps_a_{delta}_{int(df)}", k)
                trials.append(_pair("I", stratum, seed, "pcps",
                                    SEARCH_WINDOW_MS, 40.0, delta, df))
            for k in range(3):
                seed = trial_seed("I", f"proc_a_{delta}_{int(df)}", k)
                trials.append(_pair("I", stratum, seed, "proc",
                                    PROCESS_CHUNK_MS, 40.0, delta, df))
    for i, delta in enumerate((12, 24, 36, 48)):
        for fi, df in enumerate((0.0, 500.0, 2500.0)):
            stratum = f"weak34,delta={delta},df={int(df)}"
            for k in range(8):
                seed = trial_seed("I", f"pcps_b_{delta}_{int(df)}", k)
                trials.append(_pair("I", stratum, seed, "pcps",
                                    SEARCH_WINDOW_MS, 34.0, delta, df))
            for k in range(3):
                seed = trial_seed("I", f"proc_b_{delta}_{int(df)}", k)
                trials.append(_pair("I", stratum, seed, "proc",
                                    PROCESS_CHUNK_MS, 34.0, delta, df))
    return trials


def block_k() -> list[Trial]:
    """K: integration/dwell strata (stream length 200/1200/2200 ms)."""
    trials: list[Trial] = []
    for cn0 in (34, 36):
        for di, dwell in enumerate((200, 1200, 2200)):
            for k in range(6):
                seed = trial_seed("K", f"dwell_{cn0}_{dwell}", k)
                src = Source(rand_prn(seed, 1), amp_for_cn0(cn0),
                             rand_interior_delay(seed, 2), rand_grid_hz(seed, 3),
                             rand_nh(seed, 4))
                trials.append(single("K", f"cn0={cn0},dwell={dwell}", seed,
                                     "proc", NOISE_LEVEL, dwell, "all", src,
                                     kind="single", cn0=cn0, delay=src.delay,
                                     hz_eff=src.hz, nh=src.nh))
    for k in range(2):
        seed = trial_seed("K", "noise_long", k)
        trials.append(Trial("K", "noise_long", seed, "proc", NOISE_LEVEL, 2200,
                            None, [], {"kind": "noise"}))
    return trials


BUILDERS = {
    "A": block_a, "B": block_b, "C": block_c, "D": block_d, "F": block_f,
    "G": block_g, "H": block_h, "I": block_i, "K": block_k,
}


def build_trials() -> dict[str, list[Trial]]:
    return {name: BUILDERS[name]() for name in BLOCKS}


def plan_text(trials: list[Trial]) -> str:
    return "".join(t.plan_line() + "\n" for t in trials)


# --------------------------------------------------------------------------
# Statistics.
# --------------------------------------------------------------------------
def wilson(k: int, n: int, z: float = CI_Z) -> tuple[float, float]:
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    den = 1.0 + z * z / n
    center = (p + z * z / (2 * n)) / den
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return (max(0.0, center - half), min(1.0, center + half))


def binom_cdf(k: int, n: int, p: float) -> float:
    if k < 0:
        return 0.0
    if k >= n:
        return 1.0
    if p <= 0.0:
        return 1.0
    if p >= 1.0:
        return 0.0
    lp, lq = math.log(p), math.log1p(-p)
    lg = math.lgamma(n + 1)
    total = 0.0
    for i in range(0, k + 1):
        total += math.exp(lg - math.lgamma(i + 1) - math.lgamma(n - i + 1)
                          + i * lp + (n - i) * lq)
    return min(1.0, total)


def cp_bounds(k: int, n: int, alpha: float = ALPHA) -> tuple[float, float]:
    """Clopper-Pearson exact two-sided interval."""
    if n == 0:
        return (0.0, 1.0)
    if k == 0:
        lo = 0.0
    elif k == n:
        lo = (alpha / 2.0) ** (1.0 / n)
    else:
        target = 1.0 - alpha / 2.0
        a, b = 0.0, 1.0
        for _ in range(80):
            m = 0.5 * (a + b)
            if binom_cdf(k - 1, n, m) > target:
                a = m
            else:
                b = m
        lo = 0.5 * (a + b)
    if k == n:
        hi = 1.0
    elif k == 0:
        hi = 1.0 - (alpha / 2.0) ** (1.0 / n)
    else:
        target = alpha / 2.0
        a, b = 0.0, 1.0
        for _ in range(80):
            m = 0.5 * (a + b)
            if binom_cdf(k, n, m) > target:
                a = m
            else:
                b = m
        hi = 0.5 * (a + b)
    return (lo, hi)


def rate_block(k: int, n: int) -> dict:
    if not 0 <= k <= n:
        raise ValueError(f"invalid event count {k}/{n}")
    if n == 0:
        return {"k": 0, "n": 0, "rate": None, "wilson": None, "cp": None}
    wl, wh = wilson(k, n)
    cl, ch = cp_bounds(k, n)
    return {"k": k, "n": n, "rate": k / n,
            "wilson": [wl, wh], "cp": [cl, ch]}


def quantile(sorted_values: list[float], q: float) -> float | None:
    if not sorted_values:
        return None
    if len(sorted_values) == 1:
        return sorted_values[0]
    pos = (len(sorted_values) - 1) * q
    lo = int(math.floor(pos))
    hi = int(math.ceil(pos))
    if lo == hi:
        return sorted_values[lo]
    frac = pos - lo
    return sorted_values[lo] * (1 - frac) + sorted_values[hi] * frac


def dist_stats(values: list[float]) -> dict:
    if not values:
        return {"n": 0, "min": None, "p50": None, "p95": None, "p99": None,
                "max": None, "mean": None}
    s = sorted(float(v) for v in values)
    return {"n": len(s), "min": s[0], "p50": quantile(s, 0.5),
            "p95": quantile(s, 0.95), "p99": quantile(s, 0.99),
            "max": s[-1], "mean": sum(s) / len(s)}


# --------------------------------------------------------------------------
# Evaluation of raw receiver rows against frozen truth.
# --------------------------------------------------------------------------
def circ_err(a: int, b: int) -> int:
    d = abs(int(a) - int(b)) % MS
    return min(d, MS - d)


def evaluate(trial: Trial, row: dict) -> dict:
    if row["seed"] != trial.seed:
        raise ValueError(f"seed mismatch for {trial.block} {trial.seed}")
    ev = eval_pcps(trial, row) if trial.kind == "pcps" else eval_proc(trial, row)
    ev["id"] = row.get("id")
    # Preserve the original pooled strata and expose the design cells too.
    if trial.block == "C" and trial.kind == "pcps":
        ev["cell"] = trial.truth["mode"]
    elif trial.block == "D":
        ev["cell"] = f"hz={trial.sources[0].hz:g}"
    elif trial.block == "F":
        ev["cell"] = f"delay={trial.sources[0].delay}"
        if trial.stratum == "proc_delay_doppler":
            ev["cell"] += f",hz={trial.sources[0].hz:g}"
    return ev


def _target_truth(trial: Trial, prn: int) -> tuple[str, bool]:
    truth = trial.truth
    if truth.get("kind") == "pair":
        return truth["roles"][str(prn)], False
    return "target", bool(truth.get("expect_miss", False))


def eval_pcps(trial: Trial, row: dict) -> dict:
    peaks = {int(p["prn"]): p for p in row["peaks"]}
    ratios = [float(p["ratio"]) for p in row["peaks"]]
    max_ratio = max(ratios) if ratios else 0.0
    floor = max(NOMINATION, RELATIVE_FLOOR * max_ratio)
    out = {"block": trial.block, "kind": "pcps", "stratum": trial.stratum,
           "seed": trial.seed, "noise_level": trial.noise, "max_ratio": max_ratio,
           "floor": floor, "detections": [], "noise": None}
    if trial.truth["kind"] == "noise":
        out["noise"] = {
            "level": trial.noise, "n_peaks": len(ratios), "ratios": ratios,
            "above_nom": sum(1 for r in ratios if r >= NOMINATION),
            "above_floor": sum(1 for p in row["peaks"]
                               if float(p["ratio"]) >= floor),
            "trial_above_nom": int(max_ratio >= NOMINATION),
            "trial_above_floor": int(any(float(p["ratio"]) >= floor
                                         for p in row["peaks"])),
        }
        return out
    source_prns = {s.prn for s in trial.sources}
    absent = [p["ratio"] for p in row["peaks"] if p["prn"] not in source_prns]
    out.update(absent_entries=len(absent), absent_nominations=sum(r >= floor for r in absent),
               absent_max_ratio=max(absent, default=0.0))
    for s in trial.sources:
        role, expect_miss = _target_truth(trial, s.prn)
        hz_eff = -s.hz if s.pol == "conjugate" else s.hz
        peak = peaks.get(s.prn)
        rec = {"block": trial.block, "kind": "pcps", "stratum": trial.stratum,
               "role": role, "expect_miss": expect_miss, "prn": s.prn,
               "hz": s.hz, "peak_hz": peak["hz"] if peak is not None else None,
               "peak_found": peak is not None, "above_floor": False,
               "delay_ok": False, "freq_ok": False, "detected": False,
               "exact": False, "alias": False, "delay_err": None,
               "freq_err": None, "ratio": None}
        if peak is not None:
            delay_err = circ_err(peak["delay"], s.delay)
            freq_err = float(peak["hz"]) - hz_eff
            ratio = float(peak["ratio"])
            rec.update(ratio=ratio, delay_err=delay_err, freq_err=freq_err,
                       above_floor=ratio >= floor,
                       delay_ok=delay_err <= DELAY_TOL_SAMPLES,
                       freq_ok=abs(freq_err) <= PCPS_FREQ_TOL_HZ)
            if trial.truth["kind"] == "vector":
                rec["exact"] = bool(delay_err == 0 and freq_err == 0.0
                                    and ratio >= GRID_RATIO_MIN)
                rec["detected"] = rec["exact"]
            else:
                rec["detected"] = bool(rec["above_floor"] and rec["delay_ok"]
                                       and rec["freq_ok"])
                rec["alias"] = bool(rec["above_floor"] and rec["delay_ok"]
                                    and not rec["freq_ok"])
        out["detections"].append(rec)
    return out


def period_truth(source: Source, sample: float) -> tuple[float, int]:
    """Post-run audit at the nearest injected boundary, in absolute samples."""
    rate = 1.0 + source.hz / RF  # Physical code rate even for conjugated IQ.
    j = round((sample - source.delay) * rate / MS)
    boundary = source.delay + j * MS / rate
    return abs(sample - boundary), (source.nh + j) % 20


def eval_proc(trial: Trial, row: dict) -> dict:
    locks = row["locks"]
    losses = row["losses"]
    searches = {int(k): v for k, v in row["searches"].items()}
    prompts = {int(p["prn"]): p for p in row["prompts"]}
    retained = {int(x) for x in row["retained"]}
    source_prns = {s.prn for s in trial.sources}
    absent = {prn: v for prn, v in searches.items() if prn not in source_prns}
    absent_locks = [l for l in locks if l["prn"] not in source_prns]
    # The raw rows store only (count, max) for each pending PRN. Every
    # nonblank registered stream has complete sweeps and repeated sweeps
    # never raise the floor. Refuse to infer relative gates otherwise.
    max_ratio = max((v[1] for v in searches.values()), default=0.0)
    floor = max(NOMINATION, RELATIVE_FLOOR * max_ratio)
    if floor > NOMINATION and any(n != 1 for n, _ in searches.values()):
        raise ValueError(f"{trial.seed}: repeated sweeps with unknown relative gates")
    out = {"block": trial.block, "kind": "proc", "stratum": trial.stratum,
           "seed": trial.seed, "noise_level": trial.noise, "ms": trial.ms,
           "detections": [], "noise": None, "floor": floor,
           "false_locks_absent": len(absent_locks), "absent_locks": absent_locks,
           "losses": losses, "absent_entries": len(absent),
           "absent_opportunities": sum(v[0] for v in absent.values()),
           "absent_above_nom": sum(v[1] >= NOMINATION for v in absent.values()),
           "absent_nominations": sum(v[1] >= floor for v in absent.values()),
           "target_wrong_locks": 0, "total_lock_events": len(locks)}
    if trial.truth["kind"] == "noise":
        prns_locked = sorted({int(l["prn"]) for l in locks})
        out["noise"] = {
            "ms": trial.ms, "level": trial.noise,
            "n_lock_events": len(locks), "locked_prns": prns_locked,
            "any_lock": int(len(locks) > 0), "n_losses": len(losses),
            "n_search_entries": len(searches),
            "n_searches": out["absent_opportunities"],
            "n_above_nom": out["absent_above_nom"],
            "n_nominated": out["absent_nominations"],
            "max_search_ratio": max_ratio,
            "retained": sorted(retained),
        }
        return out
    for s in trial.sources:
        role, expect_miss = _target_truth(trial, s.prn)
        hz_eff = -s.hz if s.pol == "conjugate" else s.hz
        my_locks = [l for l in locks if int(l["prn"]) == s.prn]
        prompt = prompts.get(s.prn)
        rec = {"block": trial.block, "kind": "proc", "stratum": trial.stratum,
               "role": role, "expect_miss": expect_miss, "prn": s.prn,
               "hz": s.hz, "hz_eff": hz_eff, "nh": s.nh, "delay": s.delay,
               "nominated": searches[s.prn][1] >= floor,
               "first_doppler": None, "first_sample": None, "lock_sample": None,
               "timed_lock_err": None, "timed_prompt_err": None, "timed_nh": None,
               "n_locks": len(my_locks), "n_losses": sum(
                   1 for l in losses if int(l["prn"]) == s.prn),
               "lock_present": bool(my_locks), "delay_ok": False,
               "doppler_ok": False, "nh_ok": False, "matched": False,
               "lock_delay_err": None, "lock_sweep": None, "lock_time_s": None,
               "prompt_delay_err": None, "doppler_err": None, "nh20": None,
               "first_cn0": None, "max_cn0": None,
               "retained": s.prn in retained}
        if my_locks:
            lsample = int(my_locks[0]["sample"])
            rec["lock_sample"] = lsample
            rec["timed_lock_err"], _ = period_truth(s, lsample)
            rec["lock_delay_err"] = circ_err(lsample % MS, s.delay)
            rec["lock_sweep"] = int(lsample // FS)
            rec["lock_time_s"] = lsample / FS
        if prompt is not None:
            rec["first_sample"] = float(prompt["first_sample"])
            rec["first_doppler"] = float(prompt["first_doppler"])
            rec["timed_prompt_err"], rec["timed_nh"] = period_truth(s, rec["first_sample"])
            rec["nh20"] = int(prompt["first_nh20"])
            rec["doppler_err"] = float(prompt["first_doppler"]) - hz_eff
            rec["prompt_delay_err"] = circ_err(
                round(float(prompt["first_sample"])) % MS, s.delay)
            rec["first_cn0"] = float(prompt["first_cn0"])
            rec["max_cn0"] = float(prompt["max_cn0"])
            rec["nh_ok"] = rec["nh20"] == (s.nh % 20)
            rec["doppler_ok"] = abs(rec["doppler_err"]) <= LOCK_FREQ_TOL_HZ
        if rec["lock_delay_err"] is not None and rec["prompt_delay_err"] is not None:
            rec["delay_ok"] = bool(rec["lock_delay_err"] <= DELAY_TOL_SAMPLES
                                   and rec["prompt_delay_err"] <= DELAY_TOL_SAMPLES)
        rec["matched"] = bool(rec["lock_present"] and rec["delay_ok"]
                              and rec["doppler_ok"] and rec["nh_ok"])
        # The pre-registered 'matched' field above remains authoritative.
        rec["time_adjusted"] = bool(my_locks and prompt is not None
                                    and rec["timed_lock_err"] <= DELAY_TOL_SAMPLES
                                    and rec["timed_prompt_err"] <= DELAY_TOL_SAMPLES
                                    and rec["nh20"] == rec["timed_nh"] and rec["doppler_ok"])
        out["detections"].append(rec)
    out["target_wrong_locks"] = sum(
        1 for rec in out["detections"]
        if rec["lock_present"] and not rec["matched"] and not rec["expect_miss"])
    return out


# --------------------------------------------------------------------------
# Aggregation.
# --------------------------------------------------------------------------
def _rate(k: int, n: int) -> dict:
    return rate_block(k, n)


def noise_pcps_stats(rows: list[dict]) -> dict:
    ratios = [r for row in rows for r in row["ratios"]]
    return {
        "levels": sorted({r["level"] for r in rows}), "trials": len(rows), "n_peaks": len(ratios),
        "peak_ratio_dist": dist_stats(ratios),
        "trial_max_ratio_dist": dist_stats([max(row["ratios"]) for row in rows]),
        "peaks_above_nom": _rate(sum(r["above_nom"] for r in rows), len(ratios)),
        "peaks_above_floor": _rate(sum(r["above_floor"] for r in rows), len(ratios)),
        "trials_above_nom": _rate(sum(r["trial_above_nom"] for r in rows), len(rows)),
        "trials_above_floor": _rate(sum(r["trial_above_floor"] for r in rows), len(rows)),
    }


def noise_proc_stats(rows: list[dict]) -> dict:
    searches = sum(r["n_searches"] for r in rows)
    entries = sum(r["n_search_entries"] for r in rows)
    locks = sum(r["n_lock_events"] for r in rows)
    trials_lock = sum(r["any_lock"] for r in rows)
    return {
        "levels": sorted({r["level"] for r in rows}), "ms": rows[0]["ms"], "trials": len(rows),
        "prn_sweep_opportunities": searches, "prn_trial_entries": entries,
        "lock_events": locks, "trials_with_lock": trials_lock,
        "per_prn_sweep_lock": _rate(locks, searches),
        "per_trial_lock": _rate(trials_lock, len(rows)),
        "entries_above_nom": _rate(sum(r["n_above_nom"] for r in rows), entries),
        "entries_nominated": _rate(sum(r["n_nominated"] for r in rows), entries),
        "trials_nominated": _rate(sum(r["n_nominated"] > 0 for r in rows), len(rows)),
        "max_search_ratio": max((r["max_search_ratio"] for r in rows), default=0.) if entries else None,
    }


def aggregate(evals: list[dict]) -> dict:
    summary: dict = {
        "noise_pcps": {}, "noise_proc": {}, "detections": [],
        "proc_false_locks": {}, "totals": {}, "noise_pooled": {},
    }
    noise_pcps: dict[str, list[dict]] = {}
    noise_proc: dict[str, list[dict]] = {}
    for ev in evals:
        if ev["noise"] is not None:
            noise_groups = noise_pcps if ev["kind"] == "pcps" else noise_proc
            noise_groups.setdefault(ev["stratum"], []).append(ev["noise"])
    for stratum, rows in noise_pcps.items():
        summary["noise_pcps"][stratum] = noise_pcps_stats(rows)
    for stratum, rows in noise_proc.items():
        summary["noise_proc"][stratum] = noise_proc_stats(rows)
    if noise_pcps:
        summary["noise_pooled"]["B1"] = noise_pcps_stats([r for v in noise_pcps.values() for r in v])
    nonblank = [r for v in noise_proc.values() for r in v if r["level"] and r["ms"] == 200]
    if nonblank:
        summary["noise_pooled"]["B2_nonblank"] = noise_proc_stats(nonblank)
    # ---- detection groups ----
    groups: dict[tuple, list[dict]] = {}
    by_trial: dict[tuple, list[dict]] = {}
    cells: dict[tuple, list[dict]] = {}
    for ev in evals:
        if ev["kind"] == "pcps" and ev["noise"] is None:
            by_trial.setdefault((ev["block"], ev["stratum"]), []).append(ev)
        for rec in ev["detections"]:
            key = (rec["block"], rec["kind"], rec["stratum"], rec["role"])
            groups.setdefault(key, []).append(rec)
            if "cell" in ev:
                cells.setdefault((*key, ev["cell"]), []).append(rec)
    summary["cells"] = []
    for (block, kind, stratum, role, cell), recs in sorted(cells.items()):
        fields = ("above_floor", "detected", "alias") if kind == "pcps" else (
            "lock_present", "matched", "time_adjusted", "retained")
        summary["cells"].append({
            "block": block, "kind": kind, "stratum": stratum, "role": role, "cell": cell,
            **{field: _rate(sum(r[field] for r in recs), len(recs)) for field in fields},
        })
    for key in sorted(groups):
        block, kind, stratum, role = key
        recs = groups[key]
        n = len(recs)
        base = {"block": block, "kind": kind, "stratum": stratum, "role": role,
                "expect_miss": bool(recs[0]["expect_miss"]), "n": n}
        if block == "H":
            # Sign relative to the physical source, including off-bin peaks.
            field = "peak_hz" if kind == "pcps" else "first_doppler"
            signed = [r for r in recs if r["hz"] != 0 and r[field] is not None]
            base["direction"] = {
                "nonzero_inputs": sum(r["hz"] != 0 for r in recs),
                "same": sum(r["hz"] * r[field] > 0 for r in signed),
                "reversed": sum(r["hz"] * r[field] < 0 for r in signed),
                "zero_output": sum(r[field] == 0 for r in signed),
            }
        if kind == "pcps":
            # E.g. the eight sources in one A/multi row share the absent PRNs.
            streams = by_trial[block, stratum]
            detected = sum(1 for r in recs if r["detected"])
            above = sum(1 for r in recs if r["above_floor"])
            base.update({
                "detected": _rate(detected, n),
                "above_floor": _rate(above, n),
                "delay_ok": _rate(sum(r["delay_ok"] for r in recs), n),
                "freq_ok": _rate(sum(r["freq_ok"] for r in recs), n),
                "alias": sum(1 for r in recs if r["alias"]),
                "absent_entries": sum(ev["absent_entries"] for ev in streams),
                "absent_nominations": sum(ev["absent_nominations"] for ev in streams),
                "absent_max_ratio": max(ev["absent_max_ratio"] for ev in streams),
            })
            if recs[0]["block"] == "A" and stratum in ("vector", "multi"):
                base["exact"] = _rate(sum(1 for r in recs if r["exact"]), n)
                base["vector_misses"] = {
                    "delay": sum(r["delay_err"] != 0 for r in recs),
                    "frequency": sum(r["freq_err"] != 0 for r in recs),
                    "ratio": sum(r["ratio"] < GRID_RATIO_MIN for r in recs),
                }
            det = [r for r in recs if r["detected"]]
            base["delay_err_samples"] = dist_stats([r["delay_err"] for r in det])
            base["delay_err_chips"] = dist_stats(
                [r["delay_err"] / 3.0 for r in det])
            base["abs_freq_err_hz"] = dist_stats(
                [abs(r["freq_err"]) for r in det])
            base["ratio_detected"] = dist_stats(
                [r["ratio"] for r in det if r["ratio"] is not None])
        else:
            matched = sum(1 for r in recs if r["matched"])
            timed = [r for r in recs if r["time_adjusted"]]
            base.update({
                "matched": _rate(matched, n),
                "time_adjusted": _rate(len(timed), n),
                "nominated": _rate(sum(r["nominated"] for r in recs), n),
                "matched_below_floor": sum(r["matched"] and not r["nominated"] for r in recs),
                "timed_lock_err_samples": dist_stats([r["timed_lock_err"] for r in timed]),
                "timed_prompt_err_samples": dist_stats([r["timed_prompt_err"] for r in timed]),
                "timed_abs_doppler_err_hz": dist_stats([abs(r["doppler_err"]) for r in timed]),
                "lock_present": _rate(sum(r["lock_present"] for r in recs), n),
                "delay_ok": _rate(sum(r["delay_ok"] for r in recs), n),
                "doppler_ok": _rate(sum(r["doppler_ok"] for r in recs), n),
                "nh_ok": _rate(sum(r["nh_ok"] for r in recs), n),
                "retained": _rate(sum(r["retained"] for r in recs), n),
                "lock_events": sum(r["n_locks"] for r in recs),
                "loss_events": sum(r["n_losses"] for r in recs),
            })
            det = [r for r in recs if r["matched"]]
            base["lock_delay_err_samples"] = dist_stats(
                [r["lock_delay_err"] for r in det])
            base["prompt_delay_err_samples"] = dist_stats(
                [r["prompt_delay_err"] for r in det])
            base["abs_doppler_err_hz"] = dist_stats(
                [abs(r["doppler_err"]) for r in det])
            base["lock_sweep_counts"] = {
                str(s): sum(1 for r in det if r["lock_sweep"] == s)
                for s in sorted({r["lock_sweep"] for r in det})}
            base["first_cn0"] = dist_stats([r["first_cn0"] for r in det])
            base["max_cn0"] = dist_stats([r["max_cn0"] for r in det])
        summary["detections"].append(base)
    # ---- false locks during signal trials ----
    proc_evals = [ev for ev in evals if ev["kind"] == "proc"]
    sig_proc = [ev for ev in proc_evals if ev["noise"] is None]
    fl_events = sum(ev["false_locks_absent"] for ev in sig_proc)
    fl_trials = sum(1 for ev in sig_proc if ev["false_locks_absent"] > 0)
    absent_opp = sum(ev["absent_opportunities"] for ev in sig_proc)
    absent_entries = sum(ev["absent_entries"] for ev in sig_proc)
    absent_nom = sum(ev["absent_nominations"] for ev in sig_proc)
    targets = [r for ev in sig_proc for r in ev["detections"]]
    controls = [r for r in targets if r["expect_miss"]]
    wrong_target = sum(ev["target_wrong_locks"] for ev in sig_proc)

    def any_false_lock(field: str) -> dict:
        trials = sum(bool(ev["false_locks_absent"]) or any(
            r["lock_present"] and not r[field] for r in ev["detections"]) for ev in sig_proc)
        return _rate(trials, len(sig_proc))

    summary["proc_false_locks"] = {
        "signal_trials": len(sig_proc),
        "trials_with_false_lock": fl_trials,
        "false_lock_events": fl_events,
        "absent_prn_sweep_opportunities": absent_opp,
        "per_absent_prn_sweep": _rate(fl_events, absent_opp),
        "trials_with_false_lock_rate": _rate(fl_trials, len(sig_proc)),
        "absent_prn_trial_entries": absent_entries,
        "absent_above_nom_rate": _rate(sum(ev["absent_above_nom"] for ev in sig_proc), absent_entries),
        "absent_nominations": absent_nom,
        "absent_nomination_rate": _rate(absent_nom, absent_entries),
        "trials_with_absent_nomination": _rate(sum(ev["absent_nominations"] > 0 for ev in sig_proc), len(sig_proc)),
        "target_wrong_locks": wrong_target,
        "target_wrong_locks_adjusted": sum(r["lock_present"] and not r["time_adjusted"]
                                           and not r["expect_miss"] for r in targets),
        "control_locks": _rate(sum(r["lock_present"] for r in controls), len(controls)),
        "trials_any_false_lock": any_false_lock("matched"),
        "trials_any_false_lock_adjusted": any_false_lock("time_adjusted"),
        "loss_events_on_injected": sum(r["n_losses"] for r in targets),
    }
    # Preserve the source, actual prompt and both truth comparisons for audit.
    summary["lock_audit"] = [
        {"block": ev["block"], "id": ev["id"], "seed": ev["seed"],
         "absent_locks": ev["absent_locks"], "losses": ev["losses"], "targets": ev["detections"]}
        for ev in sig_proc if ev["absent_locks"] or ev["losses"] or ev["block"] == "H"
        or any(r["lock_present"] and (r["expect_miss"] or not r["matched"] or not r["time_adjusted"])
               for r in ev["detections"])]
    peaks = [r for ev in evals if ev["kind"] == "pcps" for r in ev["detections"] if r["detected"]]
    matched = [r for r in targets if r["matched"]]
    timed = [r for r in targets if r["time_adjusted"]]
    summary["totals"] = {
        "pcps_evals": sum(1 for ev in evals if ev["kind"] == "pcps"),
        "proc_evals": len(proc_evals), "injected_proc_targets": len(targets),
        "target_locks": sum(r["n_locks"] for r in targets),
        "matched": len(matched), "time_adjusted": len(timed),
        "peak_delay_samples": dist_stats([r["delay_err"] for r in peaks]),
        "peak_abs_freq_hz": dist_stats([abs(r["freq_err"]) for r in peaks]),
        "lock_delay_samples": dist_stats([r["lock_delay_err"] for r in matched]),
        "prompt_delay_samples": dist_stats([r["prompt_delay_err"] for r in matched]),
        "lock_abs_doppler_hz": dist_stats([abs(r["doppler_err"]) for r in matched]),
        "timed_lock_delay_samples": dist_stats([r["timed_lock_err"] for r in timed]),
        "timed_prompt_delay_samples": dist_stats([r["timed_prompt_err"] for r in timed]),
        "timed_abs_doppler_hz": dist_stats([abs(r["doppler_err"]) for r in timed]),
    }
    return summary


# --------------------------------------------------------------------------
# Independent 20 + 8 scenarios (existing l5_acquisition example).
# --------------------------------------------------------------------------
SCENARIO_RE = re.compile(
    r"^(?P<name>\S+) false=(?P<false>\d+) missed=(?P<missed>\d+) "
    r"wrong_final=(?P<wrong>\d+) bad_state=(?P<bad>\d+) "
    r"absent_epochs=(?P<absent>\d+) .* seconds=(?P<seconds>[0-9.]+)$")
TOTAL_RE = re.compile(
    r"^total false=(\d+) missed=(\d+) wrong_final=(\d+) bad_state=(\d+) "
    r"absent_epochs=(\d+)$")
HOLDOUT_RE = re.compile(
    r"^holdout \[false, missed, wrong_final, bad_state, absent_epochs\]="
    r"\[([^\]]*)\]$")
SCENARIOS = {"matrix": 20, "holdout": 8}
ERROR_FIELDS = ("false", "missed", "wrong_final", "bad_state", "absent_epochs")


def parse_acquisition(text: str) -> dict:
    scenarios = []
    total = None
    for line in text.splitlines():
        line = line.strip()
        m = SCENARIO_RE.match(line)
        if m:
            scenarios.append({
                "name": m.group("name"),
                "false": int(m.group("false")), "missed": int(m.group("missed")),
                "wrong_final": int(m.group("wrong")),
                "bad_state": int(m.group("bad")),
                "absent_epochs": int(m.group("absent")),
                "seconds": float(m.group("seconds")),
            })
            continue
        m = TOTAL_RE.match(line)
        if m:
            total = [int(x) for x in m.groups()]
            continue
        m = HOLDOUT_RE.match(line)
        if m:
            total = [int(x.strip()) for x in m.group(1).split(",") if x.strip()]
    return {"scenarios": scenarios, "total": total}


def digest_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def mode_passed(mode: str, result: dict) -> bool:
    rows = result["scenarios"]
    return (result["returncode"] == 0 and result["total"] == [0] * len(ERROR_FIELDS)
            and len(rows) == len({r["name"] for r in rows}) == SCENARIOS[mode]
            and all(r["name"].startswith("hold-") == (mode == "holdout") for r in rows)
            and all(r[field] == 0 for r in rows for field in ERROR_FIELDS))


def run_independent(acq_binary: Path, replicas: Path, threads: int, directory: Path) -> dict:
    if not acq_binary.is_file() or not replicas.is_file():
        raise SystemExit("independent run requires l5_acquisition and the replicas file")
    if (directory / "independent.json").exists():
        raise SystemExit("independent.json already exists, use a fresh directory")
    logs = directory / "independent"
    logs.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, RAYON_NUM_THREADS=str(threads),
               L5_REPLICAS=str(replicas))
    out = {"status": "ran", "threads": threads,
           "replicas_sha256": digest_file(replicas),
           "replicas_bytes": replicas.stat().st_size,
           "binary_sha256": digest_file(acq_binary), "modes": {}}
    for mode, expected in SCENARIOS.items():
        start = time.monotonic()
        proc = subprocess.run([str(acq_binary), mode], env=env,
                              capture_output=True, text=True)
        elapsed = time.monotonic() - start
        (logs / f"{mode}.stdout").write_text(proc.stdout)
        (logs / f"{mode}.stderr").write_text(proc.stderr)
        result = parse_acquisition(proc.stdout)
        result.update(expected_scenarios=expected, n_scenarios=len(result["scenarios"]),
                      returncode=proc.returncode, seconds=elapsed)
        result["pass"] = mode_passed(mode, result)
        out["modes"][mode] = result
        print(f"{mode} {result['n_scenarios']}/{expected} totals={result['total']} pass={result['pass']}")
    (directory / "independent.json").write_text(json.dumps(out, indent=2, sort_keys=True) + "\n")
    return out


# --------------------------------------------------------------------------
# Markdown rendering.
# --------------------------------------------------------------------------
def pct(rate: dict) -> str:
    if not rate or not rate["n"]:
        return "n/a"
    r = rate["rate"]
    w = rate["wilson"]
    c = rate["cp"]
    if rate["k"] == 0:
        ci = f"[0, {100 * c[1]:.2f}]"
    elif rate["k"] == rate["n"]:
        ci = f"[{100 * c[0]:.2f}, 100]"
    else:
        ci = f"[{100 * w[0]:.3g}, {100 * w[1]:.3g}]"
    return f"{rate['k']}/{rate['n']} ({100 * r:.3g}% {ci})"


def pct_short(rate: dict) -> str:
    if not rate or not rate["n"]:
        return "n/a"
    return f"{rate['k']}/{rate['n']} ({100 * rate['rate']:.3g}%)"


def fmt_num(v, digits: int = 3) -> str:
    if v is None:
        return "-"
    return f"{v:.{digits}f}"


def render_markdown(summary: dict) -> str:
    lines: list[str] = []
    add = lines.append
    meta = summary["meta"]
    add("### Run metadata")
    add("")
    add(f"- Registered baseline `{meta['baseline']}`")
    add(f"- {sum(meta['trials'].values())} trials across {', '.join(meta['analyzed_blocks'])}")
    add(f"- Plan SHA-256 for analyzed blocks `{meta['plan_sha256']}`")
    add(f"- Raw SHA-256 for analyzed blocks `{meta['raw_sha256']}`")
    if meta.get("measurement"):
        run = meta["measurement"]
        add(f"- {run['provenance']} ({run['threads']} Rayon threads)")
        add(f"- Receiver sources `{json.dumps(run['receiver_hashes'], sort_keys=True)}`")
        add(f"- Driver source `{run['driver_hash']}` and binary `{run['binary_sha256']}`")
        add(f"- Generator selftest {run['selftest']}")
        add(f"- Recorded block times sum to {sum(run['block_seconds'].values()):.1f} s")
    else:
        add("- Original measurement metadata unavailable")
    add("")
    add("Intervals are 95% Wilson with two-sided exact Clopper–Pearson limits at the endpoints. "
        "PRNs in one stream share IQ. Treat pooled PRN fractions as descriptive. "
        "An empty denominator is reported as n/a.")
    add("")
    add("### B1. Pure-noise PCPS (all 32 PRNs, 12 ms window)")
    add("")
    add("| noise | trials | peaks | peak ratio p50/p95/p99/max | trial max ratio p50/p95 | peaks >= 3.4 | peaks >= floor | trials any >= 3.4 |")
    add("|---|---|---|---|---|---|---|---|")
    pcps_rows = dict(sorted(summary["noise_pcps"].items(), key=lambda p: p[1]["levels"]))
    if "B1" in summary["noise_pooled"]:
        pcps_rows["pooled B1"] = summary["noise_pooled"]["B1"]
    for stratum, s in pcps_rows.items():
        d = s["peak_ratio_dist"]
        m = s["trial_max_ratio_dist"]
        add(f"| {stratum} | {s['trials']} | {s['n_peaks']} | "
            f"{d['p50']:.2f}/{d['p95']:.2f}/{d['p99']:.2f}/{d['max']:.2f} | "
            f"{m['p50']:.2f}/{m['p95']:.2f} | "
            f"{pct_short(s['peaks_above_nom'])} | {pct_short(s['peaks_above_floor'])} | "
            f"{pct(s['trials_above_nom'])} |")
    add("")
    add("### B2 and K. Noise and blank streams in `l5::process`")
    add("")
    add("| stratum | ms | trials | PRN-sweeps | nominated PRN-streams | trials nominated | locks per PRN-sweep | trials with lock |")
    add("|---|---|---|---|---|---|---|---|")
    proc_rows = dict(sorted(summary["noise_proc"].items(), key=lambda p: (p[1]["ms"], p[1]["levels"])))
    if "B2_nonblank" in summary["noise_pooled"]:
        proc_rows["pooled nonblank B2"] = summary["noise_pooled"]["B2_nonblank"]
    for stratum, s in proc_rows.items():
        add(f"| {stratum} | {s['ms']} | {s['trials']} | {s['prn_sweep_opportunities']} | "
            f"{pct_short(s['entries_nominated'])} | {pct(s['trials_nominated'])} | "
            f"{pct_short(s['per_prn_sweep_lock'])} | {pct(s['per_trial_lock'])} |")
    add("")
    add("### Signal strata")
    add("")
    add("Nominations use the original search floor `max(3.4, 0.01 × max ratio)`. "
        "Each PRN counts once per stream across retries. A requires exact PCPS coordinates "
        "and ratio ≥ 1000. Other peaks require nomination, ≤3 samples and ≤250 Hz. "
        "Registered matches require a Lock, both delays within 3 samples of initial delay, "
        "first Prompt within 100 Hz and initial NH20. The post-run audit uses the "
        "nearest injected period at each timestamp for delay and NH. Error columns "
        "condition on registered successes. JSON includes the C, D and F cell breakdowns.")
    add("")
    for block, title in (("A", "A. Noiseless vectors and locks"),
                         ("C", "C. Single-signal C/N0 sweep"),
                         ("D", "D/E. Doppler grid, half-bin offsets, out-of-range"),
                         ("F", "F. Code-period boundary delays"),
                         ("G", "G. NH alignment offsets and controls"),
                         ("H", "H. I/Q polarity variants (I5 data present)"),
                         ("I", "I. Near-far strong/weak pairs"),
                         ("K", "K. Observation dwell / repeated sweeps")):
        rows = [g for g in summary["detections"] if g["block"] == block]
        if not rows:
            continue
        add(f"#### {title}")
        add("")
        for kind in ("pcps", "proc"):
            krows = [g for g in rows if g["kind"] == kind]
            if not krows:
                continue
            add(f"**{kind}**")
            add("")
            if kind == "pcps":
                add("| stratum | role | n | above floor | delay ok | freq ok | detected | abs delay err (samples) p50/max | abs freq err (Hz) p50/max | alias | absent nomin. |")
                add("|---|---|---|---|---|---|---|---|---|---|---|")
                for g in krows:
                    add(f"| {g['stratum']} | {g['role']} | {g['n']} | "
                        f"{pct_short(g['above_floor'])} | {pct_short(g['delay_ok'])} | "
                        f"{pct_short(g['freq_ok'])} | {pct(g['detected'])} | "
                        f"{fmt_num(g['delay_err_samples']['p50'], 0)}/{fmt_num(g['delay_err_samples']['max'], 0)} | "
                        f"{fmt_num(g['abs_freq_err_hz']['p50'], 1)}/{fmt_num(g['abs_freq_err_hz']['max'], 1)} | "
                        f"{g['alias'] if block != 'A' else 'n/a'} | {g['absent_nominations']} |")
            else:
                add("| stratum | role | nominated | Lock | delay ok | Doppler ok | NH ok | registered match | time-adjusted match | retained | matches below floor | lock samples p50/max | Doppler Hz p50/max |")
                add("|---|---|---|---|---|---|---|---|---|---|---|---|---|")
                for g in krows:
                    add(f"| {g['stratum']} | {g['role']} | {pct_short(g['nominated'])} | "
                        f"{pct_short(g['lock_present'])} | {pct_short(g['delay_ok'])} | "
                        f"{pct_short(g['doppler_ok'])} | {pct_short(g['nh_ok'])} | "
                        f"{pct(g['matched'])} | {pct(g['time_adjusted'])} | "
                        f"{pct_short(g['retained'])} | {g['matched_below_floor']} | "
                        f"{fmt_num(g['lock_delay_err_samples']['p50'], 0)}/{fmt_num(g['lock_delay_err_samples']['max'], 0)} | "
                        f"{fmt_num(g['abs_doppler_err_hz']['p50'])}/{fmt_num(g['abs_doppler_err_hz']['max'])} |")
            add("")
    pf = summary["proc_false_locks"]
    add("### False locks during signal-present `l5::process` trials")
    add("")
    add(f"- Absent PRN-streams above 3.4 inclusive {pct_short(pf['absent_above_nom_rate'])}, "
        f"above the full floor {pct_short(pf['absent_nomination_rate'])}")
    add(f"- Streams with an absent nomination {pct(pf['trials_with_absent_nomination'])}")
    add(f"- Locks per absent PRN-sweep {pct_short(pf['per_absent_prn_sweep'])}, "
        f"streams with an absent lock {pct(pf['trials_with_false_lock_rate'])}")
    add(f"- Wrong targets excluding NH10 controls, registered {pf['target_wrong_locks']}, "
        f"time-adjusted {pf['target_wrong_locks_adjusted']}")
    add(f"- NH10 control locks {pct(pf['control_locks'])}")
    add(f"- Streams with any false lock including controls, registered {pct(pf['trials_any_false_lock'])}, "
        f"time-adjusted {pct(pf['trials_any_false_lock_adjusted'])}")
    add(f"- Loss events on injected PRNs {pf['loss_events_on_injected']}")
    ind = summary.get("independent")
    if ind is not None:
        add("")
        add("### Independent 20 + 8 scenarios (`l5_acquisition` example)")
        add("")
        if ind.get("status") == "ran":
            add(f"- replicas sha256 `{ind['replicas_sha256'][:16]}` ({ind['replicas_bytes']} bytes), "
                f"binary sha256 `{ind['binary_sha256'][:16]}`, threads {ind['threads']}")
            for mode in SCENARIOS:
                if mode not in ind["modes"]:
                    add(f"- Missing {mode} results")
                    continue
                m = ind["modes"][mode]
                add(f"- {mode}: {m['n_scenarios']}/{m['expected_scenarios']} scenarios, "
                    f"totals {m['total']}, returncode {m['returncode']}, "
                    f"{m['seconds']:.2f} s, pass={m['pass']}")
                for sc in m["scenarios"]:
                    add(f"  - {sc['name']}: false={sc['false']} missed={sc['missed']} "
                        f"wrong_final={sc['wrong_final']} bad_state={sc['bad_state']} "
                        f"absent_epochs={sc['absent_epochs']} ({sc['seconds']:.2f} s)")
        else:
            add(f"- {ind.get('status')}: {ind.get('reason', '')}")
    return "\n".join(lines) + "\n"


# --------------------------------------------------------------------------
# Commands.
# --------------------------------------------------------------------------
def plan_digest(plans: dict[str, str]) -> str:
    h = hashlib.sha256()
    for name in BLOCKS:
        if name in plans:
            h.update(name.encode() + b"\n" + plans[name].encode())
    return h.hexdigest()


def check_plan(trials: dict[str, list[Trial]]) -> dict[str, str]:
    plans = {name: plan_text(trials[name]) for name in BLOCKS}
    seeds = [t.seed for ts in trials.values() for t in ts]
    if plan_digest(plans) != REGISTERED_PLAN or len(seeds) != len(set(seeds)) or len(seeds) != 2481:
        raise SystemExit("plan differs from the 2,481 unique trials registered at 40342fe")
    return plans


def write_plan(path: Path, text: str) -> None:
    if path.exists():
        if path.read_bytes() != text.encode():
            raise SystemExit(f"refusing to overwrite different plan {path}")
        return
    path.write_bytes(text.encode())


def cmd_plan(args) -> int:
    out = Path(args.out)
    (out / "plan").mkdir(parents=True, exist_ok=True)
    trials = build_trials()
    plans = check_plan(trials)
    manifest = {}
    for name in BLOCKS:
        path = out / "plan" / f"{name}.plan"
        write_plan(path, plans[name])
        manifest[name] = {"trials": len(trials[name]),
                          "sha256": hashlib.sha256(plans[name].encode()).hexdigest(),
                          "lines": len(plans[name].splitlines())}
    digest = plan_digest(plans)
    (out / "manifest.json").write_text(json.dumps(
        {"baseline": BASELINE, "plan_sha256": digest, "blocks": manifest},
        indent=2, sort_keys=True) + "\n")
    print(f"plan_sha256={digest}")
    for name in BLOCKS:
        print(f"{name}: {manifest[name]['trials']} trials sha256={manifest[name]['sha256'][:16]}")
    return 0


def source_hashes() -> dict[str, str]:
    return {rel: digest_file(Path(rel)) for rel in (
        "crates/gnss-core/src/l5.rs", "crates/gnss-core/src/l5/search.rs",
        "crates/gnss-core/src/l5/track.rs")}


def validate_row(trial: Trial, row: dict, index: int) -> None:
    tag = f"{trial.block}/{index}"
    fields = ("id", "kind", "seed", "noise", "ms")
    if tuple(row.get(k) for k in fields) != (index, trial.kind, trial.seed, trial.noise, trial.ms):
        raise ValueError(f"{tag}: row does not match the registered plan")
    if trial.kind == "pcps":
        if sorted(p["prn"] for p in row["peaks"]) != sorted(trial.prns or range(1, 33)):
            raise ValueError(f"{tag}: unexpected PCPS PRNs")
        ratios = [p["ratio"] for p in row["peaks"]]
    else:
        searches = row["searches"]
        blank = not trial.noise and not trial.sources
        expected = set() if blank else {str(prn) for prn in range(1, 33)}
        counts = {v[0] for v in searches.values()}
        if (row["samples"] != trial.ms * MS or set(searches) != expected or len(counts) > 1
                or any(n not in range(1, 2 + (trial.ms - 1) // 1000) for n in counts)):
            raise ValueError(f"{tag}: incomplete stream or search coverage")
        locks = [l["prn"] for l in row["locks"]]
        if len(locks) != len(set(locks)):
            raise ValueError(f"{tag}: first Prompt cannot score multiple locks on the same PRN")
        if any(str(prn) not in searches for prn in locks):
            raise ValueError(f"{tag}: lock without Search")
        ratios = [v[1] for v in searches.values()]
    floor = max(NOMINATION, RELATIVE_FLOOR * max(ratios, default=0.0))
    if any(not math.isfinite(r) or r < 0 or min(abs(r - floor), abs(r - NOMINATION)) <= 1e-9
           for r in ratios):
        raise ValueError(f"{tag}: invalid ratio or ambiguous gate at printed precision")


def read_evidence(out: Path, trials: dict, plans: dict) -> tuple[list[dict], dict]:
    evals = []
    raw_digest = hashlib.sha256()
    raw_hashes = {}
    for name, text in plans.items():
        plan = out / "plan" / f"{name}.plan"
        raw = out / "raw" / f"{name}.jsonl"
        if not plan.is_file() or plan.read_bytes() != text.encode():
            raise SystemExit(f"block {name}: missing or changed plan")
        if not raw.is_file():
            raise SystemExit(f"block {name}: missing raw evidence")
        data = raw.read_bytes()
        raw_hashes[name] = hashlib.sha256(data).hexdigest()
        raw_digest.update(name.encode() + b"\n" + data)
        lines = data.splitlines()
        if len(lines) != len(trials[name]):
            raise SystemExit(f"block {name}: {len(lines)} rows vs {len(trials[name])} trials")
        for i, (trial, line) in enumerate(zip(trials[name], lines)):
            row = json.loads(line)
            validate_row(trial, row, i)
            evals.append(evaluate(trial, row))
    return evals, {"baseline": BASELINE, "analyzed_blocks": list(plans),
                   "trials": {b: len(trials[b]) for b in plans},
                   "plan_sha256": plan_digest(plans), "raw_sha256": raw_digest.hexdigest(),
                   "raw_hashes": raw_hashes}


def independent_ok(ind: dict) -> bool:
    return ind["status"] == "ran" and all(
        mode in ind["modes"] and mode_passed(mode, ind["modes"][mode]) for mode in SCENARIOS)


def cmd_run(args) -> int:
    out = Path(args.out)
    report = Path(args.report_dir) if args.report_dir else out
    trials = build_trials()
    plans = check_plan(trials)
    if args.blocks is not None:
        selected = {b.strip() for b in args.blocks.split(",")}
        if not selected <= set(BLOCKS):
            raise SystemExit(f"invalid blocks {args.blocks}")
        plans = {k: v for k, v in plans.items() if k in selected}
    run_path = out / "run.json"
    ind_path = Path(args.independent) if args.independent else out / "independent.json"
    if not args.analyze_only:
        if not args.binary:
            raise SystemExit("run requires --binary")
        if run_path.exists() or any((out / "raw").glob("*.jsonl")):
            raise SystemExit("raw evidence already exists, use analyze or a fresh --out directory")
        (out / "plan").mkdir(parents=True, exist_ok=True)
        (out / "raw").mkdir(parents=True, exist_ok=True)
        binary = Path(args.binary)
        env = dict(os.environ, RAYON_NUM_THREADS=str(args.threads))
        st = subprocess.run([str(binary), "selftest"], env=env,
                            capture_output=True, text=True)
        if st.returncode != 0:
            raise SystemExit(f"generator selftest failed: {st.stderr}")
        run = {"provenance": "Measured", "receiver_hashes": source_hashes(),
               "driver_hash": digest_file(Path("crates/gnss-core/examples/l5_pfa.rs")),
               "binary_sha256": digest_file(binary), "threads": args.threads,
               "selftest": st.stderr.strip().splitlines()[-1] if st.stderr.strip() else "ok",
               "block_seconds": {}}
        for name in plans:
            plan_path = out / "plan" / f"{name}.plan"
            raw_path = out / "raw" / f"{name}.jsonl"
            write_plan(plan_path, plans[name])
            start = time.monotonic()
            proc = subprocess.run([str(binary), "batch", str(plan_path), str(raw_path)],
                                  env=env, capture_output=True, text=True)
            elapsed = time.monotonic() - start
            if proc.returncode != 0:
                raise SystemExit(f"block {name} failed: {proc.stderr}")
            run["block_seconds"][name] = elapsed
            print(f"block {name}: {len(trials[name])} trials in {elapsed:.1f} s",
                  file=sys.stderr)
        run_path.write_text(json.dumps(run, indent=2, sort_keys=True) + "\n")
        if args.replicas:
            run_independent(Path(args.acquisition_binary), Path(args.replicas), args.threads, out)
    evals, meta = read_evidence(out, trials, plans)
    if run_path.is_file():
        run = json.loads(run_path.read_text())
        run["block_seconds"] = {b: run["block_seconds"][b] for b in plans}
        meta["measurement"] = run
    elif args.run_log:
        # The registered run stopped before metadata serialization. Do not
        # substitute today's binary, wall time or selftest for that run.
        log = Path(args.run_log)
        times = {b: float(t) for b, n, t in re.findall(
            r"^block (\w+): (\d+) trials in ([0-9.]+) s$", log.read_text(), re.M)
                 if b in plans and int(n) == len(trials[b])}
        if set(times) != set(plans) or not args.binary or not args.driver_source:
            raise SystemExit("recovery requires complete log timings, --binary and --driver-source")
        meta["measurement"] = {
            "provenance": "Recovered from rounded log times, archived driver and registered settings",
            "log_sha256": digest_file(log), "receiver_hashes": source_hashes(),
            "driver_hash": digest_file(Path(args.driver_source)), "binary_sha256": digest_file(Path(args.binary)),
            "threads": args.threads, "block_seconds": times,
            "selftest": "passed before batch execution (original output unavailable)",
        }
    summary = aggregate(evals)
    if ind_path.is_file():
        independent = json.loads(ind_path.read_text())
        if args.replicas and digest_file(Path(args.replicas)) != independent["replicas_sha256"]:
            raise SystemExit("independent evidence uses a different replicas file")
        for mode, result in independent["modes"].items():
            result["pass"] = mode_passed(mode, result)
        ok = independent_ok(independent)
    elif args.independent or args.replicas:
        raise SystemExit("missing independent evidence, run the independent subcommand first")
    else:
        independent = {"status": "skipped", "reason": "no independent results supplied"}
        ok = True
    summary["independent"] = independent
    summary["meta"] = meta
    markdown = render_markdown(summary)
    report.mkdir(parents=True, exist_ok=True)
    (report / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True, allow_nan=False) + "\n")
    (report / "results.md").write_text(markdown)
    print(f"{report} trials={len(evals)} raw_sha256={meta['raw_sha256']} independent={independent['status']}")
    return 0 if ok else 1


def cmd_selftest(args) -> int:
    if not __debug__:
        raise SystemExit("selftest requires Python assertions")
    # Statistics helpers.
    lo, hi = wilson(5, 10)
    assert abs(lo - 0.2366) < 2e-3 and abs(hi - 0.7634) < 2e-3, (lo, hi)
    lo, hi = cp_bounds(0, 10)
    assert lo == 0.0 and abs(hi - 0.3085) < 2e-3, (lo, hi)
    lo, hi = cp_bounds(10, 10)
    assert abs(lo - 0.6915) < 2e-3 and hi == 1.0, (lo, hi)
    lo, hi = cp_bounds(5, 10)
    assert abs(lo - 0.1871) < 2e-3 and abs(hi - 0.8129) < 2e-3, (lo, hi)
    # Geometry and amplitude formula.
    assert circ_err(0, MS - 1) == 1 and circ_err(MS - 1, 0) == 1
    assert circ_err(3, 3) == 0 and circ_err(0, MS // 2) == MS // 2
    assert abs(amp_for_cn0(40.0, 32) - 0.4716924366) < 1e-9
    assert abs(sigma2(0) - 1.0 / 12.0) < 1e-12
    # Deterministic plans.
    t1 = build_trials()
    t2 = build_trials()
    p1 = check_plan(t1)
    p2 = {k: plan_text(t2[k]) for k in BLOCKS}
    assert p1 == p2
    seeds = [t.seed for k in BLOCKS for t in t1[k]]
    assert len(seeds) == len(set(seeds)), "trial seeds must be unique"
    print(f"plan_sha256={plan_digest(p1)}")
    print("trials: " + ", ".join(f"{k}={len(t1[k])}" for k in BLOCKS))
    # Re-evaluation truth logic on synthetic receiver rows.
    trial = t1["C"][0]
    src = trial.sources[0]
    row = {"seed": trial.seed, "kind": "pcps", "peaks": [
        {"prn": src.prn, "delay": src.delay, "hz": src.hz, "ratio": 5.0},
        {"prn": 1 if src.prn != 1 else 2, "delay": 7, "hz": 0.0, "ratio": 3.0}]}
    ev = evaluate(trial, row)
    assert ev["detections"][0]["above_floor"] and ev["detections"][0]["detected"]
    row_bad = {"seed": trial.seed, "kind": "pcps", "peaks": [
        {"prn": src.prn, "delay": (src.delay + 4) % MS, "hz": src.hz, "ratio": 5.0}]}
    ev = evaluate(trial, row_bad)
    assert ev["detections"][0]["above_floor"] and not ev["detections"][0]["detected"]
    # Proc truth logic: matched lock.
    ptrial = t1["A"][-1]  # A lock config
    psrc = ptrial.sources[0]
    prow = {"seed": ptrial.seed, "locks": [{"prn": psrc.prn, "sample": psrc.delay, "segment": 0}],
            "losses": [], "searches": {str(psrc.prn): [1, 500.0]},
            "prompts": [{"prn": psrc.prn, "first_sample": float(psrc.delay or MS),
                         "first_doppler": psrc.hz + 2.0, "first_nh20": psrc.nh,
                         "first_cn0": 40.0, "max_cn0": 40.0}],
            "retained": [psrc.prn]}
    pev = evaluate(ptrial, prow)
    assert pev["detections"][0]["matched"], pev
    prow2 = dict(prow, prompts=[dict(prow["prompts"][0], first_nh20=(psrc.nh + 1) % 20)])
    pev2 = evaluate(ptrial, prow2)
    assert pev2["detections"][0]["lock_present"] and not pev2["detections"][0]["matched"]
    # Zero-lag correlation starts at MS. The registered truth stays at NH 19.
    zero = t1["A"][-3]
    zrow = dict(prow, seed=zero.seed, locks=[{"prn": 1, "sample": 0, "segment": 0}],
                searches={"1": [1, 500.]}, retained=[1], prompts=[dict(
                    prow["prompts"][0], prn=1, first_sample=MS, first_nh20=0, first_doppler=1500.)])
    zev = evaluate(zero, zrow)
    z = zev["detections"][0]
    assert not z["matched"] and z["time_adjusted"] and z["timed_nh"] == 0
    late = t1["K"][6]
    s = late.sources[0]
    at = round(s.delay + FS / (1 + s.hz / RF))
    lrow = dict(prow, seed=late.seed, locks=[{"prn": s.prn, "sample": at, "segment": 0}],
                searches={str(s.prn): [2, 5.], str(s.prn % 32 + 1): [2, 3.5]}, retained=[s.prn],
                prompts=[dict(prow["prompts"][0], prn=s.prn, first_sample=at,
                              first_nh20=s.nh, first_doppler=s.hz)])
    lev = evaluate(late, lrow)
    assert not lev["detections"][0]["matched"] and lev["detections"][0]["time_adjusted"]
    assert lev["absent_entries"] == 1 and lev["absent_opportunities"] == 2
    assert lev["absent_nominations"] == 1
    # A raw 3.5 exceeds 3.4 but fails a 5.0 relative guard. The same absent
    # PRN counts once even when there are eight injected sources in a trial.
    guard = evaluate(ptrial, dict(prow, searches={str(psrc.prn): [1, 500.], "1": [1, 3.5]}))
    assert guard["absent_above_nom"] == 1 and guard["absent_nominations"] == 0
    multi = t1["A"][32]
    other = next(p for p in range(1, 33) if p not in {s.prn for s in multi.sources})
    peaks = [dict(prn=s.prn, delay=s.delay, hz=s.hz, ratio=1000.) for s in multi.sources]
    peaks.append(dict(prn=other, delay=0, hz=0, ratio=10.))
    mev = evaluate(multi, dict(seed=multi.seed, peaks=peaks))
    assert aggregate([mev])["detections"][0]["absent_nominations"] == 1
    # Exercise all report branches that failed on the original batch.
    blank, long, noise = t1["B"][-1], t1["K"][-1], t1["B"][0]
    empty = dict(locks=[], losses=[], prompts=[], retained=[], searches={})
    bev = evaluate(blank, dict(empty, seed=blank.seed))
    kev = evaluate(long, dict(empty, seed=long.seed, searches={"1": [3, 3.5]}))
    nev = evaluate(noise, dict(seed=noise.seed, peaks=[{"prn": 1, "ratio": 3.5}]))
    summary = aggregate([zev, lev, bev, kev, nev])
    assert summary["noise_proc"]["noise=0"]["per_prn_sweep_lock"]["rate"] is None
    assert summary["noise_proc"]["noise_long"]["entries_nominated"]["n"] == 1
    assert summary["noise_proc"]["noise_long"]["per_prn_sweep_lock"]["n"] == 3
    assert summary["noise_pcps"]["noise=8"]["peak_ratio_dist"]["p99"] == 3.5
    summary["meta"] = dict(baseline=BASELINE, trials={}, analyzed_blocks=[], plan_sha256="test", raw_sha256="test")
    text = render_markdown(summary)
    assert "n/a" in text and "noise_long" in text and "time-adjusted match" in text
    assert render_markdown(json.loads(json.dumps(summary, sort_keys=True))) == text
    if args.binary:
        env = dict(os.environ, RAYON_NUM_THREADS="2")
        proc = subprocess.run([args.binary, "selftest"], env=env,
                              capture_output=True, text=True)
        if proc.returncode != 0:
            print(proc.stdout, proc.stderr)
            return 1
        print(proc.stderr.strip().splitlines()[-1])
    print("selftest ok")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    st = sub.add_parser("selftest")
    st.add_argument("--binary", default=None)
    pl = sub.add_parser("plan")
    pl.add_argument("--out", required=True)
    for name in ("run", "analyze", "independent"):
        parser = sub.add_parser(name)
        parser.add_argument("--out", required=True)
        parser.add_argument("--threads", type=int, choices=(1, 2), default=2)
        parser.add_argument("--replicas", required=name == "independent")
        if name != "analyze":
            parser.add_argument("--acquisition-binary", default="target/release/examples/l5_acquisition")
        if name == "independent":
            continue
        parser.add_argument("--binary")
        parser.add_argument("--blocks", help="explicit comma-separated subset, default all nine required")
        parser.add_argument("--report-dir", help="write reports separately from evidence in --out")
        parser.add_argument("--independent", help="saved independent.json from a separate run")
        parser.add_argument("--run-log", help="recover rounded block times after interrupted reporting")
        parser.add_argument("--driver-source", help="archived driver paired with --run-log and --binary")
        if name == "run":
            parser.add_argument("--analyze-only", action="store_true")
        else:
            parser.set_defaults(analyze_only=True)
    args = ap.parse_args()
    if args.cmd == "selftest":
        return cmd_selftest(args)
    if args.cmd == "plan":
        return cmd_plan(args)
    if args.cmd == "independent":
        ind = run_independent(Path(args.acquisition_binary), Path(args.replicas),
                              args.threads, Path(args.out))
        return 0 if independent_ok(ind) else 1
    if not args.analyze_only and args.independent and args.replicas:
        ap.error("choose saved --independent evidence or a fresh --replicas run")
    return cmd_run(args)


if __name__ == "__main__":
    sys.exit(main())
