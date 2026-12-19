//! The authoritative battle world: movement (via `phalanx_navigation`)
//! plus combat state, commands, events, and the match outcome. All of it is
//! canonical state, covered by checkpoint digests, snapshots, and replays
//! (issue #13; `docs/vertical-slice-scenario.md` §4–§7).

use std::collections::{BTreeMap, BTreeSet};

use phalanx_core::command::{CommandEnvelope, CommandOutcome, CommandPayload};
use phalanx_core::entity::{EntityAllocator, EntityId};
use phalanx_core::hash::{
    CanonicalDecode, CanonicalError, CanonicalReader, CanonicalSerialize, CanonicalSink, Digest,
    canonical_digest,
};
use phalanx_core::simulation::Simulation;
use phalanx_navigation::{Map, MovementWorld};

use crate::defs::{Roster, UnitDef};
use crate::events::{BattleEvent, CommandFailReason};
use crate::territory::{
    PendingTransition, RegionControl, RegionGraph, RegionGraphError, RegionId, RegionStateView,
    TerritoryState,
};

/// A battle command issued to a unit (slice spec §4). A new command replaces
/// the unit's current one.
#[derive(Clone, Debug, PartialEq)]
pub enum BattleCommand {
    /// Path to the destination and stop.
    Move {
        /// Destination in meters.
        destination: (f32, f32),
    },
    /// Path to the destination; engage enemies in weapon range along the way.
    AttackMove {
        /// Destination in meters.
        destination: (f32, f32),
    },
    /// Engage the target until it dies or a new command replaces this one.
    Attack {
        /// Target entity.
        target: EntityId,
    },
}

impl CanonicalSerialize for BattleCommand {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        match self {
            Self::Move { destination } => {
                sink.write_u32(0);
                destination.write_canonical(sink);
            }
            Self::AttackMove { destination } => {
                sink.write_u32(1);
                destination.write_canonical(sink);
            }
            Self::Attack { target } => {
                sink.write_u32(2);
                target.write_canonical(sink);
            }
        }
    }
}

impl CanonicalDecode for BattleCommand {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        match reader.read_u32()? {
            0 => Ok(Self::Move {
                destination: CanonicalDecode::read_canonical(reader)?,
            }),
            1 => Ok(Self::AttackMove {
                destination: CanonicalDecode::read_canonical(reader)?,
            }),
            2 => Ok(Self::Attack {
                target: CanonicalDecode::read_canonical(reader)?,
            }),
            other => Err(CanonicalError::UnknownTag(other)),
        }
    }
}

/// Per-unit combat state.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatState {
    /// Definition id in the roster.
    pub def_id: String,
    /// Team id (1 = Team A, 2 = Team B in the slice).
    pub team: u64,
    /// Current health.
    pub health: u32,
    /// Ticks until the weapon can fire again.
    pub cooldown_remaining: u32,
    /// The unit's current command.
    pub command: Option<BattleCommand>,
    /// Queued follow-up commands (issue #94): when the current command's
    /// movement order completes or fails, the next queued command activates.
    pub command_queue: Vec<BattleCommand>,
    /// The current target (validated every tick).
    pub target: Option<EntityId>,
    /// The last movement destination issued to the movement world.
    pub move_destination: Option<(f32, f32)>,
}

impl CanonicalSerialize for CombatState {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        self.def_id.write_canonical(sink);
        sink.write_u64(self.team);
        sink.write_u32(self.health);
        sink.write_u32(self.cooldown_remaining);
        self.command.write_canonical(sink);
        self.command_queue.write_canonical(sink);
        self.target.write_canonical(sink);
        self.move_destination.write_canonical(sink);
    }
}

impl CanonicalDecode for CombatState {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        Ok(Self {
            def_id: CanonicalDecode::read_canonical(reader)?,
            team: reader.read_u64()?,
            health: reader.read_u32()?,
            cooldown_remaining: reader.read_u32()?,
            command: CanonicalDecode::read_canonical(reader)?,
            command_queue: CanonicalDecode::read_canonical(reader)?,
            target: CanonicalDecode::read_canonical(reader)?,
            move_destination: CanonicalDecode::read_canonical(reader)?,
        })
    }
}

