//! Territory tests (issue #106; ADR-0006 §2–§3, §7 acceptance scenarios):
//! capture at the rule-derived tick, contest freeze/resume, strategic
//! adjacency vs. movement reachability, derived front lines, simultaneous
//! transition ordering, content validation, and replay/snapshot determinism
//! of region state.

use std::collections::BTreeMap;

use phalanx_core::command::{ActorId, CommandPayload, CommandRequest, RequestId, SessionId};
use phalanx_core::entity::EntityId;
use phalanx_core::hash::{Digest, canonical_digest};
use phalanx_core::replay::{ReplayRecorder, replay_recording};
use phalanx_core::simulation::{SimulationRunner, TickRate};
use phalanx_navigation::{Map, OrderStatus};

use phalanx_game::territory::REGION_GRAPH_VERSION;
use phalanx_game::{
    BattleEvent, BattleWorld, Region, RegionControl, RegionEdge, RegionGraph, RegionGraphError,
    RegionId, SharedBattleWorld, TEAM_A, TEAM_B, extract_snapshot, register_battle_systems,
    slice_roster,
};

const SEED: u64 = 0x7E44_0106;
const TICK_RATE: u32 = 20;

fn test_map() -> Map {
    Map {
        width_m: 200.0,
        depth_m: 200.0,
        obstacles: Vec::new(),
    }
}

fn region(id: u32, x: f32, z: f32, radius_m: f32) -> Region {
    Region {
        id: RegionId(id),
        center: (x, z),
        radius_m,
        name: format!("region {id}"),
    }
}

fn edge(a: u32, b: u32) -> RegionEdge {
    RegionEdge {
        a: RegionId(a),
        b: RegionId(b),
        supply_route: true,
        capacity: 10,
    }
}

fn make_graph(capture_ticks: u32, regions: Vec<Region>, edges: Vec<RegionEdge>) -> RegionGraph {
    RegionGraph {
        version: REGION_GRAPH_VERSION,
        capture_ticks,
        regions,
        edges,
    }
}

fn fixture_world(region_graph: RegionGraph) -> BattleWorld {
    BattleWorld::new(
        &test_map(),
        1.0,
        0.5,
        TICK_RATE,
        64,
        slice_roster(),
        region_graph,
    )
    .expect("fixture content validates")
}

fn runner_with(world: BattleWorld) -> (SimulationRunner<CommandPayload>, SharedBattleWorld) {
    let mut runner = SimulationRunner::new(TickRate::DEFAULT, SEED);
    let shared = register_battle_systems(&mut runner, world);
    (runner, shared)
}

fn spawn(
    runner: &mut SimulationRunner<CommandPayload>,
    world: &SharedBattleWorld,
    position: (f32, f32),
    team: u64,
) -> EntityId {
    world
        .borrow_mut()
        .spawn(
            runner.simulation_mut().entities_mut(),
            position,
            "unit.striker",
            team,
        )
        .expect("spawn on the free map")
}

fn move_command(
    unit: EntityId,
    team: u64,
    tick: u64,
    destination: (f32, f32),
) -> CommandRequest<CommandPayload> {
    CommandRequest {
        request_id: RequestId(1),
        actor: ActorId(team),
        session: SessionId(0),
        tick,
        subject: Some(unit),
        payload: CommandPayload::Move { destination },
    }
}

fn captures(world: &BattleWorld) -> Vec<(RegionId, u64, u64)> {
    world
        .events
        .iter()
        .filter_map(|event| match event {
            BattleEvent::RegionCaptured { region, team, tick } => Some((*region, *team, *tick)),
            _ => None,
        })
        .collect()
}

/// ADR-0006 §7 scenario 1: sole presence for `capture_ticks` ticks captures
/// the region at the rule-derived tick. Rule trace: the first presence tick
/// sets the leading team with progress 0; each further tick adds 1; the
/// capture applies in the territory phase of the tick where progress reaches
/// `capture_ticks` — i.e. tick `1 + capture_ticks` when presence starts at
/// tick 1.
#[test]
fn capture_completes_at_the_rule_derived_tick() {
    let capture_ticks = 10;
    let graph = make_graph(capture_ticks, vec![region(1, 100.0, 100.0, 20.0)], vec![]);
    let (mut runner, world) = runner_with(fixture_world(graph));
    spawn(&mut runner, &world, (100.0, 100.0), TEAM_A);

    runner.advance_ticks(capture_ticks as u64).expect("ticks");
    {
        let world = world.borrow();
        assert!(
            captures(&world).is_empty(),
            "no capture before the rule-derived tick"
        );
        assert_eq!(world.region_control(RegionId(1)), RegionControl::Neutral);
        let state = world.region_state(RegionId(1)).expect("region exists");
        assert_eq!(state.capture_progress, capture_ticks - 1);
        assert_eq!(state.leading_team, Some(TEAM_A));
    }

    runner.step_tick().expect("tick 11");
    let world = world.borrow();
    assert_eq!(
        captures(&world),
        vec![(RegionId(1), TEAM_A, 1 + capture_ticks as u64)],
        "capture applies in the territory phase of the rule-derived tick"
    );
    assert_eq!(
        world.region_control(RegionId(1)),
        RegionControl::Controlled(TEAM_A)
    );
    let state = world.region_state(RegionId(1)).expect("region exists");
    assert_eq!(state.capture_progress, 0, "progress resets on capture");
    assert_eq!(state.leading_team, None);
}

