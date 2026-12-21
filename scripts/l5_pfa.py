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
    """Per-component noise variance: continuous uniform before rounding."""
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
    wl, wh = wilson(k, n)
    cl, ch = cp_bounds(k, n)
    return {"k": k, "n": n, "rate": (k / n) if n else None,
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
        return {"n": 0, "min": None, "p50": None, "p95": None, "max": None, "mean": None}
    s = sorted(float(v) for v in values)
    return {"n": len(s), "min": s[0], "p50": quantile(s, 0.5),
            "p95": quantile(s, 0.95), "max": s[-1], "mean": sum(s) / len(s)}


# --------------------------------------------------------------------------
# Evaluation of raw receiver rows against frozen truth.
# --------------------------------------------------------------------------
def circ_err(a: int, b: int) -> int:
    d = abs(int(a) - int(b)) % MS
    return min(d, MS - d)


def evaluate(trial: Trial, row: dict) -> dict:
    assert row["seed"] == trial.seed, (row, trial)
    if trial.kind == "pcps":
        return eval_pcps(trial, row)
    return eval_proc(trial, row)


def _target_truth(trial: Trial, prn: int) -> tuple[dict, str, bool]:
    truth = trial.truth
    if truth.get("kind") == "pair":
        return (truth["targets"][str(prn)], truth["roles"][str(prn)], False)
    return (truth, "target", bool(truth.get("expect_miss", False)))


def eval_pcps(trial: Trial, row: dict) -> dict:
    peaks = {int(p["prn"]): p for p in row["peaks"]}
    ratios = [float(p["ratio"]) for p in row["peaks"]]
    max_ratio = max(ratios) if ratios else 0.0
    floor = max(NOMINATION, RELATIVE_FLOOR * max_ratio)
    out = {"block": trial.block, "kind": "pcps", "stratum": trial.stratum,
           "seed": trial.seed, "noise": trial.noise, "max_ratio": max_ratio,
           "floor": floor, "detections": [], "noise": None}
    if trial.truth["kind"] == "noise":
        out["noise"] = {
            "n_peaks": len(ratios), "ratios": ratios,
            "above_nom": sum(1 for r in ratios if r >= NOMINATION),
            "above_floor": sum(1 for p in row["peaks"]
                               if float(p["ratio"]) >= floor),
            "trial_above_nom": int(max_ratio >= NOMINATION),
            "trial_above_floor": int(any(float(p["ratio"]) >= floor
                                         for p in row["peaks"])),
        }
        return out
    source_prns = {s.prn for s in trial.sources}
    for s in trial.sources:
        tgt, role, expect_miss = _target_truth(trial, s.prn)
        hz_eff = -s.hz if s.pol == "conjugate" else s.hz
        peak = peaks.get(s.prn)
        rec = {"block": trial.block, "kind": "pcps", "stratum": trial.stratum,
               "role": role, "expect_miss": expect_miss, "prn": s.prn,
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
        absent = [p for p in row["peaks"] if int(p["prn"]) not in source_prns]
        rec["absent_nominations"] = sum(1 for p in absent
                                        if float(p["ratio"]) >= floor)
        rec["absent_max_ratio"] = max([float(p["ratio"]) for p in absent],
                                       default=0.0)
        out["detections"].append(rec)
    return out


def eval_proc(trial: Trial, row: dict) -> dict:
    locks = row["locks"]
    losses = row["losses"]
    searches = {int(k): v for k, v in row["searches"].items()}
    prompts = {int(p["prn"]): p for p in row["prompts"]}
    retained = {int(x) for x in row["retained"]}
    out = {"block": trial.block, "kind": "proc", "stratum": trial.stratum,
           "seed": trial.seed, "noise": trial.noise, "ms": trial.ms,
           "detections": [], "noise": None, "false_locks_absent": 0,
           "absent_nominations": 0, "absent_opportunities": 0,
           "absent_max_ratio": 0.0, "target_wrong_locks": 0,
           "total_lock_events": len(locks)}
    if trial.truth["kind"] == "noise":
        prns_locked = sorted({int(l["prn"]) for l in locks})
        max_ratio = max([float(v[1]) for v in searches.values()], default=0.0)
        n_opportunities = sum(int(v[0]) for v in searches.values())
        out["noise"] = {
            "n_lock_events": len(locks), "locked_prns": prns_locked,
            "any_lock": int(len(locks) > 0), "n_losses": len(losses),
            "n_search_entries": len(searches),
            "n_searches": n_opportunities,
            "n_above_nom": sum(1 for v in searches.values()
                               if float(v[1]) >= NOMINATION),
            "max_search_ratio": max_ratio,
            "retained": sorted(retained),
        }
        out["false_locks_absent"] = len(locks)
        out["absent_entries"] = len(searches)
        out["absent_opportunities"] = n_opportunities
        out["absent_nominations"] = out["noise"]["n_above_nom"]
        out["absent_max_ratio"] = max_ratio
        return out
    source_prns = {s.prn for s in trial.sources}
    for s in trial.sources:
        tgt, role, expect_miss = _target_truth(trial, s.prn)
        hz_eff = -s.hz if s.pol == "conjugate" else s.hz
        my_locks = [l for l in locks if int(l["prn"]) == s.prn]
        prompt = prompts.get(s.prn)
        rec = {"block": trial.block, "kind": "proc", "stratum": trial.stratum,
               "role": role, "expect_miss": expect_miss, "prn": s.prn,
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
            rec["lock_delay_err"] = circ_err(lsample % MS, s.delay)
            rec["lock_sweep"] = int(lsample // FS)
            rec["lock_time_s"] = lsample / FS
        if prompt is not None:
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
        out["detections"].append(rec)
    absent_locks = [l for l in locks if int(l["prn"]) not in source_prns]
    out["false_locks_absent"] = len(absent_locks)
    out["absent_entries"] = sum(1 for prn in searches if prn not in source_prns)
    out["absent_opportunities"] = sum(
        int(v[0]) for prn, v in searches.items() if prn not in source_prns)
    out["absent_nominations"] = sum(
        1 for prn, v in searches.items()
        if prn not in source_prns and float(v[1]) >= NOMINATION)
    out["absent_max_ratio"] = max(
        [float(v[1]) for prn, v in searches.items() if prn not in source_prns],
        default=0.0)
    out["target_wrong_locks"] = sum(
        1 for rec in out["detections"]
        if rec["lock_present"] and not rec["matched"] and not rec["expect_miss"])
    return out


# --------------------------------------------------------------------------
# Aggregation.
# --------------------------------------------------------------------------
def _rate(k: int, n: int) -> dict:
    return rate_block(k, n)


def aggregate(evals: list[dict]) -> dict:
    summary: dict = {
        "noise_pcps": {}, "noise_proc": {}, "detections": [],
        "proc_false_locks": {}, "totals": {},
    }
    # ---- noise PCPS ----
    noise_pcps: dict[str, list[dict]] = {}
    for ev in evals:
        if ev["kind"] == "pcps" and ev["noise"] is not None:
            noise_pcps.setdefault(ev["stratum"], []).append(ev["noise"])
    for stratum in sorted(noise_pcps, key=lambda s: int(s.split("=")[1])):
        rows = noise_pcps[stratum]
        all_ratios = sorted(r for row in rows for r in row["ratios"])
        max_ratios = sorted(row_ratios_max(row) for row in rows)
        above_nom = sum(row["above_nom"] for row in rows)
        above_floor = sum(row["above_floor"] for row in rows)
        trials_nom = sum(row["trial_above_nom"] for row in rows)
        trials_floor = sum(row["trial_above_floor"] for row in rows)
        summary["noise_pcps"][stratum] = {
            "trials": len(rows), "n_peaks": len(all_ratios),
            "peak_ratio_dist": dist_stats(all_ratios),
            "trial_max_ratio_dist": dist_stats(max_ratios),
            "peaks_above_nom": _rate(above_nom, len(all_ratios)),
            "peaks_above_floor": _rate(above_floor, len(all_ratios)),
            "trials_above_nom": _rate(trials_nom, len(rows)),
            "trials_above_floor": _rate(trials_floor, len(rows)),
        }
    # ---- noise proc ----
    noise_proc: dict[str, list[dict]] = {}
    for ev in evals:
        if ev["kind"] == "proc" and ev["noise"] is not None:
            noise_proc.setdefault(ev["stratum"], []).append(ev["noise"])
    for stratum in sorted(noise_proc, key=lambda s: int(s.split("=")[1])):
        rows = noise_proc[stratum]
        n_trials = len(rows)
        n_search_prns = sum(r["n_searches"] for r in rows)
        n_entries = sum(r["n_search_entries"] for r in rows)
        lock_events = sum(r["n_lock_events"] for r in rows)
        trials_lock = sum(r["any_lock"] for r in rows)
        summary["noise_proc"][stratum] = {
            "trials": n_trials,
            "prn_sweep_opportunities": n_search_prns,
            "prn_trial_entries": n_entries,
            "lock_events": lock_events,
            "trials_with_lock": trials_lock,
            "per_prn_sweep_lock": _rate(lock_events, n_search_prns),
            "per_trial_lock": _rate(trials_lock, n_trials),
            "searches_above_nom": _rate(sum(r["n_above_nom"] for r in rows),
                                        n_entries),
            "max_search_ratio_score": max([r["max_search_ratio"] for r in rows],
                                          default=0.0),
        }
    # ---- detection groups ----
    groups: dict[tuple, list[dict]] = {}
    for ev in evals:
        for rec in ev["detections"]:
            key = (rec["block"], rec["kind"], rec["stratum"], rec["role"])
            groups.setdefault(key, []).append(rec)
    for key in sorted(groups):
        block, kind, stratum, role = key
        recs = groups[key]
        n = len(recs)
        base = {"block": block, "kind": kind, "stratum": stratum, "role": role,
                "expect_miss": bool(recs[0]["expect_miss"]), "n": n}
        if kind == "pcps":
            detected = sum(1 for r in recs if r["detected"])
            above = sum(1 for r in recs if r["above_floor"])
            base.update({
                "detected": _rate(detected, n),
                "above_floor": _rate(above, n),
                "delay_ok": _rate(sum(r["delay_ok"] for r in recs), n),
                "freq_ok": _rate(sum(r["freq_ok"] for r in recs), n),
                "alias": sum(1 for r in recs if r["alias"]),
                "absent_nominations": sum(r["absent_nominations"] for r in recs),
                "absent_max_ratio": max([r["absent_max_ratio"] for r in recs],
                                        default=0.0),
            })
            if recs[0]["block"] == "A" and stratum in ("vector", "multi"):
                base["exact"] = _rate(sum(1 for r in recs if r["exact"]), n)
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
            base.update({
                "matched": _rate(matched, n),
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
    absent_nom = sum(ev["absent_nominations"] for ev in sig_proc)
    wrong_target = sum(ev["target_wrong_locks"] for ev in sig_proc)
    all_losses = sum(r["n_losses"] for ev in sig_proc for r in ev["detections"])
    summary["proc_false_locks"] = {
        "signal_trials": len(sig_proc),
        "trials_with_false_lock": fl_trials,
        "false_lock_events": fl_events,
        "absent_prn_sweep_opportunities": absent_opp,
        "per_absent_prn_sweep": _rate(fl_events, absent_opp),
        "trials_with_false_lock_rate": _rate(fl_trials, len(sig_proc)),
        "absent_nominations": absent_nom,
        "absent_nomination_rate": _rate(absent_nom, absent_opp),
        "target_wrong_locks": wrong_target,
        "loss_events_on_injected": all_losses,
    }
    summary["totals"] = {
        "pcps_evals": sum(1 for ev in evals if ev["kind"] == "pcps"),
        "proc_evals": sum(1 for ev in proc_evals),
    }
    return summary


def row_ratios_max(row: dict) -> float:
    return max(row["ratios"]) if row["ratios"] else 0.0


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


def run_independent(acq_binary: Path, replicas: Path, threads: int) -> dict:
    env = dict(os.environ, RAYON_NUM_THREADS=str(threads),
               L5_REPLICAS=str(replicas))
    out = {"status": "ran", "threads": threads,
           "replicas_sha256": digest_file(replicas),
           "replicas_bytes": replicas.stat().st_size,
           "binary_sha256": digest_file(acq_binary), "modes": {}}
    for mode, expected in (("matrix", 20), ("holdout", 8)):
        start = time.monotonic()
        proc = subprocess.run([str(acq_binary), mode], env=env,
                              capture_output=True, text=True)
        elapsed = time.monotonic() - start
        parsed = parse_acquisition(proc.stdout)
        ok = (proc.returncode == 0 and parsed["total"] is not None
              and all(v == 0 for v in parsed["total"])
              and len(parsed["scenarios"]) == expected)
        out["modes"][mode] = {
            "expected_scenarios": expected,
            "n_scenarios": len(parsed["scenarios"]),
            "scenarios": parsed["scenarios"],
            "total": parsed["total"],
            "returncode": proc.returncode,
            "seconds": elapsed,
            "pass": ok,
        }
    return out


# --------------------------------------------------------------------------
# Markdown rendering.
# --------------------------------------------------------------------------
def pct(rate: dict, key: str = "rate") -> str:
    if rate is None:
        return "-"
    r = rate["rate"]
    w = rate["wilson"]
    c = rate["cp"]
    if rate["k"] == 0:
        ci = f"[0, {100 * c[1]:.2f}]"
    elif rate["k"] == rate["n"]:
        ci = f"[{100 * c[0]:.2f}, 100]"
    else:
        ci = f"[{100 * w[0]:.1f}, {100 * w[1]:.1f}]"
    return f"{rate['k']}/{rate['n']} ({100 * r:.1f}% {ci})"


def pct_short(rate: dict) -> str:
    if rate is None:
        return "-"
    r = rate["rate"]
    w = rate["wilson"]
    if rate["k"] == 0:
        return f"{rate['k']}/{rate['n']} (0%)"
    if rate["k"] == rate["n"]:
        return f"{rate['k']}/{rate['n']} (100%)"
    return f"{rate['k']}/{rate['n']} ({100 * r:.1f}% [{100 * w[0]:.1f},{100 * w[1]:.1f}])"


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
    add(f"- Baseline commit: `{meta['baseline']}`")
    add(f"- Receiver sources: {meta['receiver_hashes']}")
    add(f"- Driver source: {meta['driver_hash']}")
    add(f"- Driver binary sha256: `{meta['binary_sha256']}`")
    add(f"- Generator selftest: {meta['selftest']}")
    add(f"- Threads: {meta['threads']} (RAYON_NUM_THREADS)")
    add(f"- Total receiver time: {meta['seconds']:.1f} s")
    add(f"- Plan digest (all blocks): `{meta['plan_sha256']}`")
    add("")
    add("### A. Noiseless grid-aligned vector checks")
    add("")
    add("| stratum | role | exact | detected | delay error samples p50/max | freq error Hz p50/max |")
    add("|---|---|---|---|---|---|")
    for g in summary["detections"]:
        if g["block"] != "A":
            continue
        add(f"| {g['stratum']} | {g['role']} | {pct_short(g.get('exact'))} | "
            f"{pct(g['detected'])} | "
            f"{fmt_num(g['delay_err_samples']['p50'], 0)}/{fmt_num(g['delay_err_samples']['max'], 0)} | "
            f"{fmt_num(g['abs_freq_err_hz']['p50'], 1)}/{fmt_num(g['abs_freq_err_hz']['max'], 1)} |")
    add("")
    add("### B1. Pure-noise PCPS (all 32 PRNs, 12 ms window)")
    add("")
    add("| noise | trials | peaks | peak ratio p50/p95/p99/max | trial max ratio p50/p95 | peaks >= 3.4 | peaks >= floor | trials any >= 3.4 |")
    add("|---|---|---|---|---|---|---|---|")
    for stratum, s in summary["noise_pcps"].items():
        d = s["peak_ratio_dist"]
        m = s["trial_max_ratio_dist"]
        add(f"| {stratum} | {s['trials']} | {s['n_peaks']} | "
            f"{d['p50']:.2f}/{d['p95']:.2f}/{d['p99']:.2f}/{d['max']:.2f} | "
            f"{m['p50']:.2f}/{m['p95']:.2f} | "
            f"{pct(s['peaks_above_nom'])} | {pct(s['peaks_above_floor'])} | "
            f"{pct(s['trials_above_nom'])} |")
    add("")
    add("### B2. Pure-noise `l5::process` false locks (all 32 PRNs, 200 ms)")
    add("")
    add("| noise | trials | search (PRN,sweep) | lock events | trials with lock | per PRN-sweep | per trial | nominations >= 3.4 |")
    add("|---|---|---|---|---|---|---|---|")
    for stratum, s in summary["noise_proc"].items():
        add(f"| {stratum} | {s['trials']} | {s['prn_sweep_opportunities']} | "
            f"{s['lock_events']} | {s['trials_with_lock']} | "
            f"{pct(s['per_prn_sweep_lock'])} | {pct(s['per_trial_lock'])} | "
            f"{pct(s['searches_above_nom'])} |")
    add("")
    add("### Signal strata")
    add("")
    add("Rates: successes/n, Wilson 95% CI; for 0/n or n/n the exact "
        "Clopper-Pearson 95% bound; pcps floor = max(3.4, 0.01*max ratio); "
        "detected = ratio >= floor, circular delay error <= 3 samples (1 chip), "
        "|freq error| <= 250 Hz; matched lock = Lock event, Lock.sample and first "
        "Prompt delay error <= 3 samples, |first Doppler error| <= 100 Hz, "
        "first Prompt nh20 equal to truth.")
    add("")
    for block, title in (("C", "C. Single-signal C/N0 sweep"),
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
            add(f"{kind}:")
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
                        f"{g['alias']} | {g['absent_nominations']} |")
            else:
                add("| stratum | role | n | lock present | delay ok | doppler ok | NH ok | matched | retained | abs lock delay err p50/max | abs doppler err Hz p50/max |")
                add("|---|---|---|---|---|---|---|---|---|---|---|")
                for g in krows:
                    add(f"| {g['stratum']} | {g['role']} | {g['n']} | "
                        f"{pct_short(g['lock_present'])} | {pct_short(g['delay_ok'])} | "
                        f"{pct_short(g['doppler_ok'])} | {pct_short(g['nh_ok'])} | "
                        f"{pct(g['matched'])} | {pct_short(g['retained'])} | "
                        f"{fmt_num(g['lock_delay_err_samples']['p50'], 0)}/{fmt_num(g['lock_delay_err_samples']['max'], 0)} | "
                        f"{fmt_num(g['abs_doppler_err_hz']['p50'], 1)}/{fmt_num(g['abs_doppler_err_hz']['max'], 1)} |")
            add("")
    pf = summary["proc_false_locks"]
    add("### False locks during signal-present `l5::process` trials")
    add("")
    add(f"- signal trials: {pf['signal_trials']}")
    add(f"- trials with a lock on an absent PRN: {pf['trials_with_false_lock']}/{pf['signal_trials']} "
        f"(Wilson 95% CI [{100 * pf['trials_with_false_lock_rate']['wilson'][0]:.2f}, {100 * pf['trials_with_false_lock_rate']['wilson'][1]:.2f}]%)")
    add(f"- absent-PRN false lock events: {pf['false_lock_events']} / {pf['absent_prn_sweep_opportunities']} PRN-sweeps "
        f"({pct(pf['per_absent_prn_sweep'])})")
    add(f"- absent-PRN nominations >= 3.4: {pf['absent_nominations']} / {pf['absent_prn_sweep_opportunities']} "
        f"({pct(pf['absent_nomination_rate'])})")
    add(f"- target PRN locks failing truth (wrong lock): {pf['target_wrong_locks']}")
    add(f"- Loss events on injected PRNs: {pf['loss_events_on_injected']}")
    ind = summary.get("independent")
    if ind is not None:
        add("")
        add("### Independent 20 + 8 scenarios (`l5_acquisition` example)")
        add("")
        if ind.get("status") == "ran":
            add(f"- replicas sha256 `{ind['replicas_sha256'][:16]}` ({ind['replicas_bytes']} bytes), "
                f"binary sha256 `{ind['binary_sha256'][:16]}`, threads {ind['threads']}")
            for mode, m in ind["modes"].items():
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
        h.update(name.encode() + b"\n" + plans[name].encode())
    return h.hexdigest()


def cmd_plan(args) -> int:
    out = Path(args.out)
    (out / "plan").mkdir(parents=True, exist_ok=True)
    trials = build_trials()
    plans = {name: plan_text(trials[name]) for name in BLOCKS}
    manifest = {}
    for name in BLOCKS:
        path = out / "plan" / f"{name}.plan"
        path.write_text(plans[name])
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
    out = {}
    for rel in ("crates/gnss-core/src/l5.rs", "crates/gnss-core/src/l5/search.rs",
                "crates/gnss-core/src/l5/track.rs",
                "crates/gnss-core/examples/l5_pfa.rs"):
        p = Path(rel)
        out[rel] = digest_file(p)[:16] if p.exists() else "missing"
    return out


def receiver_source_digest() -> str:
    """Digest over the three receiver source files (not machine-dependent)."""
    h = hashlib.sha256()
    for rel in ("crates/gnss-core/src/l5.rs", "crates/gnss-core/src/l5/search.rs",
                "crates/gnss-core/src/l5/track.rs"):
        h.update(Path(rel).read_bytes())
    return h.hexdigest()[:16]


def cmd_run(args) -> int:
    out = Path(args.out)
    (out / "plan").mkdir(parents=True, exist_ok=True)
    (out / "raw").mkdir(parents=True, exist_ok=True)
    trials = build_trials()
    plans = {name: plan_text(trials[name]) for name in BLOCKS}
    blocks = [b.strip() for b in args.blocks.split(",") if b.strip()] if args.blocks else list(BLOCKS)
    for b in blocks:
        if b not in plans:
            raise SystemExit(f"unknown block {b}")
    binary = Path(args.binary)
    threads = args.threads
    env = dict(os.environ, RAYON_NUM_THREADS=str(threads))
    block_seconds: dict[str, float] = {}
    selftest_text = "not run"
    if not args.analyze_only:
        st = subprocess.run([str(binary), "selftest"], env=env,
                            capture_output=True, text=True)
        if st.returncode != 0:
            raise SystemExit(f"generator selftest failed: {st.stderr}")
        selftest_text = st.stderr.strip().splitlines()[-1] if st.stderr.strip() else "ok"
        for name in blocks:
            plan_path = out / "plan" / f"{name}.plan"
            raw_path = out / "raw" / f"{name}.jsonl"
            plan_path.write_text(plans[name])
            start = time.monotonic()
            proc = subprocess.run([str(binary), "batch", str(plan_path), str(raw_path)],
                                  env=env, capture_output=True, text=True)
            elapsed = time.monotonic() - start
            if proc.returncode != 0:
                raise SystemExit(f"block {name} failed: {proc.stderr}")
            block_seconds[name] = elapsed
            print(f"block {name}: {len(trials[name])} trials in {elapsed:.1f} s",
                  file=sys.stderr)
    # Analyze raw outputs.
    evals: list[dict] = []
    analyzed_blocks: list[str] = []
    for name in BLOCKS:
        raw_path = out / "raw" / f"{name}.jsonl"
        if not raw_path.exists():
            continue
        rows = [json.loads(line) for line in raw_path.read_text().splitlines() if line.strip()]
        if len(rows) != len(trials[name]):
            raise SystemExit(f"block {name}: {len(rows)} rows vs {len(trials[name])} trials")
        for trial, row in zip(trials[name], rows):
            evals.append(evaluate(trial, row))
        analyzed_blocks.append(name)
    summary = aggregate(evals)
    # Independent scenarios.
    independent = None
    if args.replicas:
        if args.analyze_only:
            prev = out / "independent.json"
            if prev.exists():
                independent = json.loads(prev.read_text())
        else:
            acq = Path(args.acquisition_binary) if args.acquisition_binary else \
                Path("target/release/examples/l5_acquisition")
            if not acq.exists():
                independent = {"status": "skipped",
                               "reason": "l5_acquisition binary not built"}
            elif not Path(args.replicas).exists():
                independent = {"status": "skipped",
                               "reason": "replicas file not found"}
            else:
                independent = run_independent(acq, Path(args.replicas), threads)
                (out / "independent.json").write_text(json.dumps(independent, indent=2, sort_keys=True) + "\n")
    elif (out / "independent.json").exists() and args.analyze_only:
        independent = json.loads((out / "independent.json").read_text())
    if independent is not None:
        summary["independent"] = independent
    meta = {
        "baseline": BASELINE,
        "receiver_digest": receiver_source_digest(),
        "receiver_hashes": json.dumps(source_hashes(), sort_keys=True),
        "driver_hash": digest_file(Path("crates/gnss-core/examples/l5_pfa.rs"))[:16],
        "binary_sha256": digest_file(binary),
        "selftest": selftest_text,
        "threads": threads,
        "seconds": sum(block_seconds.values()),
        "block_seconds": block_seconds,
        "plan_sha256": plan_digest(plans),
        "analyzed_blocks": analyzed_blocks,
        "trials": {b: len(trials[b]) for b in analyzed_blocks},
    }
    if args.analyze_only and (out / "summary.json").exists():
        old = json.loads((out / "summary.json").read_text())
        old_seconds = old.get("meta", {}).get("block_seconds", {})
        meta["block_seconds"] = old_seconds
        meta["seconds"] = sum(old_seconds.values())
        if old.get("meta", {}).get("selftest"):
            meta["selftest"] = old["meta"]["selftest"]
    summary["meta"] = meta
    (out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    (out / "results.md").write_text(render_markdown(summary))
    print(f"wrote {out / 'summary.json'} and {out / 'results.md'}; "
          f"trials={sum(meta['trials'].values())} receiver_seconds={meta['seconds']:.1f}")
    return 0


def cmd_selftest(args) -> int:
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
    p1 = {k: plan_text(t1[k]) for k in BLOCKS}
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
    rn = sub.add_parser("run")
    rn.add_argument("--binary", required=True)
    rn.add_argument("--out", required=True)
    rn.add_argument("--replicas", default=None)
    rn.add_argument("--acquisition-binary", default=None)
    rn.add_argument("--blocks", default=None)
    rn.add_argument("--threads", type=int, default=2)
    rn.add_argument("--analyze-only", action="store_true")
    args = ap.parse_args()
    if args.cmd == "selftest":
        return cmd_selftest(args)
    if args.cmd == "plan":
        return cmd_plan(args)
    if args.cmd == "run":
        if args.threads < 1 or args.threads > 2:
            ap.error("threads must be 1 or 2 (bounded resource policy)")
        return cmd_run(args)
    return 1


if __name__ == "__main__":
    sys.exit(main())