/// Errors when spawning a battle unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BattleSpawnError {
    /// Unknown definition id.
    UnknownDef,
    /// The spawn position is out of bounds or blocked.
    InvalidPosition,
}

impl std::fmt::Display for BattleSpawnError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownDef => formatter.write_str("unknown unit definition"),
            Self::InvalidPosition => formatter.write_str("invalid spawn position"),
        }
    }
}

impl std::error::Error for BattleSpawnError {}

/// The authoritative battle world.
#[derive(Clone, Debug)]
pub struct BattleWorld {
    roster: Roster,
    roster_digest: Digest,
    /// Static region graph content (ADR-0006 §1) and its content digest.
    region_graph: RegionGraph,
    region_graph_digest: Digest,
    /// Authoritative territory runtime state (ADR-0006 §2).
    pub territory: TerritoryState,
    /// Every team that has ever fielded a unit (a wiped team has no living
    /// units and would otherwise be indistinguishable from a team that never
    /// played; needed for the match-over condition).
    teams: BTreeSet<u64>,
    /// Movement layer (positions, paths, separation).
    pub movement: MovementWorld,
    /// Per-unit combat state, ascending entity ID.
    pub combat: BTreeMap<EntityId, CombatState>,
    /// Deterministic event stream.
    pub events: Vec<BattleEvent>,
    /// Winner team once the match is over.
    pub match_over: Option<u64>,
    /// Autonomous stance (issue #64): when set, units without a command
    /// acquire, approach, and engage enemies on their own.
    pub autonomous: bool,
}

impl BattleWorld {
    /// Creates an empty battle world over `map` with the given roster and
    /// region graph. The region graph is validated at this content boundary
    /// (ADR-0006 §1); invalid content is rejected with a structured error.
    pub fn new(
        map: &Map,
        cell_size_m: f32,
        inflate_m: f32,
        tick_rate: u32,
        planner_budget: u32,
        roster: Roster,
        region_graph: RegionGraph,
    ) -> Result<Self, RegionGraphError> {
        region_graph.validate(map)?;
        let roster_digest = roster.digest();
        let region_graph_digest = canonical_digest(&region_graph);
        Ok(Self {
            movement: MovementWorld::new(map, cell_size_m, inflate_m, tick_rate, planner_budget),
            roster,
            roster_digest,
            region_graph,
            region_graph_digest,
            territory: TerritoryState::default(),
            teams: BTreeSet::new(),
            combat: BTreeMap::new(),
            events: Vec::new(),
            match_over: None,
            autonomous: false,
        })
    }

    /// The static region graph content (ADR-0006 §1).
    #[must_use]
    pub const fn region_graph(&self) -> &RegionGraph {
        &self.region_graph
    }

    /// Region graph content digest.
    #[must_use]
    pub fn region_graph_digest(&self) -> Digest {
        self.region_graph_digest.clone()
    }

    /// The roster.
    #[must_use]
    pub const fn roster(&self) -> &Roster {
        &self.roster
    }

    /// Roster content digest.
    #[must_use]
    pub fn roster_digest(&self) -> Digest {
        self.roster_digest.clone()
    }

    /// Spawns a unit of `def_id` for `team` at `position`.
    pub fn spawn(
        &mut self,
        allocator: &mut EntityAllocator,
        position: (f32, f32),
        def_id: &str,
        team: u64,
    ) -> Result<EntityId, BattleSpawnError> {
        let def = self
            .roster
            .get(def_id)
            .ok_or(BattleSpawnError::UnknownDef)?;
        self.teams.insert(team);
        let profile = def.movement_profile();
        let id = self
            .movement
            .spawn(allocator, position, profile)
            .map_err(|_| BattleSpawnError::InvalidPosition)?;
        self.combat.insert(
            id,
            CombatState {
                def_id: def_id.to_owned(),
                team,
                health: def.health,
                cooldown_remaining: 0,
                command: None,
                command_queue: Vec::new(),
                target: None,
                move_destination: None,
            },
        );
        Ok(id)
    }

    /// The unit definition of a combat unit.
    #[must_use]
    pub fn def_of(&self, id: EntityId) -> Option<&UnitDef> {
        self.combat
            .get(&id)
            .and_then(|state| self.roster.get(&state.def_id))
    }