/// ADR-0006 §7 scenario 2: both teams present freeze progress and set
/// `Contested`; sole presence afterwards resumes from the frozen value (no
/// reset, no decay).
#[test]
fn contest_freezes_progress_and_sole_presence_resumes_it() {
    let capture_ticks = 6;
    let graph = make_graph(capture_ticks, vec![region(1, 100.0, 100.0, 10.0)], vec![]);
    let (mut runner, world) = runner_with(fixture_world(graph));
    spawn(&mut runner, &world, (100.0, 100.0), TEAM_A);

    runner.advance_ticks(3).expect("3 ticks");
    assert_eq!(
        world
            .borrow()
            .region_state(RegionId(1))
            .expect("state")
            .capture_progress,
        2
    );

    // Team B enters the region: contested from this tick, progress frozen.
    let b = spawn(&mut runner, &world, (109.0, 100.0), TEAM_B);
    runner.advance_ticks(2).expect("2 contested ticks");
    {
        let world = world.borrow();
        assert_eq!(world.region_control(RegionId(1)), RegionControl::Contested);
        assert_eq!(
            world
                .region_state(RegionId(1))
                .expect("state")
                .capture_progress,
            2,
            "progress is frozen while contested"
        );
        assert!(captures(&world).is_empty());
    }

    // Team B moves out; sole presence resumes from the frozen value.
    let target_tick = runner.simulation().tick() + 1;
    runner
        .submit_command(move_command(b, TEAM_B, target_tick, (150.0, 100.0)))
        .expect("move accepted");
    let mut resumed = false;
    for _ in 0..60 {
        runner.step_tick().expect("tick");
        let world = world.borrow();
        let b_position = world.movement.unit(b).expect("b lives").position;
        let dx = b_position.0 - 100.0;
        let dz = b_position.1 - 100.0;
        if dx * dx + dz * dz > 100.0 {
            // First tick with B outside: progress resumes from the frozen 2.
            assert_eq!(
                world
                    .region_state(RegionId(1))
                    .expect("state")
                    .capture_progress,
                3,
                "sole presence resumes from the frozen value, not a reset"
            );
            resumed = true;
            break;
        }
    }
    assert!(resumed, "B leaves the region within the tick bound");

    // The capture then completes for Team A.
    for _ in 0..20 {
        if !captures(&world.borrow()).is_empty() {
            break;
        }
        runner.step_tick().expect("tick");
    }
    let world = world.borrow();
    let captured = captures(&world);
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].1, TEAM_A);
    assert_eq!(
        world.region_control(RegionId(1)),
        RegionControl::Controlled(TEAM_A)
    );
}

/// ADR-0006 §7 scenario 3: strategic adjacency does not imply movement
/// reachability — the strategic query returns the edge while pathfinding
/// fails across a fully blocking wall.
#[test]
fn strategic_adjacency_does_not_imply_reachability() {
    let mut map = test_map();
    map.obstacles.push(phalanx_navigation::Obstacle {
        min: (100.0, 0.0),
        max: (102.0, 200.0),
    });
    let graph = make_graph(
        100,
        vec![region(1, 50.0, 100.0, 20.0), region(2, 150.0, 100.0, 20.0)],
        vec![edge(1, 2)],
    );
    let world = BattleWorld::new(&map, 1.0, 0.5, TICK_RATE, 64, slice_roster(), graph)
        .expect("fixture validates");
    let (mut runner, world) = runner_with(world);

    assert_eq!(
        world.borrow().region_neighbors(RegionId(1)),
        vec![RegionId(2)],
        "the strategic query returns the adjacency"
    );

    let unit = spawn(&mut runner, &world, (50.0, 100.0), TEAM_A);
    let target_tick = runner.simulation().tick() + 1;
    runner
        .submit_command(move_command(unit, TEAM_A, target_tick, (150.0, 100.0)))
        .expect("move accepted");
    let mut failed = false;
    for _ in 0..50 {
        runner.step_tick().expect("tick");
        if matches!(
            world.borrow().movement.order_status(unit),
            Some(OrderStatus::Failed(_))
        ) {
            failed = true;
            break;
        }
    }
    assert!(
        failed,
        "pathfinding fails across the wall while the regions stay strategically adjacent"
    );
}

