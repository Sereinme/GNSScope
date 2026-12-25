---
name: gnsscope-rune-qa
description: Verify GNSScope changes with isolated Rune desktop, receiver, replay, export, archive, upgrade and public release checks. Use for GNSScope QA, regression planning and release evidence.
---

# GNSScope QA

Work from the GNSScope repository root. Read `AGENTS.md`, `CONTEXT.md`, `docs/qa.md` and the relevant ADRs. For persistence use ADR-0003, for signal identity ADR-0002 and for Rune ADR-0006. Inspect the current diff and preserve concurrent work. Respect a request for a specific binary, test, platform or static review.

## Select checks by change

Use the checkout's `scripts/qa.py --list` and `--help` for current flags. Start with `--plan` on the selected checks. It launches nothing. Rerun without `--plan` to collect evidence. Keep assertions enabled. Use Python 3.11+ with NumPy and SciPy for the complete Python suite.

```sh
python3 -B scripts/qa.py --list
python3 -B scripts/qa.py --plan source
python3 -B scripts/qa.py source
cargo build --release --locked -p gnsscope
python3 -B scripts/qa.py desktop
```

`source` covers formatting, Rust library and binary tests, Clippy and Python tests. For narrower changes, use the matching Cargo package and test filters. Add `--offline` to Cargo commands when dependencies are cached. For older checkouts without the launcher, inspect their scripts and use their own flags.

| Change | Additional checks |
| --- | --- |
| Window layout, language, palette, settings, shortcuts | `desktop` for smoke and native renders. Add `--event-replay-library PATH` only for the 109.662 s LOSS fixture. |
| Selection, queue, replay, projects, annotations, exports | `history` with the frozen inputs in `docs/qa.md`. Preserve the L1 C/A and L2C INI files beside their IQ. Add `long-exports` for streaming figures or reports. |
| L1 C/A, timing, acquisition or tracking | `rust-workspace receiver` with CTTC and LabSat 4. Check ordered outputs across serial and parallel modes. Select `l1-dynamic` for cold starts and `ls4` for packed pairs on all three bands. Each can run alone. |
| L2C | Build `l2c_pvt` from the same source as the workbench. Run `l2c-full` for exact CSV comparisons, sigma checks and negative cases. Add `s4` for independent checks on the same IQ, or run `l2c-core s4` without the desktop. Use TEX-CUP for independent antenna truth. |
| L5 | `l5 --reference PATH` for the three policies. Run `l5-healthy --healthy-iq PATH --truth PATH` separately. Use `s1` for the independent CM/Q5 reference. |
| Persistence and upgrades | `l5-archive`, `l5-faults` and `upgrade --previous OLD --upgrade-library DB` once per V01/V02 library. Check unchanged rows, queue, bindings, sidecars, cursor and restart. |
| Distribution | `smoke --binary EXE` per installed or extracted build. Compare package and source versions. Follow `docs/releases/README.md` for tag, workflow, public checks and recovery. |

## Protect the inputs

- Use `--binary` for an existing executable, including `Contents/MacOS/GNSScope` inside a macOS app. Match `CARGO_TARGET_DIR` to the build. Use `--expect-version` only for a known version that differs from the checkout. Avoid inferring the expected version from the program under test.
- Keep each run in a new `target/qa/` directory. The launcher generates one automatically. Set `GNSSCOPE_QA_FIXTURES` to a separate fixture root with `data/` and `target/` when needed. Use closed, checkpointed test copies. Never point the desktop at personal history, discard a WAL or modify a completed run. Keep both L5 archive streams with their database.
- Preserve logs, scripts, images, trees, database copies and hashes after a failure. Use a fresh sibling for retries. A skipped case, missing recording or unsupported platform remains an explicit gap. Check child reports as well as the exit code.

## Inspect Rune results

Compare rendered elements, accessibility, focus, clipping and actual pixels in the relevant languages, themes and sizes. Include 540 × 520 and 1568 × 900 when applicable. For changes at responsive breakpoints, test one point on either side. Check both window backgrounds and restart after theme changes. For PCPS, reset the view and select dB before comparing with the unscaled CSV.

Replay opens on `inspector-tab`. Click `configuration-tab` before checking parameters. Scope repeated keys under `analysis-left` and `analysis-right`. In compact split mode, check `analysis-pane-switcher` and the active pane. Confirm selection, time and the opposite chart stay fixed during horizontal table scrolling. Measure the direct `satellite-table` viewport and reveal `sat-sort-SEEN %` with a horizontal wheel event. Verify chrome clearance, inert background and focus restoration after Escape for menus.

Use `render_case` for independent copies and `render` for repeated launches of one disposable copy. Check nonuniform `start_sample` and channel transitions independently of event summaries. Verify annotations remain scoped to the selected record, presets keep the cursor and archived `settings` and `snapshot` bytes remain unchanged.

## Report what ran

Identify the commit or binary digest, OS, inputs, checks, counts and evidence directory. Separate local builds, packaged CI, downloaded releases and physical devices. Read `summary.json` and the child reports. Report `failed`, `missing`, `not_run`, Cargo `ignored` and Python skips separately. The workspace total already includes the Rust library and binary tests. Keep local paths and private data out of public reports.

For a public stable tag use `python3 -B scripts/verify_release.py --tag TAG --commit FULL_SHA` with a reviewed commit. Add `--require-latest` only when checking the current release. Verification reads GitHub and writes local evidence. Publishing, installing and replacing an app are separate tasks.

Keep the June 2023 LabSat recording (#11), healthy L5 sky data with independent truth (#33), Chinese IME (#85), system dialogs and drag and drop (#86), and physical scaling (#87) distinct. Simulations and non-strict L5 fixes cannot establish healthy sky accuracy. Scripted Rune actions cannot establish operating-system behavior.