    /// All teams that have ever fielded a unit.
    #[must_use]
    pub fn teams(&self) -> &BTreeSet<u64> {
        &self.teams
    }

    /// Accumulates capture progress for the current tick (called in
    /// `Phase::ApplyDamageAndDeath`, ADR-0006 §2): per region, in ascending
    /// region-id order, count the teams with living units inside the circle
    /// and apply the capture rule — sole presence accumulates progress for
    /// the leading team (a leading-team change resets progress to 0), both
    /// teams present freeze progress and schedule a `Contested` transition,
    /// no presence changes nothing (no decay). Completed captures schedule a
    /// transition applied in the territory phase of the same tick.
    pub fn step_capture_progress(&mut self) {
        if self.region_graph.regions.is_empty() {
            return;
        }
        // Presence pass (immutable borrows), regions in ascending id order.
        let mut presence: Vec<(RegionId, BTreeSet<u64>)> = Vec::new();
        for region in self.region_graph.sorted_regions() {
            let mut present = BTreeSet::new();
            for (id, state) in &self.combat {
                let Some(unit) = self.movement.unit(*id) else {
                    continue;
                };
                let dx = unit.position.0 - region.center.0;
                let dz = unit.position.1 - region.center.1;
                if dx * dx + dz * dz <= region.radius_m * region.radius_m {
                    present.insert(state.team);
                }
            }
            presence.push((region.id, present));
        }
        // Rule pass (mutates territory state only).
        let capture_ticks = self.region_graph.capture_ticks;
        for (region_id, present) in presence {
            match present.len() {
                0 => {}
                1 => {
                    let team = *present.iter().next().expect("one team present");
                    if self.territory.control_of(region_id) == RegionControl::Controlled(team) {
                        continue;
                    }
                    let progress = self.territory.progress.entry(region_id).or_default();
                    if progress.leading_team != Some(team) {
                        progress.leading_team = Some(team);
                        progress.ticks = 0;
                    } else {
                        progress.ticks += 1;
                    }
                    if progress.ticks >= capture_ticks {
                        self.territory
                            .pending
                            .insert(region_id, PendingTransition::Capture(team));
                    }
                }
                _ => {
                    // Both teams present: progress frozen (untouched), and a
                    // Contested transition is scheduled unless already so.
                    if self.territory.control_of(region_id) != RegionControl::Contested {
                        self.territory
                            .pending
                            .insert(region_id, PendingTransition::Contested);
                    }
                }
            }
        }
    }

    /// Applies scheduled control transitions (called in
    /// `Phase::UpdateTerritorySupplyVisibility`, ADR-0006 §2): captures set
    /// `Controlled`, reset progress, and emit `RegionCaptured`; contested
    /// transitions set `Contested`. Applied in ascending region-id order so
    /// simultaneous transitions are deterministically ordered.
    pub fn apply_control_transitions(&mut self, tick: u64) {
        let pending: Vec<(RegionId, PendingTransition)> = self
            .territory
            .pending
            .iter()
            .map(|(id, transition)| (*id, *transition))
            .collect();
        for (region_id, transition) in pending {
            match transition {
                PendingTransition::Capture(team) => {
                    self.territory
                        .control
                        .insert(region_id, RegionControl::Controlled(team));
                    self.territory.progress.remove(&region_id);
                    self.events.push(BattleEvent::RegionCaptured {
                        region: region_id,
                        team,
                        tick,
                    });
                }
                PendingTransition::Contested => {
                    self.territory
                        .control
                        .insert(region_id, RegionControl::Contested);
                }
            }
        }
        self.territory.pending.clear();
    }

    /// The control state of a region (absent means neutral).
    #[must_use]
    pub fn region_control(&self, id: RegionId) -> RegionControl {
        self.territory.control_of(id)
    }

    /// Machine-readable region state query (ADR-0006 §6).
    #[must_use]
    pub fn region_state(&self, id: RegionId) -> Option<RegionStateView> {
        self.region_graph.region(id)?;
        let progress = self.territory.progress_of(id);
        Some(RegionStateView {
            control: self.territory.control_of(id),
            capture_progress: progress.ticks,
            leading_team: progress.leading_team,
        })
    }

