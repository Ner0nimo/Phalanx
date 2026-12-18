//! The scripted "Crossing assault" acceptance scenario
//! (`docs/vertical-slice-scenario.md` §2–§3, §8): map, teams, spawn layout,
//! and the fixed command stream.

use phalanx_core::command::{ActorId, CommandPayload, CommandRequest, RequestId, SessionId};
use phalanx_core::entity::EntityId;
use phalanx_core::simulation::{Simulation, SimulationRunner, TickRate};
use phalanx_navigation::crossing_map;

use crate::defs::slice_roster;
use crate::system::{SharedBattleWorld, register_battle_systems};
use crate::territory::{
    DEFAULT_CAPTURE_TICKS, REGION_GRAPH_VERSION, Region, RegionEdge, RegionGraph, RegionId,
};
use crate::world::BattleWorld;

/// Team A (player side) id; `ActorId(1)` issues its commands.
pub const TEAM_A: u64 = 1;
/// Team B (scripted side) id; `ActorId(2)` issues its commands.
pub const TEAM_B: u64 = 2;

/// The master RNG seed of the deterministic slice scenario (slice rules are
/// RNG-free; the seed exists for replay/hash state).
pub const SCENARIO_SEED: u64 = 0xBA771E;

/// Planner budget (path requests per tick) for the slice scenario.
pub const SCENARIO_PLANNER_BUDGET: u32 = 64;

/// Units per team: 3 strikers + 3 skirmishers (spec §3).
pub const UNITS_PER_TEAM: usize = 6;

/// Team A spawn pad center (spec §8): (20, 100) on the Crossing map.
pub const SPAWN_PAD_A: (f32, f32) = (20.0, 100.0);
/// Team B spawn pad center (spec §8): (180, 100) on the Crossing map.
pub const SPAWN_PAD_B: (f32, f32) = (180.0, 100.0);

/// Team A spawn pad center for the autonomous battle (issue #64): (90, 100),
/// 20 m from Team B's pad — inside weapon range of skirmishers (30 m) at
/// spawn, so the engagement starts immediately and resolves instead of
/// degenerating into a same-speed mutual chase across the map.
pub const AUTONOMOUS_PAD_A: (f32, f32) = (90.0, 100.0);
/// Team B spawn pad center for the autonomous battle (issue #64): (110, 100).
pub const AUTONOMOUS_PAD_B: (f32, f32) = (110.0, 100.0);

/// The Crossing scenario's strategic region graph (ADR-0006 §1; issue #106):
/// three circle regions — the west approach, the chokepoint lane, and the
/// east approach — with supply-route edges through the chokepoint. Static
/// scenario content, canonical-hashed as content identity like the map.
#[must_use]
pub fn crossing_region_graph() -> RegionGraph {
    RegionGraph {
        version: REGION_GRAPH_VERSION,
        capture_ticks: DEFAULT_CAPTURE_TICKS,
        regions: vec![
            Region {
                id: RegionId(1),
                center: SPAWN_PAD_A,
                radius_m: 20.0,
                name: "West approach".to_owned(),
            },
            Region {
                id: RegionId(2),
                center: (100.0, 100.0),
                radius_m: 45.0,
                name: "Chokepoint".to_owned(),
            },
            Region {
                id: RegionId(3),
                center: SPAWN_PAD_B,
                radius_m: 20.0,
                name: "East approach".to_owned(),
            },
        ],
        edges: vec![
            RegionEdge {
                a: RegionId(1),
                b: RegionId(2),
                supply_route: true,
                capacity: 10,
            },
            RegionEdge {
                a: RegionId(2),
                b: RegionId(3),
                supply_route: true,
                capacity: 10,
            },
        ],
    }
}

/// Builds the battle world over the Crossing map with the slice roster and
/// region graph.
#[must_use]
pub fn battle_world() -> BattleWorld {
    BattleWorld::new(
        &crossing_map(),
        1.0,
        0.5,
        TickRate::DEFAULT.ticks_per_second(),
        SCENARIO_PLANNER_BUDGET,
        slice_roster(),
        crossing_region_graph(),
    )
    .expect("Crossing scenario content validates")
}

/// Registers the battle systems on a runner and returns the shared world.
pub fn setup_battle(runner: &mut SimulationRunner<CommandPayload>) -> SharedBattleWorld {
    register_battle_systems(runner, battle_world())
}

/// Registers the battle systems in the autonomous stance (issue #64): units
/// acquire, approach, and engage without any per-unit commands.
pub fn setup_autonomous_battle(runner: &mut SimulationRunner<CommandPayload>) -> SharedBattleWorld {
    let mut world = battle_world();
    world.set_autonomous(true);
    register_battle_systems(runner, world)
}

/// Spawns one team's 6 units (3 strikers + 3 skirmishers) on its spawn pad in
/// a fixed deterministic layout. Returns the unit IDs in spawn order
/// (strikers first — Team A's units therefore have the lowest IDs).
pub fn spawn_team(
    simulation: &mut Simulation<CommandPayload>,
    world: &SharedBattleWorld,
    team: u64,
    pad_center: (f32, f32),
) -> Vec<EntityId> {
    let defs = [
        "unit.striker",
        "unit.striker",
        "unit.striker",
        "unit.skirmisher",
        "unit.skirmisher",
        "unit.skirmisher",
    ];
    let mut ids = Vec::with_capacity(UNITS_PER_TEAM);
    for (index, def_id) in defs.iter().enumerate() {
        let x = pad_center.0 - 2.0 + 2.0 * (index % 3) as f32;
        let z = pad_center.1 - 1.0 + 2.0 * (index / 3) as f32;
        let id = world
            .borrow_mut()
            .spawn(simulation.entities_mut(), (x, z), def_id, team)
            .expect("spawn on the free pad");
        ids.push(id);
    }
    ids
}

/// The scripted command stream of the Crossing assault (spec §8): all
/// submitted before tick 1, applied at tick 1. Team A attack-moves all six
/// units to the chokepoint; Team B's strikers attack-move there too, its
/// skirmishers hold at (110, 100).
#[must_use]
pub fn crossing_assault_commands(
    ids_a: &[EntityId],
    ids_b: &[EntityId],
) -> Vec<CommandRequest<CommandPayload>> {
    let mut requests = Vec::with_capacity(12);
    let mut next = 1_u64;
    for &subject in ids_a {
        requests.push(CommandRequest {
            request_id: RequestId(next),
            actor: ActorId(TEAM_A),
            session: SessionId(0),
            tick: 1,
            subject: Some(subject),
            payload: CommandPayload::AttackMove {
                destination: (100.0, 100.0),
            },
        });
        next += 1;
    }
    for (index, &subject) in ids_b.iter().enumerate() {
        let payload = if index < 3 {
            CommandPayload::AttackMove {
                destination: (100.0, 100.0),
            }
        } else {
            CommandPayload::Move {
                destination: (110.0, 100.0),
            }
        };
        requests.push(CommandRequest {
            request_id: RequestId(next),
            actor: ActorId(TEAM_B),
            session: SessionId(0),
            tick: 1,
            subject: Some(subject),
            payload,
        });
        next += 1;
    }
    requests
}
