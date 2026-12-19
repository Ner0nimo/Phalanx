//! Strategic region graph (static scenario content) and territory control
//! state (ADR-0006 §1–§3; issues #14, #106).
//!
//! The region graph is static content, canonical-hashed as content identity
//! exactly like map geometry and the roster: it never changes during a
//! match. Strategic adjacency is deliberately separate from movement
//! reachability — edges are never consumed by pathfinding (§8.1).
//!
//! Runtime control state (control, capture progress, pending transitions) is
//! authoritative canonical state owned by [`crate::world::BattleWorld`].
//! Capture progress accumulates in `Phase::ApplyDamageAndDeath`; control
//! transitions apply in `Phase::UpdateTerritorySupplyVisibility` so all
//! territory facts of a tick are visible to later phases consistently
//! (ADR-0006 §2, §5).
//!
//! Contested is sticky per the ADR-0006 §2 rule letter: both actors present
//! sets `Contested` (progress frozen); the state then persists until a
//! capture completes — sole presence resumes progress from the frozen value
//! toward `Controlled`. No units present changes nothing (no decay).

use std::collections::BTreeMap;

use phalanx_core::hash::{
    CanonicalDecode, CanonicalError, CanonicalReader, CanonicalSerialize, CanonicalSink,
};
use phalanx_navigation::Map;

/// Schema version of the region-graph content format (ADR-0006 §1).
pub const REGION_GRAPH_VERSION: u32 = 1;

/// Placeholder default capture time (ADR-0006 §1: a balance value, not an
/// architecture commitment): 100 ticks = 5 s at the 20 Hz default tick rate.
pub const DEFAULT_CAPTURE_TICKS: u32 = 100;

/// A stable region identifier (ADR-0006 §1: stable IDs, authoring-order
/// independent).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct RegionId(pub u32);

impl CanonicalSerialize for RegionId {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        sink.write_u32(self.0);
    }
}

impl CanonicalDecode for RegionId {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        Ok(Self(reader.read_u32()?))
    }
}

/// A strategic region: a circle on the `(x, z)` ground plane (ADR-0006 §1;
/// circles chosen over polygons for a minimal validation surface).
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Stable identifier.
    pub id: RegionId,
    /// Center in meters.
    pub center: (f32, f32),
    /// Radius in meters; a unit is inside when its squared distance to the
    /// center is `<= radius²` (inclusive boundary, ADR-0006 §1).
    pub radius_m: f32,
    /// Display name (presentation only).
    pub name: String,
}

/// A strategic adjacency edge (ADR-0006 §1). Edges express strategic
/// adjacency only; `supply_route` marks edges the supply network (#107) may
/// use, and `capacity` is that network's static bottleneck value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionEdge {
    /// One endpoint.
    pub a: RegionId,
    /// The other endpoint.
    pub b: RegionId,
    /// Whether this edge is a supply route (#107).
    pub supply_route: bool,
    /// Static route capacity in abstract supply units (#107).
    pub capacity: u32,
}

/// The static region graph of a scenario (ADR-0006 §1).
#[derive(Clone, Debug, PartialEq)]
pub struct RegionGraph {
    /// Content schema version.
    pub version: u32,
    /// Ticks of sole presence required to capture a region.
    pub capture_ticks: u32,
    /// Regions; authoring order never affects behavior (all iteration is
    /// sorted by [`RegionId`]).
    pub regions: Vec<Region>,
    /// Strategic adjacency edges; the unordered endpoint pair is unique.
    pub edges: Vec<RegionEdge>,
}

/// Structured region-graph validation failures (trust boundary: scenario
/// content is untrusted input, AGENTS.md).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RegionGraphError {
    /// Unknown content schema version.
    UnsupportedVersion(u32),
    /// `capture_ticks` must be at least 1.
    InvalidCaptureTicks,
    /// Two regions share an id.
    DuplicateRegionId(RegionId),
    /// A region radius must be positive.
    InvalidRadius(RegionId),
    /// A region circle extends outside the map bounds.
    RegionOutOfBounds(RegionId),
    /// An edge references the same region twice.
    SelfLoop(RegionId),
    /// An edge references a region that does not exist.
    UnknownRegion(RegionId),
    /// Two edges connect the same unordered endpoint pair.
    DuplicateEdge(RegionId, RegionId),
}

impl std::fmt::Display for RegionGraphError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported region graph version {version}")
            }
            Self::InvalidCaptureTicks => formatter.write_str("capture_ticks must be >= 1"),
            Self::DuplicateRegionId(id) => write!(formatter, "duplicate region id {}", id.0),
            Self::InvalidRadius(id) => {
                write!(formatter, "region {} has a non-positive radius", id.0)
            }
            Self::RegionOutOfBounds(id) => {
                write!(formatter, "region {} extends outside the map bounds", id.0)
            }
            Self::SelfLoop(id) => write!(formatter, "region {} has a self-loop edge", id.0),
            Self::UnknownRegion(id) => write!(formatter, "edge references unknown region {}", id.0),
            Self::DuplicateEdge(a, b) => {
                write!(
                    formatter,
                    "duplicate edge between regions {} and {}",
                    a.0, b.0
                )
            }
        }
    }
}