    /// Machine-readable region neighbor query (ADR-0006 §6): strategic
    /// adjacency only, ascending ids; never implies movement reachability.
    #[must_use]
    pub fn region_neighbors(&self, id: RegionId) -> Vec<RegionId> {
        self.region_graph.neighbors(id)
    }

    /// Derived front-line query (ADR-0006 §3): edges whose endpoints are
    /// controlled by different teams, or where either endpoint is contested.
    /// Derived on demand from authoritative control state — never stored.
    #[must_use]
    pub fn front_edges(&self) -> Vec<(RegionId, RegionId)> {
        self.region_graph
            .sorted_edges()
            .iter()
            .filter(|edge| {
                let a = self.territory.control_of(edge.a);
                let b = self.territory.control_of(edge.b);
                let contested = a == RegionControl::Contested || b == RegionControl::Contested;
                let enemies = match (a, b) {
                    (RegionControl::Controlled(team_a), RegionControl::Controlled(team_b)) => {
                        team_a != team_b
                    }
                    _ => false,
                };
                contested || enemies
            })
            .map(|edge| crate::territory::ordered_pair(edge.a, edge.b))
            .collect()
    }

    /// Enables/disables the autonomous stance (issue #64): units without a
    /// command then acquire the nearest enemy in sight, navigate toward it
    /// when outside weapon range, and hold-and-fire in range. Part of the
    /// canonical state (round-trips through write/restore).
    pub fn set_autonomous(&mut self, autonomous: bool) {
        self.autonomous = autonomous;
    }

    /// Living unit count per team (only teams with at least one living unit
    /// appear).
    #[must_use]
    pub fn living_per_team(&self) -> BTreeMap<u64, usize> {
        let mut counts = BTreeMap::new();
        for state in self.combat.values() {
            *counts.entry(state.team).or_insert(0) += 1;
        }
        counts
    }

    /// Applies the commands assigned to the current tick (called in
    /// `Phase::ApplyCommands`). A new command replaces the unit's current
    /// one. The canonical outcome of each command was decided at this tick's
    /// boundary (lifecycle stages 3-4, issue #43): rejected commands are
    /// recorded as structured `CommandFailed` events and never applied, so
    /// stale subjects/targets never resolve to a reused entity.
    pub fn apply_commands(&mut self, simulation: &Simulation<CommandPayload>) {
        let tick = simulation.tick();
        let envelopes: Vec<CommandEnvelope<CommandPayload>> =
            simulation.commands_for_current_tick().to_vec();
        for envelope in envelopes {
            let Some(subject) = envelope.subject() else {
                continue;
            };
            if let Some(CommandOutcome::Rejected { reason }) =
                simulation.command_outcome(envelope.command_id())
            {
                let reason = CommandFailReason::from_code(reason)
                    .expect("battle validators only emit battle reason codes");
                self.events.push(BattleEvent::CommandFailed {
                    unit: subject,
                    reason,
                    tick,
                });
                continue;
            }
            let state = self
                .combat
                .get_mut(&subject)
                .expect("accepted at the tick boundary");
            match envelope.payload() {
                CommandPayload::Move { destination } => {
                    state.command = Some(BattleCommand::Move {
                        destination: *destination,
                    });
                    state.move_destination = Some(*destination);
                    if self.movement.order_move(subject, *destination).is_err() {
                        self.events.push(BattleEvent::CommandFailed {
                            unit: subject,
                            reason: CommandFailReason::UnknownSubject,
                            tick,
                        });
                    }
                }
                CommandPayload::AttackMove { destination } => {
                    state.command = Some(BattleCommand::AttackMove {
                        destination: *destination,
                    });
                    state.move_destination = Some(*destination);
                    if self.movement.order_move(subject, *destination).is_err() {
                        self.events.push(BattleEvent::CommandFailed {
                            unit: subject,
                            reason: CommandFailReason::UnknownSubject,
                            tick,
                        });
                    }
                }
                CommandPayload::Attack { target } => {
                    // Target validity was validated at this tick's boundary.
                    state.command = Some(BattleCommand::Attack { target: *target });
                    state.target = Some(*target);
                }
                CommandPayload::Diagnostics { .. } => {}
            }
        }
    }