/// Simultaneous captures apply in ascending region-id order (explicit stable
/// tie-breaking), front lines are derived and track ownership, and the
/// render snapshot exposes region control (issue #106 acceptance criteria).
#[test]
fn simultaneous_captures_are_ordered_and_front_lines_are_derived() {
    let capture_ticks = 4;
    let graph = make_graph(
        capture_ticks,
        vec![region(1, 50.0, 100.0, 15.0), region(2, 150.0, 100.0, 15.0)],
        vec![edge(1, 2)],
    );
    let (mut runner, world) = runner_with(fixture_world(graph));
    spawn(&mut runner, &world, (50.0, 100.0), TEAM_A);
    spawn(&mut runner, &world, (150.0, 100.0), TEAM_B);

    runner.advance_ticks(3).expect("3 ticks");
    assert!(
        world.borrow().front_edges().is_empty(),
        "neutral regions produce no front edges"
    );

    runner.advance_ticks(2).expect("capture ticks");
    let world = world.borrow();
    assert_eq!(
        captures(&world),
        vec![
            (RegionId(1), TEAM_A, 1 + capture_ticks as u64),
            (RegionId(2), TEAM_B, 1 + capture_ticks as u64),
        ],
        "simultaneous transitions apply in ascending region-id order"
    );
    assert_eq!(
        world.front_edges(),
        vec![(RegionId(1), RegionId(2))],
        "the front line is derived from control and changes with ownership"
    );
    assert_eq!(
        world.region_state(RegionId(1)).expect("state").control,
        RegionControl::Controlled(TEAM_A)
    );
    assert_eq!(world.region_neighbors(RegionId(2)), vec![RegionId(1)]);

    let snapshot = extract_snapshot(&world, &test_map(), runner.simulation().tick());
    assert_eq!(snapshot.regions.len(), 2);
    assert_eq!(snapshot.regions[0].controlling_team, Some(TEAM_A));
    assert_eq!(snapshot.regions[1].controlling_team, Some(TEAM_B));
    assert!(!snapshot.regions[0].contested);
}

/// A contested endpoint makes an edge a front edge (ADR-0006 §3).
#[test]
fn contested_endpoint_is_a_front_edge() {
    let capture_ticks = 4;
    let graph = make_graph(
        capture_ticks,
        vec![region(1, 50.0, 100.0, 15.0), region(2, 150.0, 100.0, 15.0)],
        vec![edge(1, 2)],
    );
    let (mut runner, world) = runner_with(fixture_world(graph));
    spawn(&mut runner, &world, (50.0, 100.0), TEAM_A);
    runner
        .advance_ticks(1 + capture_ticks as u64)
        .expect("capture ticks");
    assert_eq!(
        world.borrow().region_control(RegionId(1)),
        RegionControl::Controlled(TEAM_A)
    );
    assert!(world.borrow().front_edges().is_empty());

    // Both teams enter region 2: contested, so the edge becomes a front.
    spawn(&mut runner, &world, (145.0, 100.0), TEAM_A);
    spawn(&mut runner, &world, (155.0, 100.0), TEAM_B);
    runner.step_tick().expect("contested tick");
    let world = world.borrow();
    assert_eq!(world.region_control(RegionId(2)), RegionControl::Contested);
    assert_eq!(world.front_edges(), vec![(RegionId(1), RegionId(2))]);
    let snapshot = extract_snapshot(&world, &test_map(), runner.simulation().tick());
    assert!(snapshot.regions[1].contested);
    assert_eq!(snapshot.regions[1].controlling_team, None);
}

