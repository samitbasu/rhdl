# Engineering practices

These practices are project-agnostic. They travel with me between repositories;
project-specific notes live in the final section, which you can delete when
copying this file elsewhere.

## Design philosophy

1. **Prefer the simplest design that exploits the problem's invariants.**
   Before designing for the general case, identify the invariant that makes the
   common case cheap (e.g. "the routing graph is fixed while a gesture is in
   progress — cache the router per gesture" beats an incremental graph
   migration). When a plan is getting large, stop and check whether a simpler
   observation collapses it.
2. **"Simple" means no over-engineering — it does not mean avoiding
   complexity or abstraction.** Sharp tools (higher-ranked trait bounds,
   advanced generics) are permitted, but they are sharp: each use needs a
   justification. Speculative machinery for problems we don't have yet is
   over-engineering; a well-chosen abstraction for a problem we do have is not.
3. **Fix the API, don't work around it.** If a new feature is awkward because
   of the current API's shape, spike and rework the API first. Work-arounds are
   fragile, accumulate as rot, and the rework is an opportunity to reconsider
   the structure. (A per-feature fallback that patched around a missing input
   model lived exactly one day before the model grew the missing concept and
   the fallback was deleted — build the concept first.)
4. **Tech debt is a real concern.** A forked or parallel implementation of
   anything *will* diverge from its sibling and generate issues downstream.
   Treat duplication and drift as costs on par with bugs.

## DRY and shared functionality

- **Copy-paste is to be avoided wherever possible.** Parallel implementations
  that must be updated in lockstep are silent-drift hazards.
- The preference ladder for sharing functionality:
  **pure functions → helper functions → methods on structs/enums → macros
  (last resort).** All of these beat pasting the logic again.
- Policy that several call sites must agree on (a hit-test priority order, a
  z-order, a dispatch sequence) should be **encoded once** — as data or a
  single resolver — and consumed everywhere, so the sites cannot disagree.
- **External crates are preferred to reproducing their functionality in-app.**
  If a library we already depend on computes the thing (e.g. the UI toolkit's
  text-layout engine), consume its output rather than approximating it —
  even at modest integration cost — because the in-house approximation will
  drift.

## The type system encodes invariants

- **Illegal states should be unrepresentable.** Mutually exclusive application
  modes are one enum, not N `Option`/`bool` fields. A press-with-origin is
  `Option<Press { origin }>`, never `pointer_down: bool` + `origin:
  Option<_>` which can disagree.
- **No naked `bool` arguments.** Use a two-variant enum or a typed wrapper
  that names the meaning at the call site.
- **No naked `f32`/`f64` arguments.** A bare float in a signature carries no
  meaning. Wrap it in a newtype naming the semantic (`Zoom`, `Progress`,
  `WorldDistance`): constructor to wrap, `impl From<Newtype> for f32` so callees
  extract via `Into`. If the value is *constrained* (non-negative, unit
  interval), it stays wrapped everywhere and the newtype enforces the
  constraint — clamping constructors, saturating ops implemented once on
  `std::ops` impls (never re-clamped at call sites), NaN handled so ordering
  is total.
- **Durations are `core::time::Duration`. Always.** Convert to float seconds
  only at foreign API boundaries. This makes negative durations and unit
  confusion unrepresentable, and deletes their guard code.
- Prefer typed enums with `Into` impls over threading primitives through
  layers.

## Comments

- Follow the clean-code principle: **comment only surprising or unexpected
  behavior.** Never narrate what the code does, where a change came from, or
  why a change is correct — that is reviewer-talk, noise once merged.
- If a function needs a comment to be understood, that is refactoring
  pressure, not documentation debt. **Heavily commented code is a warning to
  the reader that it requires extra thought** — restructure until the comment
  is unnecessary.
- Prefer names and types that make intent clear; comments drift, names and
  types do not.
- Data structures are commented only when part of a public API or when their
  intent is non-obvious.

## Dependencies

- Before building a feature on a deprecated or outdated API, **migrate the
  dependency to its latest version first**, then build on the current API.
  Building on the old surface doubles the eventual migration.

## Testing and verification

- A test must **prove** what it claims: if it depends on a geometric or
  structural precondition (two rects overlap, a target exists), assert the
  precondition inside the test so it can't silently stop testing anything.
- A regression test must fail without its fix. Run it against the unfixed code
  before committing.
- Verify UI behavior **through the full real path** (dispatch, tool switching,
  event flow), not only through isolated component tests — isolated tests can
  pass while the integrated path misbehaves.
- Refactors declared behavior-preserving must not change any test outcome.
  Behavior *changes* are enumerated explicitly (what, where, why) at review
  time, never discovered later.
- Golden/regression tests guard end-to-end behavior; regenerating a golden is
  an acceptance step whose diff gets reviewed, not a chore to silence.
- Zero clippy warnings; new code lands with its tests.

## Developer-facing tooling

- For author/dev tooling, prefer the console and an edit-and-re-run loop over
  in-app UI (transport controls, guards, on-screen error panes). Print errors
  where the developer already is; keep flags few and composable.
- Errors that point at a file should carry spans and render with the source
  attached (e.g. miette-style reports), not stringly byte offsets.

## Workflow conventions

- Commit messages explain the *why* and the shape of the change; intentional
  behavior changes are listed in the message.
- Breaking changes are acceptable while a project is undeployed, in the name
  of simplification — note them clearly.
- **A worktree is cut from `origin/main`, fetched first** (`git fetch origin
  && git worktree add <dir> -b <branch> origin/main`), never from the local
  `main` or another branch: fixes land in quick succession,
  and a branch cut from a stale base rebuilds what is already merged and
  conflicts on the way in.
