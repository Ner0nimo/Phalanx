# ADR-0006: Territory and Supply Model — Minimal M2 Rules

- **Status:** Accepted (2026-12-18; proposed in PR #136, accepted on maintainer review)
- **Date:** 2026-12-18
- **Related:** [RtsEngineDoc.md](../../RtsEngineDoc.md) §2.2–§2.3 (gameplay model), §6.1 (tick schedule), §8 (territory, supply, operational warfare), §17.2, §20 (open decisions); [ADR-0001](0001-authoritative-simulation.md) (authoritative simulation and determinism), [ADR-0002](0002-determinism-and-numeric-model.md) (numeric model), [ADR-0009](0009-phase-schedule-cadence-and-access.md) (phase schedule, cadence, system manifest); issues #14, #15 (design), #106, #107 (implementation), #108/#109 (production/buildings consumers).

## Context

M1 is complete (exit criteria met 2026-12-18, RtsEngineDoc §18) and M2 is the immediate baseline. M2 starts design-first: the territory and supply contracts (#14, #15) must be decided before the implementation issues (#106–#109) build on them. RtsEngineDoc §8 is currently `[Deferred to M2]` and states the requirements without choosing rules; §20 lists "Capture/control rules and front-line presentation" and "Exact supply rules and degree of logistics simulation" as open decisions.

The simulation already provides the slots this design needs: the `ApplyDamageAndDeath` phase ("apply damage, deaths, capture progress, and destruction effects") and the `UpdateTerritorySupplyVisibility` phase ("update territory, supply connectivity, and visibility as scheduled") exist in `Phase::SCHEDULE` with no registered systems (ADR-0009 §1). The determinism contract (ADR-0001/0002), the cadence and system-manifest contract (ADR-0009 §2), and the canonical-state/checkpoint contract (RtsEngineDoc §6.1, §13.3) all apply to any system added here.

## Problem

Define the minimal deterministic rules for:

1. A strategic region graph that enables fronts, expansion, and region-level AI planning without conflating strategic adjacency with physical traversability (#14).
2. Region control states and a capture rule that are deterministic, test-covered, and legible.
3. A derived front-line representation that is never the authoritative truth.
4. A minimum viable supply and reinforcement loop with one source, a route network, consumers, a bottleneck/disruption case, and a measurable gameplay consequence — without committing to a full transport simulation (#15).

The rules must be small enough to implement and test inside M2, and extensible enough that the deferred alternatives (below) can be added later without replacing the model.

## Alternatives considered

- **Region shape:** explicit polygons vs. circles (center + radius) vs. aggregation of nav-grid cells. *Chosen: circles* — minimal authoring and validation surface, unambiguous point-in-region tests, deterministic. Polygons remain a later content-format extension (#118); grid aggregation would couple the strategic layer to the navigation representation, which §8.1 forbids.
- **Capture rule:** instant capture on presence vs. timed progress vs. timed progress with decay. *Chosen: timed progress without decay* — instant capture is twitchy and unreadable; decay adds a second timer to reason about and replay. Progress persisting while a region is empty is the simplest rule that still rewards holding territory.
- **Supply model:** binary reachability only vs. reachability + bottleneck capacity vs. continuous resource-specific flow. *Chosen: reachability + bottleneck capacity* — pure binary reachability cannot express a bottleneck (#15 requires one); continuous/resource-specific flow is explicitly premature (§2.3) and is deferred.
- **Gameplay effect of losing supply:** unit effectiveness modifier vs. production-rate slowdown vs. reinforcement-delivery gating. *Chosen: reinforcement-delivery gating* — an effectiveness modifier is the least legible and the most balance-heavy; a production slowdown is hidden inside another system; gating reinforcement delivery is directly observable (delivered units per N ticks drops to zero) and matches the operational-warfare pillar (§1.1).
- **Route transit through neutral regions:** allowed vs. blocked. *Chosen: blocked* — a route edge is traversable for an actor only when both endpoint regions are controlled by that actor. This makes expansion mechanically meaningful (capturing a region extends supply reach) and creates the cutoff case. Allowing neutral transit is recorded as a balance alternative.
- **Front line:** stored, manually editable polyline vs. derived query. *Derived* — binding per §8.2 and §3.4 (one authoritative representation per gameplay fact); not a real alternative, listed for completeness.

## Decision

### 1. Region graph: static, versioned map content

The region graph is **static scenario/map data**, canonical-hashed as content identity exactly like map geometry (docs/vertical-slice-scenario.md §2: "Map data is static scenario data (part of the replay's initial scenario hash), not runtime state"). It is not runtime state and never changes during a match.

Schema (versioned; `region_graph_version` field, bumped on any schema change):

- **Region node:** stable id, center `(x, z)` in meters, radius in meters, display name, optional strategic-value tag. A unit is *inside* a region when its ground position is within the radius (deterministic float comparison per ADR-0002; boundary ties broken by inclusive `<=`).
- **Edge:** unordered pair of region ids plus a `supply_route` flag. Edges express **strategic adjacency only** — they are never consumed by pathfinding. Strategic adjacency does not imply movement reachability (§8.1): maps may deliberately author edges across unnavigable terrain (a strait, a mountain pass), and the debug visualization shows both layers side by side.
- **Map-level rule parameters:** `capture_ticks` (placeholder default 100 ticks = 5 s at the 20 Hz `TickRate::DEFAULT`; a balance value like the M1 roster numbers, not an architecture commitment).

Validation at the map-content boundary (AGENTS.md trust-boundary rules; structured errors, no silent acceptance): unique region ids; every edge references two existing distinct regions (no self-loops, no duplicates); circles inside map bounds; `capture_ticks > 0`; route-edge capacity ≥ 0. Invalid content is rejected at load, never partially activated (§10.3 atomic map activation).

### 2. Control states and capture rule

Authoritative per-region runtime state (canonical-encoded, part of checkpoint hashes): `control: Neutral | Contested | Controlled(ActorId)`, `capture_progress: u32`, `leading_actor: Option<ActorId>`.

Capture rule, evaluated **every tick** in the `ApplyDamageAndDeath` phase (where §6.1 places capture progress):

1. Count living units of each actor inside the region.
2. **Exactly one actor present** and region not already controlled by that actor: if `leading_actor != that actor`, reset `capture_progress` to 0 and set `leading_actor`; otherwise increment `capture_progress` by 1. At `capture_progress == capture_ticks`: control becomes `Controlled(actor)`, progress resets, and a `RegionCaptured { region, actor }` event is emitted. This applies uniformly to neutral and enemy-controlled regions — capturing an enemy region runs the same timer against the current owner.
3. **Both actors present:** state is `Contested`; progress is frozen (no increment, no reset).
4. **No units present:** progress and `leading_actor` are unchanged (no decay — see Alternatives).

`Contested` persists until a capture completes: sole presence afterwards resumes progress from the frozen value toward `Controlled` (implementation semantics confirmed in issue #106).

Control-state transitions are applied in the `UpdateTerritorySupplyVisibility` phase so that all territory facts for a tick are visible to later phases consistently. All counters are tick-based integers; no wall-clock, no RNG (ADR-0001).

### 3. Front lines: derived, never stored

A front line is a **derived query result**, recomputed on demand from authoritative state (§8.2, §3.4): a *front edge* is a region-graph edge whose endpoints are controlled by different actors, or where one endpoint is `Contested`; the query also returns the set of contested regions. Presentation (strategic overlays, #117) and AI planners consume this query. No front-line polyline is ever stored as authoritative state or manually edited.

### 4. Supply network: minimal rule

- **Sources:** entities flagged `supply_source` (e.g., a headquarters building from #109), located in a region. A source is *active* for actor A iff its region is `Controlled(A)`.
- **Network:** the `supply_route` edges of the region graph, each with a static `capacity` (abstract supply units; placeholder default 10 — a balance value). A route edge is *traversable* for actor A iff **both** endpoint regions are `Controlled(A)` (neutral and contested regions block transit — see Alternatives).
- **Consumers:** production sites (#108/#109) with a static `supply_demand` (placeholder defaults per site type, e.g., 1–3), located in a region.
- **Supply status** per consumer, with reason codes: `Supplied`, or `Unsupplied` with exactly one of `NoActiveSource`, `NoRoute`, `InsufficientCapacity`, `ContestedRegion` (consumer's own region contested). A consumer is `Supplied` iff there exists a path from an active source region to the consumer's region over A-traversable route edges whose **bottleneck** (minimum edge capacity along the path) is ≥ the consumer's demand. Ties between equal-cost paths are broken by lowest region id (deterministic tie-breaking, §9.4 convention).
- **Recomputation:** in the `UpdateTerritorySupplyVisibility` phase, on a deterministic cadence (placeholder default every 20 ticks = 1 s; cadence is part of the system manifest per ADR-0009 §2) and immediately on any `RegionCaptured` event (event-driven invalidation; events are canonical, so this stays deterministic). Status changes emit `SupplyStatusChanged { consumer, status, reason }`.
- **Gameplay effect (the decision):** reinforcement-delivery gating. A `Supplied` production site delivers completed units to its rally point at its production rate. An `Unsupplied` site **holds** completed units at the site: delivery stops while production continues into a small bounded hold queue; when the hold queue is full, production pauses. The measurable consequence of a cutoff is: delivered reinforcements over the following N ticks = 0 (vs. the full rate before), plus the visible hold queue. Route cost/distance does not affect the minimal rule (recorded for the incremental-update follow-on).

### 5. Determinism, state ownership, and performance budget

- All runtime state above (control, capture progress, leading actor, supply status incl. reason codes) is **authoritative canonical state**: encoded in checkpoints/snapshots (§13.3), covered by per-tick hashes, and replayed identically. Adding it bumps `SIMULATION_SCHEMA_VERSION` when implemented (replay-visible versioned transition, ADR-0009 §4).
- Front lines and any visualization aggregates are **derived caches**: rebuilt from authoritative state, excluded from the canonical encoding, never consulted for an outcome (ADR-0009 §3).
- Systems register in the existing empty phase slots with explicit `(phase, order)` keys and manifest cadences: capture progress in `ApplyDamageAndDeath` (cadence 1), control transitions in `UpdateTerritorySupplyVisibility` (cadence 1 — same-tick application per §2, so a capture completed at tick N is visible to every later phase of tick N; issue #106), and supply recomputation in `UpdateTerritorySupplyVisibility` (cadence 20 placeholder plus capture-event invalidation, #107). No schedule reordering is needed or permitted without an ADR.
- Performance budget: full recomputation per cadence tick over the region graph is acceptable while maps have tens of regions and hundreds of route edges (trivial graph search, no per-unit work). Incremental graph updates are the designed follow-on if #116-scale maps invalidate this budget — the model already exposes the invalidation triggers (region capture events) that incremental updates need.

### 6. Queries and debug visualization

Machine-readable queries (consumed by the future agent/editor protocol #121 and by AI #111): `region_state(region_id) -> { control, capture_progress, leading_actor }`, `region_neighbors(region_id)`, `front_edges()`, `supply_status(consumer_id) -> { status, reason }`. Debug visualization (editor/debug mode): region circles colored by control with a capture-progress ring, route edges colored by per-actor traversability, front edges highlighted — all rendered from the derived queries, never from edited overlay state.

### 7. Acceptance scenarios (bind #106/#107 implementation)

1. **Capture:** Team A units alone inside neutral region R for exactly `capture_ticks` ticks → `RegionCaptured(R, A)` at the rule-derived tick; canonical state changes; replay reproduces identical hashes.
2. **Contest:** both actors present → `Contested`, progress frozen; sole presence resumes progress from the frozen value.
3. **Adjacency ≠ traversability:** regions R1–R2 share a strategic edge but are separated by impassable terrain; the strategic query returns the adjacency while nav pathfinding returns no path — both true simultaneously.
4. **Supply cutoff:** A controls source region S and route S→M→C (consumer in C); B captures M → at the next recomputation tick the consumer reports `Unsupplied(NoRoute)` and delivered reinforcements over the following N ticks = 0; A recapturing M restores `Supplied` at the next recomputation tick.
5. **Bottleneck:** a path whose minimum edge capacity < demand → `Unsupplied(InsufficientCapacity)` even though a route exists.

## Consequences

- #106 (region capture) and #107 (supply connectivity) implement against this contract; #108/#109 consume the supply status for production/reinforcement gating. The design issues #14/#15 are answered by this ADR; their prototype/test acceptance criteria map to §7 above.
- New canonical state and two newly occupied phase slots: replay-visible, schema-version-bumped transitions when implemented.
- Resolves (minimally) two §20 open decisions — "Capture/control rules and front-line presentation" and "Exact supply rules and degree of logistics simulation" — while explicitly deferring: capture-progress decay, neutral-region route transit, resource-specific/continuous supply, route cost semantics, incremental graph updates, reinforcement priorities and transport capacity (§8.4), polygon region shapes (#118).
- Placeholder values (`capture_ticks`, capacities, demands, cadence) are balance parameters, changeable without an ADR; rule changes require an amendment to this ADR.

## Revisit criteria

- M2 playtests show capture timing or supply cutoff is illegible or unfun → retune placeholder values; if the *rule* is wrong, amend this ADR with migration impact before #106/#107 build on it.
- The #108 production design contradicts reinforcement gating → amend this ADR before implementation starts.
- #116-scale maps make full recomputation exceed the budget → implement the incremental-update follow-on (invalidation triggers already defined in §4).
- A map/content format decision (#118) requires polygon regions → extend the schema with a version bump; the control/capture/supply rules are shape-agnostic except the point-in-region test.
