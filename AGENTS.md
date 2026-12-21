# GNSScope

GNSScope is an offline GPS L1 C/A software receiver and analysis desktop application written in Rust. It processes recorded Int8 or Int16 interleaved IQ files through acquisition, tracking, navigation-message decoding, observables, continuous PVT, and GUI persistence/visualization. Live SDR input is not implemented.

## Project

- **Workspace:** `gnsscope` (Rust 2024, Rune) is the only desktop binary and the default Cargo member. The two library crates are `gnss-core` and `gnss-data`.
- **Entry point:** `crates/gnsscope/src/main.rs`. Use the root lockfile. Desktop releases target `gnsscope` on every platform.
- **Reference implementation:** GNSS-SDR under `reference/gnss-sdr/` when present.
- **Current status:** M0-M2 are implemented. [GitHub Issues](https://github.com/Sereinme/GNSScope/issues) tracks priorities, ownership and completion. `docs/roadmap.md` and `docs/receiver-readiness-audit.md` preserve design context and verification evidence.

## Commands

```bash
cargo run --locked
cargo build --release --locked
cargo test --locked -p gnsscope
cargo test --workspace --locked
cargo test --locked -p gnss-core --lib
./scripts/package-rune-macos.sh  # macOS
python3 -B scripts/check-rune-workbench.py  # macOS, after packaging
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

Real-data regressions require the gitignored datasets under `data/`; some long release regressions are marked `#[ignore]` and must be selected explicitly. A green default test run without those datasets is not full receiver validation.

## Architecture

- `gnss-data`: generated GPS L1 C/A PRN tables with no runtime dependencies.
- `gnss-core`: IQ I/O, PCPS acquisition, DLL/PLL tracking, bit synchronization, GPS NAV decoding, RINEX navigation fallback, observables, WLS/Hatch/Kalman PVT, velocity/time output, channel admission, reacquisition, and `StreamingPvtRunner` orchestration.
- `gnsscope`: Rune desktop workbench in `crates/gnsscope`, with settings, linked diagnostics, background queue, replay, candidate comparison and CSV export. The workbench stores its history and preferences in `rune-runs.sqlite3`. Use `GNSSCOPE_RUNE_LIBRARY` to isolate test runs.

The receiver is a bounded, single-pass file-streaming pipeline. Acquisition and active-channel tracking can run in parallel, but state and events are merged deterministically by PRN and PVT epochs advance serially. Preserve absolute sample indices and per-channel NCO continuity across chunks.

ADR-0002's signal trait abstraction is accepted design intent but remains deferred: production code currently uses concrete GPS L1 C/A types. Do not describe multi-signal support as implemented.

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