- **A rebase or merge that touches what the user tried needs a manual
  verification again.** A UI change the user has approved is approved as it
  looked then; once a rebase has brought in other changes to the same
  region, put the rebased build up for them to try again before the PR is
  called ready — green CI and a green walk do not stand in for it.
- **Stop only the processes you started, by PID or task handle — never
  `pkill`, `killall` or `pkill -f` by name.** Agents share the machine, and a
  pattern matches every agent's browsers, servers and walks. Background
  commands are stopped through their task; a process you did not start is
  left alone, and the user is told of it.
- **Aesthetic choices are the user's.** Icons, colours, layout, spacing,
  typography, wording on screen — anything about how the app looks or
  reads — are run past the user before they land, never decided on their
  behalf. Where there are candidates, show all of them (rendered, at the
  size they will be used, beside what surrounds them), give a
  recommendation, and wait for the pick.
- **A change that touches the UI or UX is tried by the user before its PR
  is approved.** Put the build up where they can reach it and say so on the PR;
  passing tests and screenshots do not stand in for their own hands on it.

---

# Project notes: RHDL

A hardware description language that is a subset of Rust. A design is written
as Rust types plus `#[kernel]` functions; RHDL simulates it natively, compiles
it to Verilog, and checks that the two agree. The repository is public.

## The crates

| Crate | Owns |
|---|---|
| `rhdl` | the facade users depend on: the prelude, and most compiler tests (`tests/`) |
| `rhdl-bits` | `Bits<N>`, `SignedBits<N>` and the dynamic-width types |
| `rhdl-core` | the compiler, the circuit traits, simulation, test benches, tracing |
| `rhdl-macro`, `rhdl-macro-core` | the proc macros, and the testable code behind them |
| `rhdl-fpga` | the core library: DFFs, RAMs, FIFOs, streams, pipes, AXI4-Lite, clock-domain crossing |
| `rhdl-vlog` | the Verilog AST that all generated Verilog goes through |
| `rhdl-toolchains`, `rhdl-bsp` | vendor tool flows, and board support |
| `rhdl-span`, `rhdl-trace-type`, `rhdl-surfer-plugin` | source spans, the trace type format, the Surfer waveform plugin |
| `doc/book`, `doc/mdbook-rhdl` | the book, and its mdbook preprocessor |
| `xtask` | development tasks, run as `cargo xtask <task>`; arguments use `clap`, commands run through `duct` |

## The compiler pipeline

Everything here is in `crates/rhdl-core/src`.

```
Rust source -> AST -> MIR -> type inference -> RHIF   (compiler/stage1.rs)
            -> RTL -> Verilog                         (compiler/stage2.rs)
               RTL -> NTL                             (compiler/stage3.rs)
```

- **RHIF** still has structs, enums and field paths. **RTL** is flat bit
  vectors with bit ranges. **NTL** is a netlist with one node per bit.
- Each stage runs its passes in a loop until nothing changes. A simplification
  belongs in a pass, not in whatever consumes the result.
- The NTL finds logic loops whenever a circuit's descriptor is built. It also
  backs `drc::no_combinatorial_paths`, which runs only when a test calls it
  and takes only synchronous circuits.
- Compiler errors are miette reports that point at the user's source. Keep the
  source location when a pass rewrites an op.

## Writing hardware

- A circuit is a struct whose fields are its subcircuits. Its kernel maps the
  inputs and `q` (the subcircuits' outputs) to the outputs and `d` (their
  inputs). State lives in subcircuits such as `DFF`, never in the kernel.
- Kernels are limited to the supported subset of Rust: no references and no
  closures. The practices above on `bool`, floats and `Duration` apply to host
  code. In a kernel, `bool` is the type of a condition and is fine as a signal.
- A change to a core's latency, or a new path from an input to an output with no
  register between, is a behavior change. Call it out.
- A new core comes with tests that: simulate it; run the generated Verilog
  against the same trace in Icarus (`run_iverilog`); and check for
  combinatorial paths, unless it is combinatorial by design.

## Working in the repository

- `iverilog` must be on the `PATH` for the co-simulation tests.
- Test one crate with `cargo test -p rhdl-fpga`, the book's examples with
  `cargo test -p code`.
- `cargo xtask ci` runs what CI runs: rustfmt, clippy with warnings denied,
  the nextest suite and the doctests. It needs `cargo-nextest`.
- **Never run ignored tests wholesale** (`--ignored`, `--include-ignored`). Some
  build a bitstream and flash the attached FPGA. Run one by name, after
  reading it.
- Snapshots use `expect_test`. `UPDATE_EXPECT=1` rewrites them; read the diff.
- Snapshot files end in `.expect`. `.gitignore` drops every `*.v`, `*.vcd`,
  `*.vcd.rhdl`, `*.dot`, `*.rhif`, `*.log` and JSON at the top of a crate,
  so a snapshot with one of those names is silently never committed.
- No absolute paths in anything checked in. Error reports name the source file,
  so a test that snapshots one replaces the repository root with `<repo>`, as
  `miette_report` in `crates/rhdl/tests/common/mod.rs` does.
- Build the book with `cargo xtask book build`. It needs `zsh` and the mdbook
  plugins named in `doc/book/book.toml`. Command output is cached in
  `doc/book/db`; after `cargo xtask book clean`, the next build reruns every
  command, including the ones that flash an FPGA.
- The book's code samples are included from `doc/book/src/code`, which is
  compiled and tested. Change the code there, not in the chapter.
- `rhdl/`, `rhdl-bsp/` and `rhdl-x/` at the top level are untracked leftovers. The
  crates are under `crates/`.