    /// Steps movement (called in `Phase::ResolveMovement`): combat-driven
    /// destinations, then the movement layer. When the current command's
    /// order completes or fails, the next queued command activates (issue #94).
    pub fn step_movement(&mut self) {
        let ids: Vec<EntityId> = self.combat.keys().copied().collect();
        for id in ids {
            // Command queue advancement (issue #94): if the movement order
            // for the current command is done, pop the next queued command.
            if let Some(status) = self.movement.order_status(id) {
                let done = matches!(
                    status,
                    phalanx_navigation::OrderStatus::Completed
                        | phalanx_navigation::OrderStatus::Failed(_)
                );
                if done && self.command_queue_nonempty(id) {
                    self.advance_command_queue(id);
                }
            }
            let Some(state) = self.combat.get(&id) else {
                continue;
            };
            let desired = self.desired_destination(id, state);
            if desired != state.move_destination {
                let state = self.combat.get_mut(&id).expect("checked");
                match desired {
                    Some(destination) => {
                        if self.movement.order_move(id, destination).is_ok() {
                            state.move_destination = Some(destination);
                        }
                    }
                    None => {
                        self.movement.cancel_order(id);
                        state.move_destination = None;
                    }
                }
            }
        }
        self.movement.step();
    }

    /// Whether the unit has queued commands (issue #94).
    fn command_queue_nonempty(&self, id: EntityId) -> bool {
        self.combat
            .get(&id)
            .is_some_and(|s| !s.command_queue.is_empty())
    }

    /// Pops the next queued command into the active slot (issue #94).
    pub fn advance_command_queue(&mut self, id: EntityId) {
        let Some(state) = self.combat.get_mut(&id) else {
            return;
        };
        if let Some(next) = state.command_queue.first().cloned() {
            state.command_queue.remove(0);
            state.command = Some(next.clone());
            match &next {
                BattleCommand::Move { destination } => {
                    state.move_destination = Some(*destination);
                    let _ = self.movement.order_move(id, *destination);
                }
                BattleCommand::AttackMove { destination } => {
                    state.move_destination = Some(*destination);
                    let _ = self.movement.order_move(id, *destination);
                }
                BattleCommand::Attack { target } => {
                    state.target = Some(*target);
                }
            }
        }
    }

    /// Appends a command to the unit's queue instead of replacing the
    /// current one (issue #94, shift+right-click).
    pub fn queue_command(&mut self, id: EntityId, command: BattleCommand) {
        if let Some(state) = self.combat.get_mut(&id) {
            state.command_queue.push(command);
        }
    }

    /// Cancels the unit's active command and clears the queue (issue #94, stop key).
    pub fn cancel_commands(&mut self, id: EntityId) {
        if let Some(state) = self.combat.get_mut(&id) {
            state.command = None;
            state.command_queue.clear();
            state.target = None;
            state.move_destination = None;
        }
        self.movement.cancel_order(id);
    }

    /// The movement destination implied by the unit's command and target:
    /// hold and fire when the target is in weapon range; otherwise move
    /// (Attack chases the target, AttackMove continues to its destination).
    /// In the autonomous stance (issue #64) a unit without a command chases
    /// its acquired target until it is in weapon range, then holds.
    fn desired_destination(&self, id: EntityId, state: &CombatState) -> Option<(f32, f32)> {
        let position = self.movement.unit(id).map(|unit| unit.position)?;
        let in_range = state.target.and_then(|target| {
            let target_position = self.movement.unit(target)?.position;
            let def = self.def_of(id)?;
            let dx = target_position.0 - position.0;
            let dz = target_position.1 - position.1;
            Some((dx * dx + dz * dz).sqrt() <= def.weapon.range_m)
        });
        let Some(command) = &state.command else {
            // Autonomous stance: chase the acquired target when out of weapon
            // range, hold and fire when in range.
            if self.autonomous && in_range != Some(true) {
                return state
                    .target
                    .and_then(|target| self.movement.unit(target).map(|unit| unit.position));
            }
            return None;
        };
        match command {
            BattleCommand::Move { destination } => Some(*destination),
            BattleCommand::AttackMove { destination } => {
                if in_range == Some(true) {
                    None
                } else {
                    Some(*destination)
                }
            }
            BattleCommand::Attack { target } => {
                if in_range == Some(true) {
                    None
                } else {
                    self.movement.unit(*target).map(|unit| unit.position)
                }
            }
        }
    }

