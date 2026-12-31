# GNSScope

GNSScope is an offline software receiver and desktop workbench. Each run processes one GPS signal family (L1 C/A, L1C, L2C or L5) or BeiDou B1I. The workbench reads recorded samples, including supported single-channel LabSat 4 `.LS4` files with a matching INI. Live SDR input and joint positioning remain outside the implemented scope.

## Blood development branch

`rewrite/blood` builds its receiver and desktop from [eight Blood packages](blood/workspace.blood). See [ADR-0007](docs/adr/0007-blood-workbench.md) for the sampling, worker and replay boundaries, the [build guide](blood/README.md) for platform dependencies and the [validation guide](docs/blood/validation.md) for public and recording-based checks. `blood/desktop/main.blood` starts both the CLI and the native workbench. The Rust and Rune workspace below supplies the regression reference and stable release.

```sh
mkdir -p target
cd blood
blood pkg fetch
blood check --frozen --all-errors
blood test --release --engine native --all-errors --frozen
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o ../target/gnsscope-blood
cd ..
python3 -B scripts/blood_examples_qa.py --binary target/gnsscope-blood
python3 -B scripts/blood_qa.py --binary target/gnsscope-blood --plan all
```

Use `--ui DB` or `GNSSCOPE_BLOOD_LIBRARY` for a fresh Blood test library. Every completed run needs its adjacent `.run-<id>` folder. Import closed Rune copies read-only. Signal changes use the same recording and determinism gates as the reference, with `scripts/blood_qa.py --determinism all` for Blood. Regenerate the Blood CNAV-2 tables with `scripts/gen_cnav2_ldpc.py --blood` and the pinned source file.

## Project

- **Cargo workspace:** `gnsscope` (Rust 2024, Rune) is the default Cargo member. The two library crates are `gnss-core` and `gnss-data`.
- **Entry point:** `crates/gnsscope/src/main.rs`. Use the root lockfile. Desktop releases target `gnsscope` on every platform.
- **Reference implementation:** GNSS-SDR under `reference/gnss-sdr/` when present.
- **Current status:** [GitHub Issues](https://github.com/Sereinme/GNSScope/issues) tracks priorities, ownership and completion. See the [roadmap](docs/roadmap.md), [QA guide](docs/qa.md) and [0.8.9 validation](docs/validation/0.8.9/README.md). The receiver readiness audit records an earlier baseline.

## Commands

```bash
cargo run --locked
cargo build --release --locked
cargo test --locked -p gnsscope
cargo test --release --workspace --locked --lib --bins
cargo test --locked -p gnss-core --lib
./scripts/package-rune-macos.sh  # macOS
python3 -B scripts/qa.py --list
python3 -B scripts/qa.py --plan source desktop
python3 -B scripts/qa.py source desktop  # after build, Python 3.11+ with NumPy and SciPy
python3 -B scripts/qa.py rust-workspace receiver  # requires recordings
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Select relevant groups from [the project QA skill](.opencode/skills/gnsscope-rune-qa/SKILL.md). The launcher uses fresh `target/qa/` outputs. Set `GNSSCOPE_QA_FIXTURES` to relocate the fixture tree. Real-data regressions require gitignored recordings and some `#[ignore]` tests need explicit selection. Report missing inputs, unrun checks and ignored tests separately.

## Architecture

- `gnss-data`: generated GPS L1 C/A PRN tables with no runtime dependencies.
- `gnss-core`: IQ I/O, PCPS acquisition, DLL/PLL tracking, bit synchronization, GPS NAV decoding, RINEX navigation fallback, observables, WLS/Hatch/Kalman PVT, velocity/time output, channel admission, reacquisition, and `StreamingPvtRunner` orchestration.
- `gnsscope`: Rune desktop workbench in `crates/gnsscope`, with settings, linked diagnostics, background queue, replay, candidate comparison and CSV export. The workbench stores its history and preferences in `rune-runs.sqlite3`. Use `GNSSCOPE_RUNE_LIBRARY` to isolate test runs.

The receiver is a bounded, single-pass file-streaming pipeline. Acquisition and active-channel tracking can run in parallel, but state and events are merged deterministically by PRN and PVT epochs advance serially. Preserve absolute sample indices and per-channel NCO continuity across chunks.

[ADR-0002](docs/adr/0002-signal-trait-abstraction.md) defines `SignalId`, component timing and `SignalKey`. Count distinct satellites for PVT. Preserve run and time origin across comparisons. L5 defaults to `strict`. Keep original MT10 flags, selected policy, range qualification and actual use separate. Both `research` and `l1_reference` are for offline research only.

## Current Priorities

Follow the [current milestones](https://github.com/Sereinme/GNSScope/milestones) for scheduling and [ADR-0006](docs/adr/0006-rune-signal-workbench.md) for the Rune workbench. Preserve receiver behavior, immutable completed runs and persistence semantics as diagnostics evolve. Consult `docs/roadmap.md` for the original multi-system, accuracy, dynamic, boundary and performance goals. Existing correctness and deterministic real-data regressions remain mandatory gates.

## Conventions

- Use the canonical domain terms from `CONTEXT.md` in code, docs, and issues.
- Read relevant ADRs before changing pipeline, persistence, GUI, or signal-extension design.
- Treat `docs/M1-PROGRESS.md`, `docs/M2-PROGRESS.md`, and PVT research notes as historical investigation records. They contain superseded failures and are not the current backlog.
- Edit `scripts/gen_prn_codes.py`, not generated `crates/gnss-data/src/prn_codes.inl`.
- Keep completed processing runs immutable; reprocessing creates a new run.
- Preserve deterministic serial/parallel behavior and verify signal-processing changes against real-data regressions.

## Agent skills

### Issue tracker

Track each independent item in [GitHub Issues](https://github.com/Sereinme/GNSScope/issues). See `docs/agents/issue-tracker.md`.

### Triage labels

The five canonical triage roles use their default label strings (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout: one `CONTEXT.md` plus `docs/adr/` at the repo root. See `docs/agents/domain.md`.
