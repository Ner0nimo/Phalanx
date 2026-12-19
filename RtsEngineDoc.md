# Phalanx — Large-Scale RTS Engine & Game Architecture

**Status:** Architecture baseline — living document  
**Repository:** https://github.com/Ner0nimo/Phalanx  
**Language:** Rust (stable)  
**Platforms:** Windows and Linux, native builds  
**Primary target:** A large-scale 3D real-time strategy game built around operational warfare, territorial control, logistics, production, and battles involving thousands of units.

This document is both a game-design direction and an engineering contract for human developers and coding agents. It distinguishes binding decisions from choices that require prototypes. Agents must not silently turn an open question into a permanent architectural commitment.

**Reading guide — stable contracts vs provisional design (issue #31):**

- **[Stable contract]** — binding, validated architecture: §3 invariants, the §6 simulation model and §6.1 phase schedule, the internal command-ingress contract in §12, replay/hash contracts in §13.2–§13.3, and the process gates in §15–§17. Accepted ADRs are ADR-0001…ADR-0004, ADR-0006, ADR-0009, and ADR-0010. Durable savegames and the external agent/editor protocol are not yet implemented.
- **[Provisional]** — subsystem design the M1 vertical slice has not yet validated. Each provisional section names the milestone/issue that will validate it. Do not treat these as implementation commitments.
- **[Deferred]** — explicitly out of scope for the current milestone; listed so it is not mistaken for planned work.
- §18 milestones are the implementation baseline. **M1's exit criteria passed on 2026-12-18 (see §18); M2 is the immediate baseline.**

---

## 1. Product vision

*[Provisional] game-design direction; validated by playtesting after the M1 slice, not by this document.*

Phalanx aims to become an original spiritual successor in the large-scale RTS space occupied by Ashes of the Singularity (2016). It should capture the appeal of commanding enormous battles across a broad strategic battlefield without reproducing Ashes' proprietary content, exact faction designs, unit roster, maps, UI, terminology, or balance. Phalanx must establish its own setting, factions, mechanics, visual identity, and economic model.

The target experience is not simply a conventional RTS with a high unit cap. The defining experience is commanding a war across a large battlefield:

- Multiple armies operate across a broad, readable strategic map.
- Players capture and hold strategically meaningful regions and infrastructure.
- Front lines emerge from territorial control, chokepoints, terrain, and force concentration.
- Supply, logistics, production capacity, and resource flow constrain what an army can sustain.
- Reinforcements travel from production areas to active fronts; losing routes and hubs has strategic consequences.
- Battles contain hundreds or thousands of participating units while remaining legible at strategic and tactical zoom levels.
- The player issues high-level orders and shapes the battle rather than micromanaging every individual unit.
- Scouting, intelligence, vision, and uncertainty matter.
- The game rewards operational planning: where to attack, what to defend, which routes to secure, when to reinforce, and where to create local superiority.

The setting is deliberately undecided. It may be science fiction, near-future, alternate history, or another setting that supports large mechanized formations and strategic warfare. The engine and data model must not depend on a specific lore or visual theme.

### 1.1 Design pillars

1. **Scale with legibility:** large battles must be understandable, not merely technically possible.
2. **Operational depth:** territory, supply, reinforcement, production, and positioning matter as much as direct combat.
3. **Meaningful geography:** terrain, routes, chokepoints, elevation, and infrastructure shape strategy.
4. **Command at multiple levels:** individual units, squads, formations, and armies have distinct use cases.
5. **Responsive control:** issuing a command should produce understandable feedback and predictable behavior.
6. **Emergent front lines:** the game should create recognizable areas of pressure, defense, breakthrough, and retreat.
7. **Reproducible simulation:** bugs and battles can be replayed exactly on supported deterministic builds.
8. **Agent-friendly development:** every subsystem has explicit contracts, tests, diagnostics, and machine-readable interfaces.

### 1.2 Non-goals for the first playable version

- No promise of 10,000 fully detailed, independently animated combatants on every minimum-spec machine.
- No seamless planetary-scale simulation until a vertical slice proves the need and feasibility.
- No mandatory online multiplayer in the first release milestone.
- No full rigid-body physics simulation for every unit.
- No user-facing scripting language before the data-driven gameplay model is stable.
- No procedural campaign, narrative system, or sophisticated diplomacy in the initial core.
- No requirement that every visual or simulation workload run on the GPU.

---

## 2. Product and gameplay model

*[Provisional] gameplay model; the M1 slice (docs/vertical-slice-scenario.md) validates only a small subset.*

### 2.1 Battlefield scale

The world is a large 3D battlefield represented at several levels of detail:

- **Strategic level:** regions, control points, resource sites, supply routes, bases, fronts, and army-level intent.
- **Operational level:** groups, formations, routes, staging areas, reinforcement flows, and local objectives.
- **Tactical level:** individual units, weapon ranges, line of sight, local movement, target selection, and immediate combat.

The same world state must support all three views. Strategic overlays are derived from authoritative world data and cached or aggregated where appropriate.

### 2.2 Territory and regions

The map should be partitionable into strategically meaningful regions. A region may contain terrain, resource sites, build sites, infrastructure, and one or more control objectives.

Region ownership/control is a gameplay concept, not merely a visual overlay. The architecture must support:

- Neutral, contested, friendly, and enemy control states.
- Capture or contest progress where required by game rules.
- Multiple capture or influence sources.
- Region adjacency and traversability.
- Strategic value and resource/infrastructure associations.
- Visibility and intelligence state per player.
- Region-level events for UI, AI, and strategic planning.

Do not assume every map is a simple rectangular grid of equally valuable capture points. The region graph is a logical strategic layer that can coexist with continuous world-space movement.

### 2.3 Logistics and supply

Logistics is a first-class gameplay system, not a late UI feature.

The architecture must be able to represent:

- Supply sources (bases, depots, factories, or setting-appropriate infrastructure).
- Supply consumers (units, formations, buildings, or regions).
- A transport/supply graph over roads, lanes, links, or traversable connections.
- Capacity, throughput, distance/cost, ownership, and disruption.
- Supply reachability and supply state.
- Local stockpiles or resource buffers if the design requires them.
- Reinforcement routes from production sites to armies/fronts.
- The effect of severed or contested routes.

The exact rules—binary, continuous, resource-specific, or abstracted supply—are open game-design decisions. The data model must not hard-code one interpretation prematurely.

Supply calculations should be deterministic and budgeted. Expensive network recomputation should be incremental or scheduled, not performed from scratch for every unit every tick. The system must expose debug views for graph connectivity, capacity, bottlenecks, and consumer supply state.

### 2.4 Armies, formations, squads, and units

An **army** is a player-facing and AI-facing operational grouping. A **formation** describes a movement/positioning arrangement. A **squad** is a tactical grouping. A **unit entity** is an individual simulation actor.

These concepts must not be conflated:

- Units remain individually represented where their individual state matters.
- Squads and formations provide group orders, slot assignment, cohesion, and movement intent.
- Armies aggregate operational objectives, composition, supply status, and strategic location.
- Membership may change during play; destroyed, detached, or reassigned units must not leave stale references.
- A unit may be temporarily unassigned or attached to a different group.
- Group commands must define how exceptions are handled (immobile, blocked, out of supply, under attack, unable to reach destination).

The first implementation may use simple formation patterns (line, column, loose, defensive) and basic group cohesion. The architecture should allow later specialized formations without rewriting unit ownership or command history.

### 2.5 Command philosophy

The player should primarily issue intent-based commands:

- Move / attack-move.
- Attack target.
- Defend / hold position.
- Patrol.
- Guard or escort.
- Capture / secure region or objective.
- Establish staging point.
- Retreat / withdraw.
- Resupply / return to supply source.
- Build / repair / reclaim, where supported.
- Rally and production destination.

Commands need explicit lifecycle states: accepted, active, suspended, completed, failed, or cancelled. Failure must be observable and explainable (blocked route, invalid target, insufficient resources, no supply path, etc.). Commands should not silently disappear.

Command queues and command replacement behavior must be consistent across single units, squads, formations, and armies. The UI must communicate whether a command applies to selected units individually or to a group-level controller.

---

## 3. Architecture invariants (binding)

*[Stable contract] — binding invariants, codified by ADR-0001/ADR-0002; change only via ADR.*

These invariants take precedence over convenience and local implementation preferences. Sections 3.1–3.5 are recorded as an accepted decision in [ADR-0001: Authoritative simulation and determinism contract](docs/adr/0001-authoritative-simulation.md).

### 3.1 Authoritative simulation is CPU-side

The CPU simulation owns all gameplay-authoritative state:

- Entity existence and identity.
- Unit and building positions/velocities used by gameplay.
- Health, damage, armor, status, and death.
- Orders, command queues, and group membership.
- Combat decisions and hit outcomes.
- Projectile gameplay state and collision/hit resolution.
- Economy, production, construction, and research.
- Territory/control state.
- Supply and logistics state.
- Player visibility/exploration state that affects gameplay decisions.
- AI decisions and deterministic random state.

GPU compute may accelerate derived or non-authoritative work, but it must not become the sole source of truth for gameplay outcomes in the initial architecture. GPU results that influence authoritative state must be validated or reconciled by the CPU, or remain disabled until a separate determinism design and cross-device validation prove them safe.

The initial implementation must remain fully playable in CPU-only headless mode.

### 3.2 Deterministic simulation contract

The simulation uses a fixed tick rate (initial proposal: 20 ticks/second; validate through gameplay and profiling). Rendering runs independently and interpolates between simulation snapshots.

Determinism requirements:

- No wall-clock reads inside authoritative systems.
- All gameplay randomness uses explicitly seeded deterministic RNG streams. RNG streams are explicitly registered (`RngStreams::register`/`declare`); the registry is finalized on the first tick, after which an unknown stream name is a structured error instead of a silently derived new stream, and snapshot restore is exact and transactional (issues #46/#47). The name-to-seed derivation algorithm is versioned (`SEED_DERIVATION_VERSION`) and recorded in replay compatibility metadata; replays reject a different derivation version.
- System execution order is explicit and versioned.
- Entity and command iteration order must be stable wherever order can affect outcomes.
- Parallel jobs must not introduce nondeterministic reductions, race-dependent writes, or order-dependent side effects.
- Floating-point/numeric behavior is governed by [ADR-0002](docs/adr/0002-determinism-and-numeric-model.md): authoritative math uses only exactly-defined IEEE-754 operations (no libm transcendentals, no fast-math/FTZ/FMA contraction — CI guards the manifests), NaN/infinities are invalid in authoritative state and rejected with structured errors at validation boundaries (`phalanx_core::numeric::require_finite_*`), `-0.0` and denormals are encoded bit-exactly (with an explicit normalize helper for sign-insensitive state), integers are exact with a defined round-half-away-from-zero division rule, and floats canonical-encode as IEEE-754 LE bits. The golden numeric vectors in `phalanx_core::numeric` must hash identically on the CI ubuntu and windows runners with the same stable toolchain; cross-compiler/cross-CPU bit identity is not claimed. If cross-platform lockstep is required later, use deterministic numeric strategies or prove chosen operations equivalent on supported targets. Fixed timestep alone is not determinism.
- Authoritative commands are applied at defined tick boundaries.
- All state-changing inputs are recorded in a command/event history.
- A canonical state hash can be produced for any tick.
- Replays identify simulation/build/schema versions and initial scenario data.

A same-build replay must reproduce identical canonical state hashes on the same supported platform/configuration. Cross-platform bit-identical lockstep is a separate acceptance target and must not be claimed until validated on Windows and Linux with the chosen math and compiler settings.

### 3.3 Headless means no graphics device required

The headless runtime must initialize and run the complete authoritative simulation without creating a window, initializing a graphics API, requiring a physical/software GPU, or loading renderer-only assets.

Headless mode is a first-class runtime configuration, not a test-only stub. It is used for CI, replays, AI simulation, scenario validation, fuzzing, and performance tests.

A separate optional headless-GPU mode may be introduced for GPU compute profiling, but it must not be confused with CPU-only headless simulation.

### 3.4 One authoritative representation per gameplay fact

Do not maintain multiple independently mutable copies of the same gameplay fact (for example, ECS position plus a separate authoritative SoA position array plus a GPU-owned position buffer).

Derived caches and upload buffers are allowed only when their source of truth is explicit, update/invalidation rules are documented, they can be rebuilt from authoritative state, and stale data cannot affect gameplay outcomes.

### 3.5 Rendering is a consumer of simulation snapshots

The renderer consumes immutable/interpolated snapshots and visual metadata. It must not mutate gameplay state. Render interpolation, animation, LOD, culling, particles, and visual prediction must never feed back into authoritative simulation.

### 3.6 No premature abstraction or backend lock-in

Choose the simplest architecture that preserves the invariants. Validate expensive or high-risk technology choices with small, measurable spikes before committing the entire engine to them.

---

## 4. Proposed Rust technology stack

*[Provisional] — spike-driven; ECS and renderer selections are initial (ADR-0003/ADR-0004), production commitment deferred to M3 validation (issue #32).*

The stack is a proposal, not a reason to force a library into a poor fit. Record decisions in ADRs.

- **Language/toolchain:** stable Rust; Cargo workspace.
- **Window/input:** winit.
- **Rendering/compute:** `phalanx_render` currently uses `wgpu 30.0.1` and `winit 0.30` (ADR-0004). Keep wgpu as the working renderer baseline; do not interpret the debug-geometry/battle prototype as proof of production visual quality or native vendor-effect interoperability. The production renderer must select a deliberate native backend profile (DX12/Vulkan on Windows; Vulkan on Linux where supported) instead of assuming every compiled wgpu backend is equivalent for vendor SDK integration. Do not replace wgpu with raw Vulkan/ash without the FSR interop and real-GPU evidence in ADR-0010.
- **Shaders:** WGSL for engine-owned wgpu passes, with shader compilation, reflection/validation, and cooked-shader caching in CI/build tooling. Native vendor effects may ship separately compiled/signed binaries; do not assume WGSL can replace their required native API integration.
- **ECS candidate:** bevy_ecs vs hecs benchmarked on representative workloads at 10k/50k/100k entities; hecs selected for the initial implementation spike — see [ADR-0003](docs/adr/0003-ecs-selection.md) for measurements and revisit criteria. Do not build a custom ECS before measurements justify it.
- **Math:** glam, subject to deterministic-simulation validation.
- **CPU parallelism:** rayon only for jobs whose writes and reductions preserve deterministic outcomes.
- **Serialization:** serde; versioned RON/JSON for editable definitions and maps, with a suitable binary format considered for runtime saves if profiling warrants it.
- **Assets:** gltf for model import; define an engine-owned cooked asset format and asset manifest.
- **Collision/query:** evaluate rapier3d for static geometry queries and selected dynamic interactions. Do not assume a general-purpose rigid-body solver is suitable for every mass unit.
- **Audio:** rodio is an initial candidate; validate spatial audio, streaming, and platform behavior before commitment.
- **Scripting:** defer language selection. Prefer data-driven definitions and Rust systems first. If scripts later affect authoritative simulation, deterministic execution, versioning, sandboxing, and resource budgets become mandatory.
- **Networking:** defer transport selection. quinn/QUIC is one possible transport, not a multiplayer architecture.

### 4.1 Required technology spikes

Before finalizing major choices, create isolated prototypes and record results:

1. Render and update 10,000 instanced units with camera movement and selection highlighting (API-level spike done headless in `benchmarks/graphics/` — see ADR-0004; headed GPU run is a recorded follow-up).
2. Run a representative compute workload with the candidate graphics API (WGSL compute validated in the wgpu spike; execution on real GPUs is a recorded follow-up — see ADR-0004).
3. Start CPU-only headless simulation on Windows and Linux.
4. Benchmark ECS iteration and representative systems at 10k, 50k, and 100k entities (done for the library comparison — see [ADR-0003](docs/adr/0003-ecs-selection.md) and `benchmarks/ecs/`; repeat with real gameplay systems at M3).
5. Run deterministic simulation tests with and without Rayon.
6. Benchmark navigation for mixed movement profiles and crowded chokepoints.
7. Validate asset import, animation, and hot-reload requirements.

8. Prove AMD FSR Upscaling 4.1.2 native integration with the selected wgpu backend on a supported Windows GPU, including zero-copy resource access, synchronization, SDK binary loading/redistribution constraints, and a real image-quality comparison. Do not assume that Vulkan API support implies a supported Linux FSR SDK runtime.
9. Validate the complete temporal-upscaler inputs and temporal stability in representative RTS scenes: HDR color, depth, motion vectors, jitter, moving/instanced/skinned units, camera pans, particles, transparency, camera cuts, and history invalidation.
10. Add real GPU timestamp queries and per-pass/per-resource telemetry; CPU encode/submit timing alone is not a GPU performance measurement.

Each spike must have a short report: hardware, OS, driver, backend/API, SDK/library versions, build profile, workload, measured results, image-quality observations, limitations, and recommendation.

---

## 5. Workspace and subsystem boundaries

*[Stable contract] for the workspace/crate layout (it exists and is CI-gated); crate contents evolve with milestones.*

Suggested Cargo workspace (names may evolve; boundaries should remain clear):

- phalanx_core: simulation clock, world state, entity identity, commands, events, deterministic RNG, state hashing, simulation schedule.
- phalanx_game: game rules and authoritative systems (combat, economy, production, territory, supply, research, unit definitions).
- phalanx_navigation: nav representation, global pathfinding, flow fields, local movement constraints, formation movement.
- phalanx_render: presentation only — wgpu backend, native window/surface and offscreen presenters, render graph/passes, materials, terrain/mesh rendering, temporal reconstruction/upscaling and presentation. It never owns authoritative state; `--headless` never touches it. Native vendor SDK interop, if required, stays behind a very small, audited backend boundary rather than leaking raw handles through the renderer API.
- phalanx_runtime: CLI entry point; `--headless` runs the deterministic simulation without any graphics initialization, `--graphical` presents wgpu frames (issues #61–#63, `--battle` renders the live simulation snapshot).
- phalanx_map: map schema, terrain data, region graph, map validation, import/export.
- phalanx_ai: strategic, operational, and tactical AI. AI submits ordinary commands through the same validated command interface as players.
- phalanx_gpu: optional GPU compute and upload/readback utilities; never owns authoritative gameplay state.
- phalanx_assets: asset registry, import/cook pipeline, manifests, runtime loading.
- phalanx_audio: audio playback and spatial audio.
- phalanx_editor: map/scenario editor, inspection, visualization, agent API.
- phalanx_runtime: executable, application lifecycle, mode selection, packaging.
- phalanx_replay: replay recording, playback, comparison, diagnostics.
- tools/: offline asset/map tools and validation utilities.

Dependency direction should be one-way: core types and simulation contracts must not depend on renderer, editor, windowing, or GPU crates. Headless builds must not pull in platform graphics initialization through accidental dependencies.

---

## 6. Simulation model

*[Stable contract] — implemented and replay-covered in phalanx_core (see §6.1–§6.4 notes); gameplay-specific definitions land with the slice.*

### 6.1 Tick schedule

The authoritative tick schedule must be explicit, documented, and tested. Initial candidate order:

1. Ingest validated commands assigned to this tick.
2. Apply command changes and resolve command lifecycle transitions.
3. Update strategic/group intent and formation targets.
4. Update economy, resource extraction, and supply production.
5. Update construction, production, and research progress.
6. Update navigation requests and scheduled path/flow-field work.
7. Compute unit movement intent and local constraints.
8. Resolve authoritative movement and collision constraints.
9. Acquire/validate targets and resolve combat decisions.
10. Advance authoritative projectiles and resolve impacts.
11. Apply damage, deaths, capture progress, and destruction effects.
12. Update territory, supply connectivity, and visibility as scheduled.
13. Emit deterministic gameplay events and update derived caches.
14. Validate critical invariants in debug/test builds.
15. Produce canonical state hash and replay checkpoint as configured.

This order is a starting contract, not a claim that every subsystem must run every tick. Systems may have explicit update frequencies or budgets, but their schedule and phase must be deterministic. Changes to ordering require an ADR or explicit simulation-version change because they can alter replay results and game balance. The schedule is implemented as `Phase::SCHEDULE`, executed by `SimulationRunner` in `phalanx_core::simulation` (`crates/phalanx_core/src/simulation.rs`); the contract is recorded in [ADR-0001](docs/adr/0001-authoritative-simulation.md) and [ADR-0009](docs/adr/0009-phase-schedule-cadence-and-access.md). Phase boundaries that are true ordering invariants are justified by real system dependencies (commands before gameplay updates; movement before combat targeting; events before invariants before the state hash — see ADR-0009 §1). Systems may declare a deterministic multi-tick **cadence** (`SimulationSystem::cadence`, runs when `tick % cadence == 0`, default 1; zero rejected at registration); cadence gates `run` only — command validation is a per-command contract on every tick — and cadence is part of the system manifest, i.e. replay compatibility data. Changing the schedule, ordering keys, or cadences requires an ADR and is a versioned transition (manifest digest comparison + schema-version boundary rejection).

**System-state ownership.** The preferred model is stateless systems: all authoritative mutable state lives in the `Simulation`, which is what canonical checkpoints and snapshots cover. A system that keeps mutable state in itself must treat it as authoritative — it must be written by `SimulationSystem::write_canonical_state` and restored by `restore_canonical_state`, together with any behavior-relevant configuration. Every registered system has a stable unique `SystemId`; the per-tick checkpoint digest at phase 15 covers the simulation plus each system's canonical state keyed by that ID, and `SimulationRunner::snapshot`/`restore_snapshot` encode and restore the full authoritative state (simulation, encoding/schema versions, and per-system state) using the versioned canonical encoding (§13.3). State missing from the canonical encoding is untracked: it cannot be checkpointed or restored, and behavior depending on it diverges after a restore. Rebuildable caches are the only exception: they must be rebuilt from authoritative state, stay out of the canonical encoding, and never affect an outcome before being validated against authoritative state.

**Registration freeze and system manifest.** Each system declares an explicit ordering key that is unique within its phase, so the `(phase, order)` pair fully determines execution order and registration order can never affect it. Duplicate system IDs and duplicate per-phase ordering keys are rejected with structured errors. The registry has a one-way lifecycle — configure, then `finalize_registry`, then execute — and registration after finalization or after the first tick is rejected, so a run's behavior cannot change mid-run without a versioned transition. The finalized registry is captured as a `SystemManifest` whose canonical digest is recorded in replay metadata; replays reject recordings whose required manifest is incompatible (§13.2).

**Tick context and structured system outputs (issue #37).** Every system hook (`SimulationSystem::run`, `SimulationSystem::validate_command`) receives one authoritative `TickContext` — the current tick plus the configured tick rate and the exactly-rounded seconds-per-tick — built from the simulation's canonical `SimulationConfig`, so no system can capture a duplicated or untracked copy of time/configuration. Gameplay-affecting configuration is versioned (`SIMULATION_CONFIG_VERSION`), part of the canonical simulation state and checkpoint digests, and recorded in replay compatibility data (rejected on mismatch, §13.2). Hooks return a structured `SystemOutput` (typed events plus internal intents) or a structured `SystemError` instead of `()`: the runner applies outputs deterministically right after each hook — events land in the canonical, bounded system-event transcript of the `Simulation` (so event ordering is checkpointed like any other state), and intents go through the standard command ingress with an explicit target tick and ascending command-ID ordering at application, never through a bespoke mutation path. Failure semantics are defined, not implicit: a non-fatal `SystemError::Event` is recorded as a canonical `Failure` transcript entry and the tick continues; a `SystemError::Fatal` terminates the run deterministically — recorded canonically (transcript + termination record, so snapshots and replays reproduce it), the terminating tick's checkpoint digest is still recorded, `step_tick` returns `StepError::Terminated`, and further ticks are refused. An intent rejected by ingress terminates the run with `SYSTEM_ERROR_INTENT_REJECTED` rather than being silently dropped. Panics are never the normal error path.

### 6.2 Entity identity and lifecycle

Use stable logical entity identifiers suitable for commands, replays, saves, and agent APIs. Do not expose transient ECS archetype locations or raw memory indices as persistent identifiers.

Entity lifecycle must define creation and destruction tick, generation/reuse behavior, ownership/team, group membership changes, reference invalidation, death/destruction events, and save/load identity restoration.

Persistent references must be validated; stale references must return explicit errors rather than accidentally resolving to a newly created entity. Stable IDs are implemented as `EntityId` (slot index + generation) with `EntityAllocator` in `phalanx_core::entity` (`crates/phalanx_core/src/entity.rs`), which bumps the generation on release so stale IDs never resolve to reused slots. If a slot's generation reaches `u64::MAX`, release cannot bump it further: the slot is marked dead and permanently retired (never returned to the free list) with a structured `EntityError::GenerationExhausted`, so generation wrap-around can never resurrect a stale ID (issue #44). The allocator has a validated, atomic snapshot/restore API (issue #45): `snapshot()` captures slot generations, alive flags, free-list stack order, and live count — everything that affects future allocation — and `restore()` validates slot/free-list consistency and generation sanity (a dead slot outside the free list must be a retired slot at generation `u64::MAX`), rejecting malformed input without changing the allocator.

### 6.3 Data definitions vs runtime state

Static definitions and mutable instances are separate concepts.

UnitDefinition:
- Stable definition ID and schema version.
- Movement profile and physical footprint.
- Health/armor and combat capabilities.
- Vision/sensor properties.
- Weapon definitions.
- Resource/production costs.
- Supply demand or logistics tags.
- Allowed orders and role tags.
- Asset references.

UnitState:
- Stable entity ID and owner.
- Current transform and velocity.
- Health/status.
- Current order and queued orders.
- Target and cooldown state.
- Group/formation membership.
- Supply state where applicable.
- Runtime-specific counters.

Buildings, weapons, upgrades, technologies, and map objects follow the same separation. Balance data must not be scattered as magic constants across systems.

### 6.4 Events

Gameplay systems may emit typed events for UI, audio, AI observation, telemetry, and replay diagnostics. Events must have deterministic ordering and stable identifiers where they are part of replay semantics.

Events emitted by systems leave the hook only through the structured `SystemOutput` (issue #37, §6.1): the runner records them, in emission order with tick and emitting-system attribution, in the canonical system-event transcript of the `Simulation` (`Simulation::events`, bounded window with a preserved total count), so checkpoint digests, snapshots, and replays all observe the exact event ordering. System failures are recorded in the same transcript as `Failure` entries.

Do not use an untyped global event bus as a substitute for clear ownership or direct system contracts. Distinguish authoritative state transitions from presentation notifications.

---

## 7. Navigation, movement, and formations

*[Provisional] — the M1 A* and local-movement prototype is implemented (issue #12, PR #59). Formation/group movement is M2 work (#110); shared flow fields and hierarchical pathfinding are M3 scale work (#114, #115).*

Navigation is a core differentiator and must be designed as three cooperating layers.

**Prototype status (issue #12):** `phalanx_navigation` implements the first CPU-only prototype: a 1 m `NavGrid` over static maps (obstacles inflated by the unit radius), deterministic A* route queries with explicit unreachable/blocked outcomes, a budgeted per-tick path-request queue, move orders with observable completed/failed status, route following with separation that never lets a unit cross an obstacle or another unit (movement is clamped against occupied cells; recomputed routes dynamically avoid congested cells), and machine-readable diagnostics (`NavDiagnostics`, canonical-encoded). The `MovementSystem` runs in `Phase::ResolveMovement` with its state in the canonical checkpoint digest, so movement is covered by replays and snapshots. Baseline benchmark: `benchmarks/navigation` (1k/10k units). Not yet implemented: shared flow fields (#114), hierarchical pathfinding (#115), GPU avoidance, formation/group movement (#110), and broader movement-profile validation.

### 7.1 Global navigation

Responsible for route selection across the map:

- A* or another suitable algorithm for individual/low-count requests.
- Shared flow fields for many units with compatible movement profiles and destinations.
- Hierarchical pathfinding or region/portal graphs for large maps.
- Movement-profile-specific traversability and costs.
- Dynamic cost modifiers for threat, terrain, ownership, supply, and tactical constraints.
- Path request prioritization, deduplication, cancellation, and bounded per-tick budgets.
- Explicit outcomes for unreachable, blocked, stale, or invalid destinations.

A single global nav grid is not sufficient for every unit type. Movement profiles define what terrain and obstacles a unit can traverse and what costs apply.

### 7.2 Local movement

Responsible for following a route and handling nearby units/obstacles:

- Separation and collision avoidance.
- Static obstacle handling.
- Dynamic obstacle handling.
- Narrow passage and chokepoint behavior.
- Deadlock detection and recovery.
- Stable tie-breaking when multiple units compete for space.
- Movement constraints for large footprints and different speeds.

RVO/ORCA-style algorithms are candidates, not a complete solution. Benchmark and validate them under dense formations and bottlenecks. GPU acceleration is optional and non-authoritative in the initial design.

### 7.3 Formation movement

*[Deferred to M2] — not validated by the M1 slice.*

Formation movement must not be reduced to sending every member to the same point.

Required concepts:

- Formation template and slot layout.
- Destination assignment and slot reassignment.
- Group heading and speed.
- Cohesion/separation constraints.
- Formation compression/expansion in narrow terrain.
- Arrival behavior and regrouping.
- Handling of slow, damaged, blocked, or detached members.
- Group-level route planning with member-level local movement.
- Explicit fallback when the requested formation cannot be maintained.

Initial templates: line, column, wedge, loose/dispersed, and defensive posture. Names and exact shapes are game-design choices.

### 7.4 Movement profiles

Use a data-driven profile model rather than hard-coded unit classes. Initial examples may include ground, hover, naval, and air, but only implement profiles required by the chosen game setting.

A movement profile describes traversability, footprint, speed constraints, terrain costs, obstacle interaction, altitude/depth rules if relevant, and navigation layer. Mixed-profile groups need a documented policy: split routes, use compatible subgroups, or reject unsupported mixed orders.

### 7.5 Navigation diagnostics

Provide editor overlays and machine-readable queries for nav cells/regions and movement costs, blocked/traversable areas, path and flow-field visualization, formation slots and group centroid, local avoidance vectors, stuck/deadlock state, path request queue/budget, and route failure reasons.

---

## 8. Territory, supply, and operational warfare

*[Provisional] — M1 is complete (2026-12-18); the minimal M2 rules are defined in [ADR-0006](docs/adr/0006-territory-and-supply-model.md) (accepted 2026-12-18) and implemented by #106/#107; validated by the M2 exit criteria.*

### 8.1 Region graph

Maps may define a region graph independently of the movement grid. Nodes represent strategic areas or objectives; edges represent strategic adjacency, routes, or connections. The graph supports AI planning, front-line analysis, control propagation, and logistics.

The region graph must not be treated as a substitute for actual pathfinding. Strategic adjacency does not guarantee a unit can physically traverse the terrain.

The minimal M2 region-graph schema (circle regions, versioned static map content, adjacency edges with a supply-route flag) and capture rule (timed progress without decay) are defined in [ADR-0006](docs/adr/0006-territory-and-supply-model.md) §1–§2.

*Implemented in #106:* `phalanx_game::territory` provides the `RegionGraph` static content (stable `RegionId`s, circle regions, supply-route edges) with boundary validation (`RegionGraphError`, structured rejections) and authoring-order-independent canonical digests; the Crossing scenario carries a three-region graph (`crossing_region_graph`). Capture progress runs in `ApplyDamageAndDeath` and control transitions in `UpdateTerritorySupplyVisibility` (ADR-0006 §5), emitting typed `RegionCaptured` events; territory state is canonical (schema version 8) and replay/snapshot-identical.

### 8.2 Control and front lines

A front line is derived from friendly/enemy influence, controlled regions, forces, and traversable connections. It may be approximated for UI and AI; authoritative facts remain region control, unit positions, ownership, and visibility.

Expose front-line analysis as a derived system. Do not store a manually editable polyline as the source of truth.

*Implemented in #106:* `BattleWorld::front_edges()` derives front edges on demand (endpoints controlled by different teams, or a contested endpoint); `region_state` / `region_neighbors` are machine-readable queries and render snapshots expose region control (`RenderSnapshot::regions`). Supply connectivity and reinforcement gating remain #107.

### 8.3 Supply network

Represent supply infrastructure and routes as a graph or graph-like network with explicit capacity and cost. The initial gameplay model may simplify calculations, but must support source-to-consumer reachability, capacity bottlenecks, ownership and contest/disruption, route cost and distance, supply status and reason codes, scheduled recomputation and incremental updates, visualization and AI queries.

Supply must have a defined gameplay effect before being enabled: for example, reinforcement availability, production throughput, unit effectiveness, or resource delivery. Avoid adding a purely decorative supply overlay.

The minimal M2 supply rule (binary reachability over controlled route edges + bottleneck capacity, with reinforcement-delivery gating as the gameplay effect) is defined in [ADR-0006](docs/adr/0006-territory-and-supply-model.md) §4.

### 8.4 Reinforcement and production flow

Production queues should specify rally destinations, staging points, or army assignments. Newly produced units should have a clear path from production to the intended operational area.

The system should eventually support reinforcement priorities and transport capacity. Do not build a complex transport simulation before the core production-to-front loop is playable.

---

## 9. Core gameplay systems

*[Provisional] — the combat loop prototype exists (issue #13, PR #60); economy/production/buildings/fog/AI (§9.2–§9.6) are validated by M2+ playtests.*

Implement in phases; this list describes the intended system surface, not the first milestone.

### 9.1 Player and command systems

- Selection: click, box, multi-select, control groups, filters, and strategic group selection.
- Orders: move, attack-move, attack, defend, patrol, guard, capture, retreat, build, repair, resupply, and rally as supported.
- Command queue: replace, append, insert, cancel, and group-level order semantics.
- Context orders based on target type and modifiers.
- Feedback for accepted, active, completed, failed, and cancelled commands.
- Command history suitable for replay and debugging.

**Player interaction status (M1, issues #90–#95):** the graphical prototype supports left-click selection, drag-box selection, Escape to clear selection, right-click Attack/AttackMove orders, Shift+right-click queue append, and Delete/Backspace cancellation. The camera supports WASD/arrow-key pan and mouse-wheel zoom. The HUD draws health bars, selection rings, order lines, and a drag outline. This is a basic playable input path, not the complete §9.1 interaction design: additive selection, control groups, selection filters, group commands, and richer command lifecycle feedback remain open (#105, #123).

- Resource sources and extraction.
- Resource stockpiles and/or income flow.
- Construction costs and progress.
- Production queues and rally points.
- Unit/building caps where required.
- Region- or infrastructure-based resource bonuses where required.
- Explicit resource transaction rules and deterministic rounding.

Avoid floating-point currency if exact accounting matters; choose fixed-point or integer resource units and document rounding.

### 9.3 Building and infrastructure

- Placement validation, footprint, terrain constraints, and ownership rules.
- Construction sites and progress.
- Power/supply/logistics infrastructure only if required by the selected design.
- Production, repair, upgrade, and demolition.
- Placement preview and clear rejection reasons.

### 9.4 Combat

- Weapon definitions, range, cooldown, target filters, damage types, armor, and area effects.
- Target acquisition and target persistence rules.
- Line of sight and visibility interaction.
- Authoritative hit resolution.
- CPU-authoritative projectile state and impact resolution in the initial design.
- Damage application, destruction, wrecks/corpses, and cleanup.
- Combat events for UI/audio/replay.
- Deterministic tie-breaking for target selection and simultaneous effects.

**Prototype status (issue #13):** `phalanx_game` implements the first CPU-authoritative combat loop on top of `phalanx_core` and `phalanx_navigation` (`docs/vertical-slice-scenario.md` §3–§8): typed unit/weapon definition data with a roster content digest (currently constructed in Rust rather than loaded from external authoring files; versioned external gameplay catalogs are tracked in #122), typed deterministic battle events (`DamageDealt`/`UnitDestroyed`/`MatchOver`/`CommandFailed`), and `BattleWorld` — the movement layer plus per-unit combat state, commands, events, and match outcome, all canonical state covered by checkpoint digests, snapshots, and replays (issues #34/#49). Three systems share the world: `battle-commands` (`Phase::ApplyCommands`), `battle-movement` (`Phase::ResolveMovement`), `battle-combat` (`Phase::ResolveCombat`, owns the canonical state hooks). Combat rules: nearest-enemy acquisition within sight range for units with an Attack/AttackMove command, lowest-`EntityId` tie-break; hold-and-fire within weapon range; `damage = max(1, weapon.damage - armor)`; cooldown restart per shot; simultaneous fire applied in ascending `EntityId` order; destruction emits `UnitDestroyed`, releases the entity, and clears stale references; `MatchOver` at the first tick a team has zero living units. The scripted "Crossing assault" acceptance scenario runs end-to-end in `crates/phalanx_game/tests/crossing_assault.rs` (Team A wins within 2000 ticks, rule-derived first-contact tick, hash-identical replay, altered-command divergence at tick 1, snapshot/restore continuity). With the autonomous stance (`BattleWorld::set_autonomous(true)`, issue #64 — canonical state), units without any command acquire, approach, and engage on their own, so a battle runs to `MatchOver` with zero submitted commands (`crates/phalanx_game/tests/autonomous_battle.rs`). Not yet implemented: CPU-authoritative projectile lifecycle and area-effect resolution (#113), energy/kinetic damage, shields, and shield-boundary splash (#23), line of sight, and wrecks. The autonomous stance in #64 is a local tactical behavior, not the strategic/operational skirmish AI planned in #111.

*[Not implemented] — the M1 Crossing scenario intentionally uses full visibility. Authoritative per-player visibility, scouting, and fog rendering are tracked in #112.*

### 9.5 Fog of war and intelligence

Per-player states: unseen, explored, and currently visible. Separate visual rendering from authoritative visibility state.

The model should eventually distinguish detection/sensor capabilities if the game design needs them (for example, visual, radar, sonar, stealth, or electronic detection). Do not assume one circular vision radius is sufficient for all units and terrain.

Visibility updates may be scheduled and spatially accelerated, but gameplay decisions must use authoritative CPU state. GPU rendering of visibility textures is permitted as a derived visualization.

### 9.6 AI

*[Deferred to M2] — the current autonomous battle only supplies tactical target acquisition/engagement. Strategic and operational skirmish AI using the same validated public command interface is tracked in #111.*

Use a hierarchy:

- Strategic AI: economy priorities, expansion, region value, production planning, and overall objectives.
- Operational AI: army assignment, fronts, reinforcement, supply routes, and attack/defense plans.
- Tactical AI: local target selection, positioning, retreat, and engagement behavior.

AI must issue the same validated commands as a player and observe the same permitted information. It must not read hidden enemy state. AI decisions use deterministic RNG and scheduled decision points. Start with a small number of understandable strategic states and measurable behavior, not a large opaque behavior framework.

---

## 10. World, maps, and terrain

*[Provisional] — Crossing is a hard-coded scenario fixture with canonical content-digest validation (#52), not a general authored-map pipeline. Versioned map/terrain loading and validation are tracked in #118; safe authoring/editor operations are tracked in #119.*

### 10.1 Terrain representation

The initial terrain proposal is heightfield-based terrain with support for additional static geometry and explicit navigation layers. A heightmap alone cannot represent caves, overhangs, tunnels, or multiple walkable surfaces at the same horizontal coordinate.

If multi-level traversal is required, represent it explicitly through layers, portals, meshes, or another validated structure. Do not imply that a simple heightmap provides general 3D navigation.

### 10.2 Map contents

A map may contain terrain and material data, static geometry and collision data, region graph and strategic objectives, resource sites, build sites and infrastructure, spawn locations and player start data, navigation profile metadata, environmental and visual settings, and scenario rules/initial conditions.

Map loading is staged: parse, validate schema, validate references and constraints, build runtime data, then activate. A failed load must not leave a partially replaced active world.

### 10.3 Map versioning and validation

Map formats require schema versions and migration policy. Validation reports must identify path, field, and reason. The editor and command API must be able to run validation without starting a match.

---

## 11. Rendering and strategic readability

*[Provisional] — the current wgpu path proves presentation and a debug battle, not a finished 3D renderer; see ADR-0004 and ADR-0010. FSR/native-effect integration and visual-quality validation remain open.*

### 11.1 Rendering goals

- Large-scale instanced rendering and efficient batching.
- Chunked terrain rendering and material blending.
- LOD for meshes, animation, effects, and UI markers.
- Frustum and occlusion culling where beneficial.
- Selection rings, health/status indicators, order markers, and group/formation visualization.
- Strategic overlays for regions, ownership, supply, front lines, threat, and objectives.
- Fog-of-war visualization.
- Camera controls: pan, rotate, zoom, edge pan, keyboard movement, jump to event, and optional camera bookmarks.

### 11.2 Strategic zoom

At far zoom levels, do not attempt to render every unit as a full detailed model. Use aggregated representations: army/group markers and strength/composition summaries, region ownership and contest indicators, supply routes and bottlenecks, front-line and objective overlays, reinforcement flows, and alerts.

At medium zoom, show formations and unit classes. At close zoom, show individual units and tactical detail. Thresholds and representations must be tuned for readability and tested with real battles.

The strategic representation is a view over actual simulation state, not a separate simplified game state.

### 11.3 Visual effects and animation

Particles, explosions, decals, animation interpolation, skeletal animation, and GPU skinning are presentation systems. They may be approximated or dropped under load without changing gameplay outcomes.

Animation LOD must be considered for mass battles. glTF import alone does not provide a complete animation runtime; define skeleton, clip, blending, retargeting (if needed), and asset validation requirements before building a large content pipeline.

### 11.4 Renderer fallback

*[Provisional] — depends on the headed-GPU validation path (issues #33, #61–#64).*

Rendering must be optional for headless simulation. Renderer initialization failures must not be silently converted into a partially working graphical mode. The application layer reports the failure and selects a documented fallback only when requested.

**Graphical runtime (issue #61, implemented):** `phalanx_runtime --graphical` opens a native `winit` window and presents continuously rendered wgpu frames (configurable clear color via `--clear RRGGBB`), with surface configuration from advertised capabilities, resize reconfiguration, and Lost/Outdated/Timeout/Occluded handling; adapter name/backend/driver/OS/build are logged at startup. `--graphical --offscreen` renders frames to an offscreen texture and verifies the readback pixels, so the full encode/submit/readback path is CI-verifiable without a display; on GPU-less machines it exits 0 with a structured no-adapter result. `--headless` is unchanged and never initializes graphics. The presentation path lives in `phalanx_render` and never touches authoritative simulation state.

**Debug geometry (issue #62, implemented):** `phalanx_render::geometry` provides a real wgpu render pipeline with WGSL vertex+fragment shaders, a `Vertex { position: vec2, color: vec4 }` format, and `DebugShape::{Triangle, Rect}` drawn in one draw call per frame (multiple differently-colored objects), over a configurable background. `OrthoProjection` maps the 200x200 m battlefield (x right, z down) to clip space and is recomputed per frame from the view aspect, so geometry stays correctly positioned on resize. Offscreen verification renders the demo shapes and checks the readback contains the background plus every shape color — GPU-generated pixels only, no CPU framebuffer blitting.

**Simulation-to-render snapshot (issue #63, implemented):** the renderer never reads simulation internals directly. `phalanx_game::extract_snapshot(&BattleWorld, &Map, tick) -> RenderSnapshot` (`phalanx_render::snapshot`) is a read-only extraction of live entities (position from the movement world, team, radius) plus static map obstacles; destroyed entities are absent by construction, and the extraction is verified not to mutate authoritative state (canonical digest before/after). `RenderSnapshot::shapes()` converts to debug geometry: gray obstacle rects plus one team-colored rect per unit (team 1 blue, team 2 red). The runtime's `--graphical --battle` mode draws every frame from the extracted snapshot via the generalized `run_windowed_with(title, frame_callback)`.

**First autonomous battle in graphical mode (issue #64, implemented):** `BattleWorld::set_autonomous(true)` enables the autonomous stance (canonical state): units without any command acquire the nearest enemy in sight, navigate toward it when outside weapon range, and hold-and-fire in range — so the battle proceeds with zero per-unit commands. `--graphical --battle` spawns both teams 20 m apart on the Crossing map (`AUTONOMOUS_PAD_A/B`) and runs the real `SimulationRunner` to `MatchOver` (default `--ticks` 2000, `--seed` reproducible): windowed advances the sim at its fixed 20 Hz wall-clock rate per rendered frame (render and simulation rates are independent) and presents until closed; `--graphical --offscreen --battle` renders `frames` frames spread across the run and verifies the final readback — background, obstacle gray, winner team color present, loser team color absent (all its units destroyed) — and `--screenshot PATH` writes the final frame as a PPM (`phalanx_render::write_ppm`). On GPU-less machines the offscreen path still runs the actual simulation to its terminal state and exits 0 with the structured probe result, so CI verifies the battle end-to-end without a GPU; real-GPU runs additionally verify pixels. Battle completion is logged as `MATCH winner=<team> tick=<n>`.

**In-game FPS/frametime overlay (issue #88, implemented):** `phalanx_render::perf` is an independent presentation-side collector: `FrameTimer` marks the per-frame stages with explicit measurement boundaries — `simulation` (wall-clock `SimulationRunner` advance, with `simulation_steps` so an idle frame at the fixed 20 Hz rate reads `sim_ms=0, sim_steps=0`, not "free"), `snapshot` (`extract_snapshot`), `graphics_cpu` (CPU-side wgpu encode/submit only; presentation is asynchronous and true on-GPU time would need timestamp queries, deferred), and `total` measured independently from frame start to end, never summed from stages. `FrameProfiler` aggregates a fixed-size sliding window (default 120 frames, no per-frame allocation or formatting) into `PerfStats` (avg FPS, worst frametime, per-stage averages). `--graphical --battle --perf-overlay` draws bar-based stage timings via the debug-geometry pipeline (a strip above the map; numeric values are stdout-only since there is no text renderer) and prints a structured line every 20 frames: `PERF frame=<n> fps=<avg> worst_ms=<x> total_ms=<x> sim_ms=<x> snapshot_ms=<x> graphics_cpu_ms=<x> sim_steps=<n>`. Works windowed and offscreen; the GPU-less offscreen probe still runs the sim and collector and emits the `PERF` lines (`graphics_cpu_ms=0`, nothing rendered), so CI verifies it without a GPU — collection is separated from rendering, pixel verification only when an adapter exists. Measurement is wall-clock only and never feeds back into simulation state: the `--headless` digest is unchanged with the overlay enabled.

**Minimal depth-tested 3D presentation (issue #104, implemented):** `--graphical --battle` renders the Crossing battle as a real 3D scene, not flat screen-space rectangles: the ground plane, static obstacles, and live units are drawn as colored boxes (team-colored units) in `phalanx_render::scene3d` through a dedicated wgpu render pipeline with a `Depth32Float` depth buffer. The depth convention is fixed now so the later temporal contract (#97, ADR-0010) builds on it: wgpu clip convention, NDC z in `[0, 1]` with 0 at the near plane and 1 at the far plane, `CompareFunction::Less` wins — not inverted, not infinite. Lighting is a minimal hemisphere term (ambient + zenith by `normal.y`), sufficient to distinguish teams, terrain, and obstacles. The scene uses a perspective camera derived from the existing pan/zoom state (plus Q/E yaw), and mouse picking unprojects through the same view-projection onto the ground plane (`Camera3D::screen_to_ground`), so camera movement and resize preserve correct world-space picking. All geometry is rebuilt per frame from the immutable render snapshot; the 2D HUD (health bars, selection rings, order markers, drag box) and the perf strip render in the same pass as depth-always overlays on top of the 3D scene. Offscreen verification renders the battle to its terminal state and checks the final frame's color readback (clear + lit scene colors only) and depth readback (geometry present; depth discriminates unit/obstacle tops from the ground plane) on GPU machines; GPU-less runners still run the simulation to `MatchOver` and report the structured no-adapter probe. The `--headless` canonical digest is unchanged by the renderer (verified identical to the pre-#104 build). The temporal render-output contract (motion vectors, camera jitter, exposure, history lifecycle) landed in #97; see §11.6.

### 11.5 Product visual-quality baseline

The shipping goal is a polished 3D RTS with high visual quality at tactical zoom, clear strategic readability at large zoom, and a credible performance profile in large battles. The minimal 3D presentation (#104) and the colored debug geometry are development visualizations only; they are not the target art/rendering quality.

The first production-quality rendering slice must demonstrate, in the Crossing reference battle and at wide, medium, and close camera distances:

- A linear-HDR scene-color pipeline with explicit exposure and tone mapping in the renderer (#98). Display/output color-space selection, SDR encoding, HDR-capable display presentation, and user-facing display controls are handled separately by #101.
- A coherent physically based material model for units, buildings, terrain, and props (base color, normal, roughness/metalness or the selected equivalent), with texture filtering, mip generation, anisotropy, and GPU-friendly texture formats.
- Directional sunlight, ambient/skylight contribution, stable shadowing (including cascades or an equivalent RTS-appropriate solution), atmospheric depth/fog, and readable terrain/material blending.
- Real mesh rendering with instancing/batching, mesh and material LOD, frustum/occlusion culling where useful, and a representation transition from aggregated armies to individual units.
- A defined model/animation path for skeletal units, animation LOD, particles, decals, explosions, water/foliage where present, and visual effects that remain presentation-only; runtime animation/VFX implementation is tracked in #124.
- High-contrast, legible selection, health, command, ownership, and objective feedback across zoom levels without obscuring the battlefield.

The implementation should use an engine-owned cooked asset pipeline rather than loading authoring files directly at runtime. glTF 2.0 is the initial interchange candidate, not the runtime format. Import/cook steps must validate mesh/material/texture/skeleton data, generate mipmaps and required LODs, compress textures for the target GPU formats, and emit a versioned content manifest. The exact material model, lighting approach, and quality tiers must be measured against real content and hardware before they are frozen.

A visual acceptance scene must include dense unit formations, fast camera panning, mixed materials, shadows, transparent/alpha-tested effects, particles, and long sight lines. Review both still-image quality and motion/temporal stability; a screenshot-only test is insufficient.

### 11.6 Temporal upscaling, frame generation, and presentation

**Temporal render-output contract (issue #97, implemented — `phalanx_render::temporal`):** the conventions below are fixed as data (constants/enums) in `phalanx_render::temporal` and change only through an ADR-0010 update. Scene color is linear-light Rec.709/sRGB primaries with no transfer encoding, stored in `Rgba8Unorm` at render resolution (an HDR scene-color target is #98). Depth follows the #104 convention: wgpu NDC z in `[0, 1]`, 0 near / 1 far, less-is-closer, non-inverted, in `Depth32Float`. Motion vectors are `Rgba16Float` storing the UV-space delta `uv_current - uv_previous` per frame (+x right, +y down in texture v): `uv_current` projects the vertex with the current jittered view-projection, `uv_previous` projects the vertex's previous-frame world position (per-entity, tracked by `FrameRenderer::prev_positions` and invalidated with the history on discontinuities) with the previous jittered view-projection, so camera motion, object motion, and the jitter delta are all included. Camera jitter is a sub-pixel Halton(2,3) NDC offset (at most half a pixel) applied as a clip-space translation, and the exact offset used for each frame is reported via `FrameRenderer::last_jitter()`. Exposure is a per-frame linear uniform in the frame uniform block. Temporal history (`TemporalHistory`) tracks warm-up and is reset on `Discontinuity::{CameraCut, ResolutionChange, MapLoad, FrameSkip}` so stale history never ghosts across discontinuities. Render resolution is separate from output resolution via `--render-scale` in `[0.25, 1.0]` (default 1.0): a scene pass renders into scene-color + motion + depth attachments at render resolution, then a present pass at output resolution upscales the scene color with the bilinear fallback and draws the screen-space HUD at output resolution. Upscaler selection is capability-based (`UpscalerContract`; `available_upscalers()` returns the bilinear fallback on headless/GPU-less machines, so no upscaler is ever a startup dependency). Offscreen battle verification additionally reads back color, depth, and motion (non-zero motion at a moved unit, ~zero at a static corner, all values finite) and asserts the reported jitter. Still open: HDR scene color (#98), motion-vector coverage for animated and alpha-blended geometry (#98/#99), the real per-effect SDK resource query (#96), and GPU image-quality validation on real hardware.

Upscaling is a renderer capability, not a final-screen filter that can be bolted on after the render pipeline is complete. The renderer must support a native render resolution distinct from output resolution and expose an explicit temporal input contract.

For AMD FSR Upscaling 4.1.2, the renderer must be able to provide:
- Linear-color scene input at render resolution.
- A render-resolution depth buffer with its depth convention communicated to the effect.
- Motion vectors with a documented scale/space convention. Opaque, alpha-tested, alpha-blended, instanced, and animated objects should contribute motion wherever they cover pixels.
- A jittered projection and the exact jitter offset used for the frame; motion vectors must follow the SDK's jitter convention.
- Optional exposure (or the SDK's automatic-exposure path), plus deterministic history reset/invalidation for camera cuts, map loads, resolution changes, and other discontinuities.

FSR 4 no longer requires reactive and transparency/composition masks, but an implementation should query the selected effect version's actual resource requirements. Earlier fallback effects may have different needs. Keep the render graph responsible for resource formats, lifetimes, usage transitions, and pass ordering. Do not hide these requirements behind an upscaler interface that cannot express native resource handles or synchronization.

As of 2026-11-17, AMD's FSR SDK 2.4 contains FSR Upscaling 4.1.2 and FSR Frame Generation 4.0.2. AMD documents DX12 and Vulkan 1.2 integration and requires the prebuilt, signed SDK loader/effect DLLs. FSR Upscaling 4.1.2 supports selected Radeon RX 6000/7000/9000 GPUs and supported Ryzen APUs; the AMD API selects FSR 3.1.6 on other hardware. AMD's published supported-OS list is Windows 10/11. Although the SDK now exposes Vulkan support, this project must not claim Linux FSR 4 runtime support unless the actual Linux binary/runtime and driver path are confirmed. Linux remains a first-class rendering target and needs a tested vendor-neutral fallback path.

Keep the upscaler interface capability-based and vendor-neutral: query available effects, supported modes, input/output formats, and hardware/driver requirements at runtime. FSR should be an optional quality/performance choice, not a startup dependency or a reason to fail on NVIDIA, Intel, unsupported AMD hardware, or Linux. The native integration prototype in [ADR-0010](docs/adr/0010-high-fidelity-rendering-and-upscaling.md) must establish whether wgpu's native backend resources can be shared safely and without expensive copies. A backend-specific unsafe bridge, if required, must be isolated and audited; do not spread unsafe native handles or synchronization assumptions throughout `phalanx_render`.

Frame generation is optional and separate from upscaling. AMD FSR Frame Generation 4.0.2 currently requires Windows 11, a Radeon RX 9000-series GPU or later, and DX12 (with the required Agility SDK) or Vulkan 1.2; AMD documents a 30 FPS minimum input rate for this generation path. It must not be used to conceal a slow simulation or poor base frame rate. RTS HUD/text/selection overlays need special treatment: render and composite them at output resolution or use the SDK's supported UI-composition path so hard UI edges are not distorted by interpolated scene motion. Frame generation must be separately toggleable, capability-gated, frame-paced, and validated for latency and UI artifacts before shipping.

---

## 12. Agent/editor command API

*[Stable contract] for the internal versioned command envelope, ingress, and arbitration path (implemented and replay-covered); the external agent/editor process protocol and map-editing surface are not implemented yet (#121, #119).*

The editor and scenario tools must be controllable without manual interaction. The initial transport is JSON Lines (one JSON object per line), but the protocol must be versioned and documented.

### 12.1 Commands and queries are separate

**Commands** mutate state, for example: create_entity, spawn_unit, place_building, paint_terrain, set_region_control, issue_order, assign_to_formation, set_rally_point, save_map, load_map, run_scenario, undo, redo.

**Queries** inspect state, for example: get_project_info, get_map_info, validate_map, list_entities, get_entity, get_region_graph, get_supply_network, get_navigation_debug, get_simulation_status, get_state_hash, get_command_result, get_performance_counters.

### 12.2 Protocol requirements

Every request should support protocol/API version, request ID and command ID, explicit success/error result, stable entity and asset references, structured error code and human-readable explanation, validation-only/dry-run mode where meaningful, batch limits and transaction boundaries, idempotency semantics for retryable operations, explicit tick assignment for simulation-affecting commands, machine-readable output (diagnostics go to stderr or a separate channel), timeouts/cancellation for long-running operations, and capability checks with scoped filesystem access.

Commands that affect a running simulation are queued for a defined tick boundary. Editor-only map mutations are not silently mixed with active match state. The simulation-side command contract is the versioned `CommandEnvelope` (request ID, simulation-assigned command ID, target tick, actor, optional per-unit `subject`, typed payload) in `phalanx_core::command` (`crates/phalanx_core/src/command.rs`), applied by `SimulationRunner` at the target tick's boundary; late and duplicate commands are rejected with structured errors. Same-tick application order is the stable **arbitration key** `(ActorId, SessionId, RequestId, CommandId)` (issue #42) — never producer arrival order — so an identical command set arbitrates identically no matter which player/AI/agent/network producer reached the runner first; the simulation-assigned command ID is only an arrival-order identity, not an ordering guarantee. Conflicting commands resolve deterministically: application-time validation rejects in arbitration order (first rejection wins) and per-subject mutations apply in arbitration order, so the last command in arbitration order wins for that subject. Replay recordings keep the submission-order command stream with assigned command IDs, so a replay reproduces the identical per-tick sets and therefore the identical arbitration result; the arbitrated application order is part of the canonical applied-command transcript and thus of every checkpoint digest. `CommandPayload` carries the infrastructure `Diagnostics` variant plus the gameplay variants `Move { destination }`, `AttackMove { destination }`, `Attack { target }` (`(f32, f32)` coordinates are canonical-encoded as IEEE-754 LE bits per ADR-0001); `subject` names the unit a per-unit payload applies to and is validated at application time so stale entity IDs fail with a structured error instead of resolving to a reused entity. Request identity is `(ActorId, SessionId, RequestId)` (issue #41): producers use local monotonic request IDs per session, so independent actors — or the same actor in a new session — may reuse local IDs without collision, while a retry within the same actor+session is always rejected as a duplicate. The identity semantics are versioned for replay compatibility: the envelope schema version is 2 (which added the session field; version-1 envelopes are rejected as unsupported) and the simulation schema version is 3. Ingress is bounded by validated `CommandLimits` (issue #39): a maximum target-tick look-ahead, per-actor and total pending-queue caps (over-limit submissions get structured `LookAheadExceeded`/`ActorPendingFull`/`PendingQueueFull` errors), duplicate detection via a per-(actor, session) request-ID high-water mark (bounded to one entry per actor+session; an old retry is always rejected, never applied twice), and a bounded in-state applied-command transcript whose total count is kept — so memory and per-tick canonical-hash cost do not grow with match duration, and the full command stream stays available in replay recordings. The command lifecycle has explicit ordered stages (issue #43): (1) ingress validation in `SimulationRunner::submit_command` (envelope schema, request identity/dedup, look-ahead, queue limits — rejected before queue insertion), (2) actor authorization and state-independent policy checks, (3) application-time validation via `SimulationSystem::validate_command` against the authoritative world at the command's target tick in deterministic system execution order (first rejection wins), and (4) a deterministic canonical `CommandOutcome` (`Applied`/`Rejected { reason }`) per queued command, recorded in the bounded transcript — so replays reproduce accepted and rejected commands alike, and rejected-at-application commands stay in the command history.

### 12.3 Agent integration

Coding agents must follow the repository-wide instructions in `AGENTS.md`. The command/query protocol, trust boundaries, and simulation tick-boundary requirements defined in this document remain the authoritative technical contract.

---

## 13. Savegames, replays, and compatibility

*[Partially implemented] — canonical hashing, replay compatibility checks, and in-memory full-state snapshots are implemented. Durable on-disk savegames and load/migration are not implemented (#120); replay-recording API immutability remains open (#53).*

These are foundational systems, not polish.

### 13.1 Savegame model

The structure below is the target savegame contract, not a description of a completed file format. `SimulationRunner::snapshot`/`restore_snapshot` currently round-trip canonical in-memory bytes; they do not by themselves provide a durable save container, map/content packaging, atomic process-level load, or schema migration. Those capabilities are tracked in #120 and depend on the versioned map/content work in #118.

Separate:

1. **Map/static data:** terrain, region graph, resource sites, static objects, and scenario setup.
2. **Authoritative match state:** entities, ownership, orders, queues, health, economy, supply, territory, AI state, projectiles, RNG states, and simulation tick.
3. **Presentation state:** camera, UI layout, selected entities, and other optional local preferences.

Do not serialize GPU handles, pointers, ECS archetype locations, or transient renderer resources. Rebuild derived caches after loading.

Save loading must validate versions, references, limits, and invariants before atomically replacing the active match state.

### 13.2 Replay model

A replay contains replay format version, simulation/game rules version, initial map/scenario and content identifiers/hashes, player identity/configuration, deterministic RNG seeds and stream state as required, tick-indexed commands and other authoritative external inputs, and optional periodic state hashes/checkpoints.

Replays must support seeking through checkpoints or deterministic resimulation. A replay mismatch report should identify the first divergent tick and provide subsystem-level diagnostics where feasible. The replay harness is implemented in `phalanx_core::replay` (`crates/phalanx_core/src/replay.rs`) — `ReplayRecording`/`ReplayRecorder` capture format and simulation schema versions, the simulation configuration version and tick rate (issue #37), the RNG seed-derivation version (issue #47), digest algorithm, the finalized system manifest, RNG seed, the recorded command ingress limits, named content digests (map/roster/... canonical content identities, issue #52), the explicit end tick, the tick-indexed command stream, and per-tick digests; recordings are structurally validated before any playback (issue #51) and replay requires every recorded content identity to be present and matching (issue #52), and `replay_recording` reports the first divergent tick and rejects, before any tick is stepped, unsupported replay format versions, unsupported simulation schema versions, incompatible simulation config versions, incompatible digest algorithms, or an incompatible system manifest — with a small deterministic CI scenario in `phalanx_core::scenario`. The normal replay API still exposes mutation helpers (`commands_mut`, `push_command`, and `push_tick_hash`) for diagnostics/tests; making finalized recordings immutable through a validated builder while preserving test corruption fixtures is tracked in #53.

### 13.3 State hashing

Canonical state hashing must use stable ordering and explicit serialization of authoritative fields. Exclude pointers, padding bytes, GPU handles, renderer state, wall-clock timestamps, and other nondeterministic/transient data. The canonical encoding is versioned (`CANONICAL_ENCODING_VERSION`): fields are written in a fixed documented order, integers little-endian, byte strings and collections length-prefixed (`u64`), enum variants tagged with an explicit `u32`. `CanonicalSerialize::write_canonical` is the single authoritative field traversal and feeds any `CanonicalSink` — a `HashSink` for digests or a `SnapshotSink` for snapshot bytes — so hashing and snapshot encoding cannot silently disagree about authoritative fields. It is implemented in `phalanx_core::hash` and exposed as `Simulation::canonical_digest` (`crates/phalanx_core/src/simulation.rs`), which returns a `Digest`: an explicit `DigestAlgorithm` tag (algorithm and width) plus the digest bytes. The runner records per-tick checkpoint digests at the `ProduceStateHash` phase; a checkpoint digest covers the simulation plus every registered system's canonical state (§6.1), and `SimulationRunner::snapshot`/`restore_snapshot` round-trip that full authoritative state. The transient per-tick command view is excluded from the canonical encoding — applied commands live in a durable canonical transcript (`Simulation::applied_commands`) — so the digest recorded for a completed tick is exactly the public checkpoint digest after `step_tick` returns, including on ticks that applied commands (issue #38).

The current algorithm is FNV-1a 64, a fast divergence check only — not a cryptographic or tamper-resistant hash, and not a content identifier. Replays and saves record the algorithm and reject mismatches. Digesting may be configurable in release builds, but must be available in tests and diagnostic builds.

---

## 14. Performance and scalability

*[Provisional] — the ECS and navigation library spikes exist (#32, #12), and the windowed overlay measures CPU-side stages (#88). There is not yet an integrated 10k-unit simulation/combat/full-battlefield benchmark or a GPU timestamp profile; see #116 and #100.*

### 14.1 Targets are workload-defined

The long-term target is 10,000+ units in a large match. “10,000 units at 60 FPS on mid-range hardware” is not a sufficient acceptance criterion without a workload and hardware profile.

Define and benchmark at least:

- **Mass movement:** 10k units moving, pathing, and avoiding congestion.
- **Mass combat:** 10k units in multiple engagements, with target acquisition and damage.
- **Full battlefield:** units, buildings, territory, supply, visibility, AI, and rendering.
- **Stress scale:** 50k/100k entities to identify scaling cliffs, even if not a shipping target.

Each benchmark specifies map size, unit composition, activity rate, number of groups, projectile count, visibility workload, hardware, OS, build mode, and duration.

### 14.2 Budgets and metrics

Track simulation tick time (average, p95, p99, worst), per-system time and entity counts, navigation request queue and processing time, supply/region recomputation time, command latency from submission to application, render CPU time and GPU frame time, draw calls/instances/visible entities/LOD distribution, memory use and allocation rates, and replay/hash overhead.

Do not enforce fragile wall-clock thresholds on shared GitHub-hosted CI runners. Use functional CI everywhere and stable dedicated hardware for performance regression thresholds. Store benchmark trends and workload metadata.

### 14.3 Data-oriented optimization

Start with a conventional, well-understood ECS. Profile real workloads before introducing custom SoA stores or GPU mirrors.

Hot systems should process batches and contiguous data where practical. Function decomposition must preserve opportunities for vectorization, cache-friendly iteration, and deterministic parallel execution. Avoid per-entity abstraction layers that prevent efficient batch processing.

Any secondary data layout must have one clear owner and a documented synchronization direction. Derived buffers must be rebuildable.

---

## 15. Testing, CI, and quality gates

*[Stable contract] — CI gates are binding (fmt, clippy -D warnings, tests on ubuntu+windows, headless smoke, audits).*

Testing is a primary engineering requirement.

### 15.1 Required automated checks

- cargo fmt --check
- cargo clippy --workspace --all-targets -- -D warnings
- cargo test --workspace
- Build on ubuntu-latest and windows-latest.
- Dependency/security audit (for example cargo audit) and secret scanning.
- Map/schema validation tests.
- Headless smoke tests.

The M0 subset of these gates is implemented in `.github/workflows/ci.yml`: formatting, Clippy with `-D warnings`, tests, a workspace build, and the CPU-only headless smoke scenario run on `ubuntu-latest` and `windows-latest` for pushes to `main` and pull requests targeting `main`, plus a `cargo audit` dependency job against the committed `Cargo.lock` and a gitleaks secret-scanning job. The workflow uses least-privilege permissions (`contents: read`) and cargo artifact caching; performance timing thresholds are intentionally excluded from shared hosted runners.

**Coverage gap:** unit/integration/replay determinism tests and the basic Windows/Linux CI gates exist, but the required property-based and fuzz coverage for untrusted maps, saves, assets, and agent commands is not yet in place. Track that work in #126; save/load tests depend on #120.

### 15.2 Required test categories

- Unit tests for local rules and data structures.
- Integration tests for subsystem interactions.
- Determinism tests with fixed seeds and command streams.
- Replay round-trip and replay reproduction tests.
- Save/load round-trip tests.
- Property-based tests for invariants and randomized scenarios.
- Fuzz tests for untrusted maps, saves, and agent commands.
- Navigation tests: reachability, blocked routes, chokepoints, mixed movement profiles, and deadlock recovery.
- Supply graph tests: reachability, capacity, disruption, and incremental updates.
- Combat tests: range, cooldown, simultaneous damage, target ordering, and projectile impacts.
- Stress tests at 10k+ and exploratory 50k/100k scale.
- GPU validation tests for shaders, resource lifetimes, and synchronization when GPU features exist.

### 15.3 Test scenario

Maintain a deterministic test scenario that exercises multiple players/teams, several unit and building definitions, multiple regions and contested objectives, resource extraction and production, supply sources/routes/bottlenecks/disruption, several armies/formations, different movement profiles where implemented, pathfinding and chokepoints, combat/projectiles/destruction, fog of war and scouting, save/load and replay, and the agent command/query API. The concrete M1 slice scenario and its acceptance test are specified in [docs/vertical-slice-scenario.md](docs/vertical-slice-scenario.md).

The scenario must be small enough for fast CI tests and have separate scaled variants for stress/performance testing.

---

## 16. Security and trust boundaries

*[Stable contract] for the boundary principles; concrete hardening details are [Provisional] until M5.*

Agent commands, imported projects, maps, saves, and scripts are untrusted input—even when supplied locally.

- Define actor capabilities: trusted local editor owner, agent automation, imported project, packaged runtime.
- Scope filesystem access to the project root or package content; handle symlinks safely.
- Packaged runtime must not fall back to arbitrary host filesystem paths.
- Apply request size, batch, nesting, entity-count, map-size, and parse-depth limits.
- Apply time and memory budgets to scripts if scripting is introduced.
- Validate references, coordinates, numeric ranges, and enum values at boundaries.
- Never execute arbitrary shell commands from map content or agent input.
- Keep secrets and credentials out of logs, replays, and project assets.
- Report denied capabilities with structured errors.

---

## 17. Development workflow and architecture governance

*[Stable contract] — process rules (AGENTS.md, ADRs, review gates).*

### 17.1 Repository workflow and agent instructions

Repository workflow, implementation discipline, testing expectations, dependency policy, and coding-agent completion reports are defined in `AGENTS.md`.

All contributors must review architecture-sensitive changes against this document and applicable ADRs. Keep architecture decisions and subsystem contracts here; do not duplicate their full definitions in agent instructions.

### 17.2 Architecture Decision Records

Store ADRs in docs/adr/. Each ADR includes context, problem, alternatives, decision, consequences, and revisit criteria.

ADR index (remaining entries are created as their decisions land):

- [0001-authoritative-simulation.md](docs/adr/0001-authoritative-simulation.md) (accepted; codifies the §3 simulation invariants and determinism contract)
- [0002-determinism-and-numeric-model.md](docs/adr/0002-determinism-and-numeric-model.md) (accepted; the numeric/floating-point determinism policy: permitted operations, fast-math constraints, NaN/-0.0/denormal handling, integer rounding, canonical float encoding, cross-OS golden-vector experiments)
- [0003-ecs-selection.md](docs/adr/0003-ecs-selection.md) (accepted as an initial spike selection; production commitment deferred to M3 validation)
- [0004-rendering-backend.md](docs/adr/0004-rendering-backend.md) (accepted for the production prototype; headed GPU validation is a recorded follow-up)
- 0005-navigation-and-formation-model.md *(planned; #110, #114, #115 — file does not exist yet)*
- [0006-territory-and-supply-model.md](docs/adr/0006-territory-and-supply-model.md) (accepted 2026-12-18; minimal M2 region-control and supply rules answering #14, #15, implemented by #106, #107)
- 0007-map-and-save-format.md *(planned; #118, #120 — file does not exist yet)*
- 0008-agent-command-protocol.md *(planned; #121 — file does not exist yet)*
- [0009-phase-schedule-cadence-and-access.md](docs/adr/0009-phase-schedule-cadence-and-access.md) (accepted; phase-ordering invariants justified by real systems, deterministic system cadence, access contract and deferred parallel path)
- [0010-high-fidelity-rendering-and-upscaling.md](docs/adr/0010-high-fidelity-rendering-and-upscaling.md) (accepted direction; wgpu remains the working renderer baseline, but FSR/native interop, temporal inputs, fallback platforms, and production visual quality must be proven before final backend commitment)

An agent must not silently override an accepted ADR. If new evidence invalidates a decision, propose a replacement ADR and explain migration impact.

### 17.3 Implementation guidance

Coding agents must follow the function-design and implementation rules in `AGENTS.md`. Architecture-specific invariants—including single ownership of authoritative state, deterministic simulation, CPU-only headless operation, and atomic map activation—are defined in their respective sections of this document and remain authoritative.

### 17.4 Documentation and dependency governance

Use `AGENTS.md` for contributor-facing documentation and dependency-handling procedures. This document remains the source of truth for engine architecture, subsystem boundaries, technical constraints, and unresolved design decisions.

---

## 18. Milestones and acceptance criteria

*Baseline ordering. **M1's exit criteria passed on 2026-12-18 (see M1 below); M2 is the immediate implementation baseline** (issue #31).*

Milestones are capability gates, not calendar promises. Do not start broad content production before technical risks are proven.

### M0 — Repository and architecture foundation

- Workspace builds on Windows and Linux.
- Headless executable starts without graphics initialization.
- Simulation clock and explicit schedule exist.
- Stable entity IDs and command envelope exist.
- CI runs formatting, clippy, tests, and headless smoke test.
- Initial ADRs are written for simulation authority, determinism, ECS, and renderer candidate.

**Exit:** a small deterministic headless scenario runs on both OS targets.

### M1 — First playable vertical slice

**Exit criteria passed 2026-12-18. M1 is complete; M2 is the immediate implementation baseline (issue #31).**

- Small 3D battlefield and camera (implemented, issue #104: depth-tested 3D presentation of the Crossing battle with a perspective camera — see §11.4).
- Two teams and a small set of unit definitions (implemented; `docs/vertical-slice-scenario.md` §3).
- Selection and basic command feedback (implemented, #90–#95).
- Move and attack-move orders (implemented).
- Global pathfinding and basic local avoidance (implemented).
- Basic combat and destruction (implemented).
- Headless execution of the same scenario (implemented).
- Command recording, replay, and state hashing (implemented).

The concrete scenario ("Crossing assault") and its headless acceptance test are specified in [docs/vertical-slice-scenario.md](docs/vertical-slice-scenario.md). All requirements above are implemented: the interaction prototype (#90–#95), the minimal 3D presentation (#104), and the temporal render-output contract (#97).

**Exit:** a complete small battle can be played, recorded, and reproduced in headless mode with matching state hashes on the same supported build/platform. **Met on 2026-12-18** (Linux x86_64, stable Rust): `cargo test --workspace` passes, including the six `crossing_assault` acceptance tests — Team A wins within 2000 ticks, replay reproduces identical per-tick hashes, an altered command diverges at its target tick, two independent runs are bit-identical, snapshot/restore continues the run identically, and content-identity mismatch is rejected — and the headless smoke run (`--headless --ticks 2000 --seed 42`) completes with a canonical digest. `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` also pass. Interactive graphical play is implemented (#90–#95, #104) and CI-verified through the offscreen path; hands-on desktop play and the Windows target are covered by CI, not by this verification. The FSR native-integration spike (#96) is not an M1 exit criterion; it is timeboxed as the architectural gate for the M2 production renderer (#98) — see the proposal on #96.

### M2 — Operational RTS foundation

**This is the immediate implementation baseline as of 2026-12-18.** Work proceeds design-first: the #14/#15 design contracts land before the #106–#113 implementation issues that build on them (sequence tracked in the pinned roadmap issue #134).

- Squads/formations and group orders (#110).
- Region graph and capture/control loop (#14, #106).
- Resource sites and production (#108).
- Buildings and infrastructure lifecycle (#109).
- Basic supply sources, routes, and reinforcement with visible consequences (#15, #107).
- Strategic overlays for regions, groups, and supply (follow-on presentation in #117 and #123).
- Basic skirmish AI using the public command interface (#111).
- Per-player visibility and scouting (#112).
- Initial projectile and area-effect combat (#113).

**Exit:** a match has meaningful expansion, fronts, reinforcement, and at least one supply-driven strategic decision.

### M3 — Scale and performance validation

- Shared flow fields and hierarchical pathfinding (#114, #115).
- Mass-movement and mass-combat benchmarks.
- 10k-unit integrated simulation/full-battlefield scenario and measured budgets (#116).
- GPU per-pass timing (#100) and named-hardware renderer profiling.
- LOD and strategic aggregation (#117, alongside mesh/material LOD in #98).
- Memory and frame-time budgets measured on named reference hardware.

**Exit:** documented performance results identify bottlenecks and demonstrate the agreed target workload. Do not claim a 10k/60 FPS target until this gate passes.

### M4 — Content and editor workflow

- Versioned map/terrain format and validation (#118), plus safe map authoring/editor operations (#119).
- Agent command/query protocol (#121).
- Data-driven units, buildings, weapons, and upgrades (#122).
- Asset import/cook pipeline (#99).
- Durable save/load with schema versioning (#120).
- Production RTS UI, text, and command-status feedback (#123).
- Runtime animation/VFX (#124), spatial audio (#125), and property/fuzz testing (#126).
- Improved AI and content iterations building on #111.

**Exit:** an agent can construct, validate, save, and launch a deterministic skirmish scenario without manual editor interaction.

### M5 — Product readiness

- Multiple validated maps and distinct faction/roster content (#129).
- Robust save/load and replay compatibility policy (#120, #53).
- Settings, onboarding, accessibility, and UX polish (#128).
- Packaging and native Windows/Linux release pipeline (#127).
- Crash/runtime support diagnostics (#128).
- Balance and large-scale gameplay iteration.

Multiplayer is a separate product milestone and must not be treated as a small transport add-on.

---

## 19. Multiplayer: future, but architecture-aware

*[Deferred] — future acceptance target, not a commitment (ADR-0001 §9); no lockstep promise before cross-platform proof.*

The initial product is singleplayer and skirmish AI. Networking is deferred, but simulation contracts preserve a path toward it.

Before choosing lockstep or server-authoritative networking, evaluate cross-platform deterministic numeric behavior, command delay and input scheduling, late command handling and rollback requirements, state checksums and desync diagnosis, snapshot/resynchronization, host migration and disconnect behavior if required, anti-cheat and authority model, bandwidth for commands/snapshots/visibility, and AI determinism and simulation version compatibility.

QUIC (quinn) is only a possible transport. It does not define command synchronization, authority, rollback, or resync.

Do not promise lockstep multiplayer until cross-platform determinism has been demonstrated by automated tests. If strict determinism proves too costly, a server-authoritative model may be the better product decision.

---

## 20. Open decisions

*Open by definition — each entry must stay a question until its listed validation experiment decides it.*

These are intentionally open and must be resolved with prototypes, design tests, or ADRs:

- Final setting, factions, unit roster, and visual identity.
- Exact resource model and strategic value of regions.
- Exact supply rules and degree of logistics simulation — minimal rule decided in ADR-0006 §4 (accepted 2026-12-18); deeper logistics simulation remains open.
- Capture/control rules and front-line presentation — minimal capture rule decided in ADR-0006 §2–§3 (accepted 2026-12-18); front-line presentation remains open (#117).
- Final tick rate and numeric representation.
- Cross-platform determinism target.
- wgpu vs ash.
- bevy_ecs vs hecs.
- Terrain representation beyond initial heightfield plus static geometry.
- Animation runtime and asset cooking format (#99, #124).
- Audio library (#125).
- Whether and when gameplay scripting is needed.
- Embedded vs standalone editor.
- Multiplayer model and transport.
- Minimum/recommended hardware profiles.

Every resolved decision with meaningful architectural impact must be recorded as an ADR and reflected here.

---

## 21. Final principle

*[Stable contract].*

Build the smallest complete version of the intended large-scale warfare experience first.

The first proof is not a beautiful renderer, a sophisticated editor, or a 100,000-entity benchmark in isolation. It is a reproducible battle in which units can move, fight, capture meaningful territory, receive reinforcements, and create a readable front line—both in the graphical runtime and in headless simulation.

Scale, logistics, command clarity, and determinism must reinforce one another. No subsystem should be optimized in isolation at the expense of the actual game.