    /// Resolves combat for the current tick (called in `Phase::ResolveCombat`):
    /// target acquisition/validation, movement-vs-firing, hitscan damage in
    /// ascending entity-ID order, destruction with entity release, and the
    /// match-over condition (slice spec §6–§7).
    pub fn step_combat(&mut self, simulation: &mut Simulation<CommandPayload>) {
        if self.match_over.is_some() {
            return;
        }
        let tick = simulation.tick();

        // Cooldowns tick down.
        for state in self.combat.values_mut() {
            state.cooldown_remaining = state.cooldown_remaining.saturating_sub(1);
        }

        // Validate and acquire targets (nearest living enemy within sight
        // range; tie-break by lowest EntityId — spec §6.1/§9.4). Work from a
        // snapshot so no borrows conflict.
        let snapshot: Vec<(EntityId, u64, (f32, f32), f32)> = self
            .combat
            .iter()
            .map(|(id, state)| {
                let position = self
                    .movement
                    .unit(*id)
                    .map(|unit| unit.position)
                    .unwrap_or((0.0, 0.0));
                let sight = self.def_of(*id).map(|def| def.sight_range_m).unwrap_or(0.0);
                (*id, state.team, position, sight)
            })
            .collect();
        let ids: Vec<EntityId> = self.combat.keys().copied().collect();
        for id in &ids {
            let Some((_, team, position, sight)) = snapshot
                .iter()
                .find(|(other, _, _, _)| other == id)
                .copied()
            else {
                continue;
            };
            let has_attack_command = matches!(
                self.combat[id].command,
                Some(BattleCommand::Attack { .. }) | Some(BattleCommand::AttackMove { .. })
            );
            // In the autonomous stance (issue #64) units without an attack
            // command acquire targets as well; otherwise they hold fire.
            if !has_attack_command && !self.autonomous {
                self.combat.get_mut(id).expect("id").target = None;
                continue;
            }
            let current_target = self.combat[id].target;
            let target_valid = current_target.is_some_and(|target| {
                self.combat
                    .get(&target)
                    .is_some_and(|other| other.team != team)
            });
            if target_valid {
                continue;
            }
            let mut best: Option<(f32, EntityId)> = None;
            for (other_id, other_team, other_position, _) in &snapshot {
                if *other_team == team {
                    continue;
                }
                let dx = other_position.0 - position.0;
                let dz = other_position.1 - position.1;
                let distance = (dx * dx + dz * dz).sqrt();
                if distance > sight {
                    continue;
                }
                match best {
                    Some((best_distance, best_id)) => {
                        if distance < best_distance
                            || (distance == best_distance && *other_id < best_id)
                        {
                            best = Some((distance, *other_id));
                        }
                    }
                    None => best = Some((distance, *other_id)),
                }
            }
            self.combat.get_mut(id).expect("id").target = best.map(|(_, target)| target);
        }

        // Firing: units with a valid target in weapon range and no cooldown.
        // Simultaneous fire applies in ascending entity-ID order (spec §6.4).
        let volley_snapshot: Vec<(EntityId, (f32, f32))> = self
            .combat
            .keys()
            .filter_map(|id| self.movement.unit(*id).map(|unit| (*id, unit.position)))
            .collect();
        let mut firing: Vec<EntityId> = Vec::new();
        for id in &ids {
            let Some(state) = self.combat.get(id) else {
                continue;
            };
            let Some(target) = state.target else {
                continue;
            };
            let Some(def) = self.def_of(*id) else {
                continue;
            };
            let Some(position) = volley_snapshot
                .iter()
                .find(|(o, _)| o == id)
                .map(|(_, p)| *p)
            else {
                continue;
            };
            let Some(target_position) = volley_snapshot
                .iter()
                .find(|(o, _)| *o == target)
                .map(|(_, p)| *p)
            else {
                continue;
            };
            let dx = target_position.0 - position.0;
            let dz = target_position.1 - position.1;
            let distance = (dx * dx + dz * dz).sqrt();
            if distance <= def.weapon.range_m && state.cooldown_remaining == 0 {
                firing.push(*id);
            }
        }
        firing.sort();
        for source in firing {
            let Some(state) = self.combat.get(&source) else {
                continue;
            };
            let Some(target) = state.target else { continue };
            if !self.combat.contains_key(&target) {
                continue;
            }
            let def = self.def_of(source).expect("def").clone();
            let target_armor = self.def_of(target).map(|d| d.armor).unwrap_or(0);
            let damage = def.weapon.damage.saturating_sub(target_armor).max(1);
            let cooldown = def.weapon.cooldown_ticks;
            self.events.push(BattleEvent::DamageDealt {
                source,
                target,
                damage,
                tick,
            });
            {
                let state = self.combat.get_mut(&source).expect("checked");
                state.cooldown_remaining = cooldown;
            }
            let target_state = self.combat.get_mut(&target).expect("checked alive");
            target_state.health = target_state.health.saturating_sub(damage);
            let dead = target_state.health == 0;
            if dead {
                self.events
                    .push(BattleEvent::UnitDestroyed { unit: target, tick });
                self.movement.remove(target);
                self.combat.remove(&target);
                let _ = simulation.entities_mut().release(target);
                // Clear stale references to the destroyed unit.
                for other in self.combat.values_mut() {
                    if other.target == Some(target) {
                        other.target = None;
                    }
                }
            }
        }

        // Match over: first tick where a participating team has zero living
        // units (spec §7). `teams` tracks every team ever spawned because a
        // wiped team no longer appears in `living_per_team`.
        let living = self.living_per_team();
        let wiped_out = self
            .teams
            .iter()
            .any(|team| living.get(team).is_none_or(|count| *count == 0));
        if self.teams.len() >= 2 && wiped_out {
            let winner = self
                .teams
                .iter()
                .filter(|team| living.get(*team).is_some_and(|count| *count > 0))
                .max_by_key(|team| {
                    (
                        living.get(*team).copied().unwrap_or(0),
                        std::cmp::Reverse(**team),
                    )
                })
                .copied()
                .unwrap_or_else(|| self.teams.iter().next().copied().unwrap_or(0));
            self.match_over = Some(winner);
            self.events.push(BattleEvent::MatchOver { winner, tick });
        }
    }