impl std::error::Error for RegionGraphError {}

impl RegionGraph {
    /// The empty graph: no regions, no edges (worlds without territory
    /// content behave exactly as before, ADR-0006 §1).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            version: REGION_GRAPH_VERSION,
            capture_ticks: DEFAULT_CAPTURE_TICKS,
            regions: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Validates the graph against the map bounds at the content boundary
    /// (ADR-0006 §1): version, capture ticks, unique ids, positive radii,
    /// circles inside the map, and well-formed unique edges. Returns
    /// structured errors; invalid content is never partially activated.
    pub fn validate(&self, map: &Map) -> Result<(), RegionGraphError> {
        if self.version != REGION_GRAPH_VERSION {
            return Err(RegionGraphError::UnsupportedVersion(self.version));
        }
        if self.capture_ticks == 0 {
            return Err(RegionGraphError::InvalidCaptureTicks);
        }
        for (index, region) in self.regions.iter().enumerate() {
            if self.regions[..index]
                .iter()
                .any(|other| other.id == region.id)
            {
                return Err(RegionGraphError::DuplicateRegionId(region.id));
            }
            if region.radius_m <= 0.0 {
                return Err(RegionGraphError::InvalidRadius(region.id));
            }
            let (cx, cz) = region.center;
            let r = region.radius_m;
            if cx - r < 0.0 || cx + r > map.width_m || cz - r < 0.0 || cz + r > map.depth_m {
                return Err(RegionGraphError::RegionOutOfBounds(region.id));
            }
        }
        for (index, edge) in self.edges.iter().enumerate() {
            if edge.a == edge.b {
                return Err(RegionGraphError::SelfLoop(edge.a));
            }
            for id in [edge.a, edge.b] {
                if !self.regions.iter().any(|region| region.id == id) {
                    return Err(RegionGraphError::UnknownRegion(id));
                }
            }
            let pair = ordered_pair(edge.a, edge.b);
            if self.edges[..index]
                .iter()
                .any(|other| ordered_pair(other.a, other.b) == pair)
            {
                return Err(RegionGraphError::DuplicateEdge(edge.a, edge.b));
            }
        }
        Ok(())
    }

    /// The region with `id`, if present.
    #[must_use]
    pub fn region(&self, id: RegionId) -> Option<&Region> {
        self.regions.iter().find(|region| region.id == id)
    }

    /// Regions sorted by id (deterministic iteration regardless of
    /// authoring order).
    #[must_use]
    pub fn sorted_regions(&self) -> Vec<&Region> {
        let mut regions: Vec<&Region> = self.regions.iter().collect();
        regions.sort_by_key(|region| region.id);
        regions
    }

    /// Edges sorted by their ordered endpoint pair (deterministic
    /// iteration regardless of authoring order).
    #[must_use]
    pub fn sorted_edges(&self) -> Vec<&RegionEdge> {
        let mut edges: Vec<&RegionEdge> = self.edges.iter().collect();
        edges.sort_by_key(|edge| ordered_pair(edge.a, edge.b));
        edges
    }

    /// Neighbor region ids of `id`, ascending (machine-readable query,
    /// ADR-0006 §6).
    #[must_use]
    pub fn neighbors(&self, id: RegionId) -> Vec<RegionId> {
        let mut neighbors: Vec<RegionId> = self
            .edges
            .iter()
            .filter_map(|edge| {
                if edge.a == id {
                    Some(edge.b)
                } else if edge.b == id {
                    Some(edge.a)
                } else {
                    None
                }
            })
            .collect();
        neighbors.sort();
        neighbors
    }
}

/// The unordered endpoint pair of an edge, for unique-pair checks and
/// deterministic ordering.
#[must_use]
pub fn ordered_pair(a: RegionId, b: RegionId) -> (RegionId, RegionId) {
    if a <= b { (a, b) } else { (b, a) }
}

impl CanonicalSerialize for RegionGraph {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        sink.write_u32(self.version);
        sink.write_u32(self.capture_ticks);
        let regions = self.sorted_regions();
        sink.write_u32(regions.len() as u32);
        for region in regions {
            region.id.write_canonical(sink);
            region.center.write_canonical(sink);
            sink.write_u32(region.radius_m.to_bits());
            region.name.write_canonical(sink);
        }
        let edges = self.sorted_edges();
        sink.write_u32(edges.len() as u32);
        for edge in edges {
            let (a, b) = ordered_pair(edge.a, edge.b);
            a.write_canonical(sink);
            b.write_canonical(sink);
            edge.supply_route.write_canonical(sink);
            sink.write_u32(edge.capacity);
        }
    }
}

