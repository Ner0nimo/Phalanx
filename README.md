# Phalanx

Phalanx is an original large-scale real-time strategy game and engine prototype written in Rust. The project has completed its M1 first playable vertical slice (exit criteria met 2026-12-18, see [RtsEngineDoc.md](RtsEngineDoc.md) §18): it has a deterministic CPU-authoritative simulation, a movement/combat vertical slice, replay and state-hash infrastructure, and an interactive graphical battle prototype.

The current graphical renderer is still an early presentation prototype. It uses wgpu/winit with a depth-tested 3D scene (ground, obstacles, team-colored unit boxes, perspective camera) and a temporal render-output contract (render-scale separation, motion vectors, camera jitter, history lifecycle); it is not yet the production 3D/PBR renderer. The next rendering steps are tracked in [#98](https://github.com/Ner0nimo/Phalanx/issues/98), [#96](https://github.com/Ner0nimo/Phalanx/issues/96), and [#99–#102](https://github.com/Ner0nimo/Phalanx/issues).

## Current capabilities

- Deterministic fixed-tick, CPU-authoritative simulation that runs without a window or graphics device.
- A* navigation on the Crossing map, basic local movement/avoidance, command ingress, combat, destruction, and autonomous opponent behavior.
- Canonical state hashing, in-memory snapshot/restore, and deterministic replay of the same-build scenario.
- Strategic region graph with deterministic capture/contest, typed ownership-transition events, derived front lines, and machine-readable region queries (M2 territory slice, ADR-0006 / #106).
- Graphical battle mode with basic unit selection, camera pan/zoom, Attack/AttackMove commands, command queue append/cancel, health bars, selection rings, and order markers.
- Windows/Linux CI for formatting, Clippy, tests, workspace builds, headless smoke, dependency audit, and secret scanning.

The larger operational RTS systems are being built in M2: territory capture is implemented (#106, ADR-0006); supply, economy, production, buildings, formations, fog of war, and skirmish AI remain planned (#107–#113). See [RtsEngineDoc.md](RtsEngineDoc.md) and the [open issues](https://github.com/Ner0nimo/Phalanx/issues).

## Requirements

- Stable Rust (the repository toolchain file selects the stable channel).
- Cargo, installed with the standard Rust toolchain.

CPU-only headless simulation does not require a graphics SDK, window system, or GPU. Graphical mode requires a working window system and a wgpu-compatible graphics adapter/backend.

## Build and test

From the repository root:

```sh
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

## Run headless

Run the deterministic CPU-only scenario:

```sh
cargo run -p phalanx_runtime -- --headless
cargo run -p phalanx_runtime -- --headless --ticks 2000 --seed 42
```

Headless execution never initializes wgpu or creates a window.

## Run the graphical battle

On a desktop with a working graphics adapter:

```sh
cargo run -p phalanx_runtime -- --graphical --battle
```

To enable the developer FPS/frametime overlay:

```sh
cargo run -p phalanx_runtime -- --graphical --battle --perf-overlay
```

Current controls:

- **WASD / arrow keys:** pan the camera.
- **Mouse wheel:** zoom.
- **Left click:** select the nearest friendly unit.
- **Left drag:** select friendly units in a rectangle.
- **Right click:** Attack a clicked enemy or AttackMove to the ground location.
- **Shift + right click:** append the order to the selected units' queues.
- **Delete / Backspace:** cancel selected units' active and queued commands.
- **Escape:** clear selection.

The current HUD is geometry-based and does not yet include a text renderer or full RTS interface. Camera rotation, edge-pan, control groups, additive selection, and strategic overlays are also future work.

## Run the offscreen rendering probe

```sh
cargo run -p phalanx_runtime -- --graphical --offscreen --battle --frames 60 --ticks 2000 --screenshot crossing.ppm
```

This exercises offscreen rendering and pixel verification when an adapter is available. On GPU-less machines, the runtime reports a structured no-adapter result while still running the headless battle path.

## Architecture and roadmap

- [RtsEngineDoc.md](RtsEngineDoc.md) — product, simulation, gameplay, rendering, and milestone architecture.
- [docs/vertical-slice-scenario.md](docs/vertical-slice-scenario.md) — deterministic Crossing battle specification and acceptance test.
- [docs/adr/](docs/adr/) — accepted architecture decisions and technical constraints.
- [docs/ISSUE_LABELS.md](docs/ISSUE_LABELS.md) — issue type, priority, area, and phase conventions.

M1 is complete. The immediate work is the M2 operational RTS systems — design-first (#14/#15 design contracts, then the #106–#113 implementation issues) — before scaling/content/product-readiness work in M3–M5. The now/next/later sequence is tracked in the pinned roadmap issue [#134](https://github.com/Ner0nimo/Phalanx/issues/134).
