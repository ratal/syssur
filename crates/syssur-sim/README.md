# `syssur-sim`

Pure-Rust (Native & WebAssembly) simulation, FMI 2.0/3.0 co-simulation, native SysML v2 behavioral execution, Trade Studies, Monte-Carlo, and multiphysics solver bridge crate.

## Capabilities & Modules
- **FMI 2.0 / 3.0 CS & ME (`src/fmi/`)**:
  - `archive.rs` & `zip_util.rs`: Portable `fmi-schema` parser for FMI 2.0 & 3.0 `.fmu` archives (Native & WASM) plus `FMI-LS-WASM` archive detection.
  - `native.rs`: Native C ABI FMU loader via `fmi-tools/rust-fmi` (`fmi`) for Co-Simulation and Model Exchange binaries.
  - `ode.rs`: Pure-Rust ODE integrators (**Euler**, **RK4**, **RK45 Dormand-Prince**) with zero-crossing bisection for Model Exchange.
  - `bus.rs`: `FMI-LS-BUS` binary operation codec and monitor for CAN, CAN-FD, and CAN-XL frames.
  - `virtual_fmu.rs`: Portable Rhai-scripted virtual FMUs running identically on Desktop and WebAssembly.
- **Rhai Software-in-the-Loop Engine (`src/rhai_sil.rs`)**: Sandboxed Rhai co-simulation orchestrator coupling multiple FMUs, SysML parameters, and bus traffic.
- **100% Native SysML v2 / KerML Behavioral Execution (`src/behavior.rs`, `src/expr.rs`)**: Step-by-step execution of SysML v2 `Action`, `State` (including `parallel` orthogonal regions & `entry`/`do`/`exit`), and `Sequence` models with reversible `Snapshot` history (**Play / Pause / Step / Step Back**), breakpoints, active-node highlighting for canvas animation, and SysML v2 `occurrence`/`snapshot` trace export.
- **Zero-Metadata Auto UI Mock-ups (`src/mockup.rs`)**: Automatically derives interactive control widgets (sliders, toggles, enum selectors, signal trigger buttons, gauges, LEDs, time-series plots) directly from SysML v2 attributes, ports, and triggers.
- **Trade Studies & Monte-Carlo (`src/study.rs`)**: Evaluates `TradeStudies::TradeStudy` alternatives, *What-If* sweeps, **2D Pareto frontiers**, **Tornado sensitivity**, and deterministic **Monte-Carlo** campaigns (Uniform, Normal, Triangular, Log-Normal; Random & **Latin Hypercube Sampling (LHS)**; P5/P50/P95 quantiles, histograms, and requirement pass-rate statistics).
- **External Multiphysics Solver Bridges & Tabular Ingestion (`src/solvers/`)**: Pluggable adapters for **OpenModelica (`omc`)**, **MATLAB/Simulink**, **Wolfram/Mathematica**, and **HTTP/JSON** solvers, plus pure-Rust **CSV / Excel (`.xlsx`)** and sensor telemetry ingestion (`tabular.rs`).

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`; native `.fmu` C ABI and subprocess solver adapters automatically gated to native builds).
- Run unit tests:
  ```bash
  cargo test -p syssur-sim
  ```