/// Authoritative control state of a region (ADR-0006 §2).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegionControl {
    /// No actor controls the region.
    Neutral,
    /// Both actors are present; capture progress is frozen.
    Contested,
    /// The given team controls the region.
    Controlled(u64),
}

impl CanonicalSerialize for RegionControl {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        match self {
            Self::Neutral => sink.write_u32(0),
            Self::Contested => sink.write_u32(1),
            Self::Controlled(team) => {
                sink.write_u32(2);
                sink.write_u64(*team);
            }
        }
    }
}

impl CanonicalDecode for RegionControl {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        match reader.read_u32()? {
            0 => Ok(Self::Neutral),
            1 => Ok(Self::Contested),
            2 => Ok(Self::Controlled(reader.read_u64()?)),
            other => Err(CanonicalError::UnknownTag(other)),
        }
    }
}

/// Capture progress of a region (ADR-0006 §2): the leading team and the
/// accumulated ticks of sole presence.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CaptureProgress {
    /// The team currently accumulating progress, if any.
    pub leading_team: Option<u64>,
    /// Accumulated ticks of sole presence by the leading team.
    pub ticks: u32,
}

impl CanonicalSerialize for CaptureProgress {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        self.leading_team.write_canonical(sink);
        sink.write_u32(self.ticks);
    }
}

impl CanonicalDecode for CaptureProgress {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        Ok(Self {
            leading_team: CanonicalDecode::read_canonical(reader)?,
            ticks: reader.read_u32()?,
        })
    }
}

/// A control transition scheduled in `ApplyDamageAndDeath` and applied in
/// `UpdateTerritorySupplyVisibility` of the same tick (ADR-0006 §2). Always
/// empty at tick boundaries; encoded anyway so no behavior-relevant state is
/// untracked (ADR-0009 §3).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PendingTransition {
    /// The region is captured by the given team.
    Capture(u64),
    /// The region becomes contested.
    Contested,
}

impl CanonicalSerialize for PendingTransition {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        match self {
            Self::Capture(team) => {
                sink.write_u32(0);
                sink.write_u64(*team);
            }
            Self::Contested => sink.write_u32(1),
        }
    }
}

impl CanonicalDecode for PendingTransition {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        match reader.read_u32()? {
            0 => Ok(Self::Capture(reader.read_u64()?)),
            1 => Ok(Self::Contested),
            other => Err(CanonicalError::UnknownTag(other)),
        }
    }
}

/// Authoritative territory runtime state (ADR-0006 §2, §5): canonical,
/// covered by checkpoint digests, snapshots, and replays.
#[derive(Clone, Debug, Default)]
pub struct TerritoryState {
    /// Control per region; absent means [`RegionControl::Neutral`].
    pub control: BTreeMap<RegionId, RegionControl>,
    /// Capture progress per region; absent means no progress.
    pub progress: BTreeMap<RegionId, CaptureProgress>,
    /// Transitions scheduled this tick, applied in the territory phase.
    pub pending: BTreeMap<RegionId, PendingTransition>,
}

impl TerritoryState {
    /// The control of a region (absent means neutral).
    #[must_use]
    pub fn control_of(&self, id: RegionId) -> RegionControl {
        self.control
            .get(&id)
            .copied()
            .unwrap_or(RegionControl::Neutral)
    }

    /// The capture progress of a region (absent means none).
    #[must_use]
    pub fn progress_of(&self, id: RegionId) -> CaptureProgress {
        self.progress.get(&id).copied().unwrap_or_default()
    }
}

impl CanonicalSerialize for TerritoryState {
    fn write_canonical(&self, sink: &mut dyn CanonicalSink) {
        self.control
            .iter()
            .map(|(id, control)| (*id, *control))
            .collect::<Vec<_>>()
            .write_canonical(sink);
        self.progress
            .iter()
            .map(|(id, progress)| (*id, *progress))
            .collect::<Vec<_>>()
            .write_canonical(sink);
        self.pending
            .iter()
            .map(|(id, transition)| (*id, *transition))
            .collect::<Vec<_>>()
            .write_canonical(sink);
    }
}

impl CanonicalDecode for TerritoryState {
    fn read_canonical(reader: &mut CanonicalReader<'_>) -> Result<Self, CanonicalError> {
        let control: Vec<(RegionId, RegionControl)> = CanonicalDecode::read_canonical(reader)?;
        let progress: Vec<(RegionId, CaptureProgress)> = CanonicalDecode::read_canonical(reader)?;
        let pending: Vec<(RegionId, PendingTransition)> = CanonicalDecode::read_canonical(reader)?;
        Ok(Self {
            control: control.into_iter().collect(),
            progress: progress.into_iter().collect(),
            pending: pending.into_iter().collect(),
        })
    }
}

/// A machine-readable view of one region's state (ADR-0006 §6 query).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RegionStateView {
    /// Current control state.
    pub control: RegionControl,
    /// Accumulated capture ticks of the leading team.
    pub capture_progress: u32,
    /// The team accumulating progress, if any.
    pub leading_team: Option<u64>,
}