/// Content-boundary validation (ADR-0006 §1): invalid graphs are rejected
/// with structured errors, never partially activated.
#[test]
fn invalid_region_graphs_are_rejected_with_structured_errors() {
    let map = test_map();
    let valid_region = region(1, 100.0, 100.0, 20.0);
    let build =
        |graph: RegionGraph| BattleWorld::new(&map, 1.0, 0.5, TICK_RATE, 64, slice_roster(), graph);

    let mut bad = make_graph(100, vec![valid_region.clone()], vec![]);
    bad.version = 99;
    assert_eq!(
        build(bad).unwrap_err(),
        RegionGraphError::UnsupportedVersion(99)
    );

    assert_eq!(
        build(make_graph(0, vec![valid_region.clone()], vec![])).unwrap_err(),
        RegionGraphError::InvalidCaptureTicks
    );

    assert_eq!(
        build(make_graph(
            100,
            vec![valid_region.clone(), region(1, 50.0, 50.0, 10.0)],
            vec![]
        ))
        .unwrap_err(),
        RegionGraphError::DuplicateRegionId(RegionId(1))
    );

    assert_eq!(
        build(make_graph(100, vec![region(1, 100.0, 100.0, 0.0)], vec![])).unwrap_err(),
        RegionGraphError::InvalidRadius(RegionId(1))
    );

    assert_eq!(
        build(make_graph(100, vec![region(1, 10.0, 10.0, 20.0)], vec![])).unwrap_err(),
        RegionGraphError::RegionOutOfBounds(RegionId(1))
    );

    assert_eq!(
        build(make_graph(
            100,
            vec![valid_region.clone()],
            vec![edge(1, 1)]
        ))
        .unwrap_err(),
        RegionGraphError::SelfLoop(RegionId(1))
    );

    assert_eq!(
        build(make_graph(
            100,
            vec![valid_region.clone()],
            vec![edge(1, 99)]
        ))
        .unwrap_err(),
        RegionGraphError::UnknownRegion(RegionId(99))
    );

    assert_eq!(
        build(make_graph(
            100,
            vec![valid_region.clone(), region(2, 50.0, 100.0, 10.0)],
            vec![edge(1, 2), edge(2, 1)]
        ))
        .unwrap_err(),
        RegionGraphError::DuplicateEdge(RegionId(2), RegionId(1))
    );

    assert!(
        build(make_graph(
            100,
            vec![valid_region.clone(), region(2, 50.0, 100.0, 10.0)],
            vec![edge(1, 2)]
        ))
        .is_ok(),
        "a valid graph is accepted"
    );
}

/// The region graph content digest is authoring-order independent
/// (deterministic canonical encoding, ADR-0006 §1).
#[test]
fn region_graph_digest_is_authoring_order_independent() {
    let first = make_graph(
        100,
        vec![region(1, 50.0, 100.0, 15.0), region(2, 150.0, 100.0, 15.0)],
        vec![edge(1, 2)],
    );
    let second = make_graph(
        100,
        vec![region(2, 150.0, 100.0, 15.0), region(1, 50.0, 100.0, 15.0)],
        vec![edge(2, 1)],
    );
    assert_eq!(
        canonical_digest(&first),
        canonical_digest(&second),
        "authoring order never affects content identity"
    );
}

/// Replay fixture: one region captured by Team A, one neutral region, one edge.
fn replay_fixture_graph() -> RegionGraph {
    make_graph(
        4,
        vec![region(1, 100.0, 100.0, 20.0), region(2, 50.0, 100.0, 15.0)],
        vec![edge(1, 2)],
    )
}

fn replay_content() -> BTreeMap<String, Digest> {
    BTreeMap::from([
        ("map".to_owned(), canonical_digest(&test_map())),
        ("roster".to_owned(), slice_roster().digest()),
        (
            "regions".to_owned(),
            canonical_digest(&replay_fixture_graph()),
        ),
    ])
}

/// The replay setup: identical registration and spawn order, so entity IDs
/// match the recorded run.
fn replay_setup(runner: &mut SimulationRunner<CommandPayload>) {
    let world = register_battle_systems(runner, fixture_world(replay_fixture_graph()));
    spawn(runner, &world, (100.0, 100.0), TEAM_A);
}

/// ADR-0006 §5 and issue #106 acceptance: replay and snapshot/restore
/// reproduce identical region state and events.
#[test]
fn replay_and_snapshot_restore_reproduce_region_state() {
    // Record 10 ticks: the capture completes at tick 1 + capture_ticks.
    let mut recorder = ReplayRecorder::new(TickRate::DEFAULT, SEED);
    for (name, digest) in replay_content() {
        recorder.push_content_digest(&name, digest);
    }
    replay_setup(recorder.runner_mut());
    recorder.advance_ticks(10).expect("10 ticks");
    let recording = recorder.finish();

    let report =
        replay_recording(&recording, 10, &replay_content(), replay_setup).expect("replay succeeds");
    assert_eq!(
        report.first_divergent_tick(),
        None,
        "replay is hash-identical"
    );
    assert_eq!(report.tick_hashes(), recording.tick_hashes());

    // Snapshot mid-run, diverge, restore, and continue identically.
    let mut runner = SimulationRunner::new(TickRate::DEFAULT, SEED);
    replay_setup(&mut runner);
    runner.advance_ticks(3).expect("3 ticks");
    let snapshot = runner.snapshot();
    let digest_at_3 = runner.canonical_digest();
    runner.advance_ticks(7).expect("7 more ticks");
    runner.restore_snapshot(&snapshot).expect("restore");
    assert_eq!(
        runner.canonical_digest(),
        digest_at_3,
        "region state round-trips through the snapshot exactly"
    );
    runner.advance_ticks(7).expect("7 ticks after restore");
    assert_eq!(
        runner.tick_hashes(),
        &recording.tick_hashes()[..10],
        "hashes after the restore match the uninterrupted run"
    );
}