    /// Writes the canonical battle state (system state hooks).
    pub fn write_state(&self, sink: &mut dyn CanonicalSink) {
        self.roster_digest.write_canonical(sink);
        self.region_graph_digest.write_canonical(sink);
        self.territory.write_canonical(sink);
        self.teams
            .iter()
            .copied()
            .collect::<Vec<u64>>()
            .write_canonical(sink);
        self.movement.write_canonical(sink);
        self.combat
            .iter()
            .map(|(id, state)| (*id, state.clone()))
            .collect::<Vec<_>>()
            .write_canonical(sink);
        self.events.write_canonical(sink);
        self.match_over.write_canonical(sink);
        self.autonomous.write_canonical(sink);
    }

    /// Restores canonical battle state, validating the roster and region
    /// graph content digests.
    pub fn restore_state(
        &mut self,
        reader: &mut CanonicalReader<'_>,
    ) -> Result<(), CanonicalError> {
        let roster_digest = Digest::read_canonical(reader)?;
        if roster_digest != self.roster_digest {
            return Err(CanonicalError::InvalidState("roster digest mismatch"));
        }
        let region_graph_digest = Digest::read_canonical(reader)?;
        if region_graph_digest != self.region_graph_digest {
            return Err(CanonicalError::InvalidState("region graph digest mismatch"));
        }
        self.territory = TerritoryState::read_canonical(reader)?;
        let teams: Vec<u64> = CanonicalDecode::read_canonical(reader)?;
        self.teams = teams.into_iter().collect();
        self.movement.restore_state(reader)?;
        let combat: Vec<(EntityId, CombatState)> = CanonicalDecode::read_canonical(reader)?;
        self.combat = combat.into_iter().collect();
        self.events = CanonicalDecode::read_canonical(reader)?;
        self.match_over = CanonicalDecode::read_canonical(reader)?;
        self.autonomous = CanonicalDecode::read_canonical(reader)?;
        Ok(())
    }
}
