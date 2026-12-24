// SPDX-License-Identifier: CC0-1.0

//! Data lineage NODES: the graph a PROCESSED lineage event contributes to, the historical
//! versions each node keeps, and the one lookup every node operation resolves an
//! identifier with.
//!
//! A posted OpenLineage run event is a report about one RUN: the job the run belongs to,
//! the run itself, and the datasets that run read and wrote
//! ([`super::RunEventSummary`]). PROCESSING that event is what turns the report into the
//! graph the lineage operations serve — one node per thing the event names, carrying the
//! neighbours the event states.
//!
//! The graph the event states is `dataset -> job RUN -> dataset`: the datasets one
//! execution read are upstream of that RUN and the ones it wrote are downstream of it, so a
//! dataset's own neighbour is the run that read or wrote it and a walk from a dataset
//! reaches the execution that produced it. The JOB node stands ABOVE its runs rather than
//! between the datasets: it reports the datasets the run it was told about read and wrote,
//! which is the job-level summary of the same report, and is what a graph query's relation
//! is stated at ([`super::job_of_run`]).
//!
//! A node is VERSIONED by the instant of the event that touched it: a later event naming
//! the same thing at a later instant adds another version rather than replacing the node,
//! and that sequence of versions is the node's history ("Lists the history of the specified
//! data lineage node", smithy_query query="doc" shape="ListLineageNodeHistoryOutput").
//! Every version of one node shares that node's `LineageNodeId` and differs by its
//! `eventTimestamp` — exactly the pair a `LineageNodeReference` names one version with
//! (smithy_query shape="LineageNodeReference"), which is why a node stands at ONE version
//! per instant and a further event about an instant it already stands at is a further report
//! ABOUT that instant: the version there states what every one of those events reported.
//!
//! A node that stands for one RUN is the exception, because of what it stands for: a run is
//! ONE execution, named by the `runId` its events repeat, and each further event about it
//! reports a later state of that same execution rather than another thing to version. So a
//! run node keeps ONE record, updated by every event about that run
//! ([`LineageNode::record_version`]).
//!
//! The nodes are materialised by the CLOCK, at the instant the posting event's processing
//! reaches its terminal status ([`super::settle_lineage_events`]), never by a read: a read
//! of the graph reports the nodes processing has already built, and builds none of its own.

use super::{date_time, Domain, LineageEvent, LineageName, RunEventSummary};
use std::collections::BTreeMap;

/// The type names of the nodes a processed OpenLineage run event contributes to.
///
/// A hand-written catalog: the lineage node TYPES are service-defined and the Smithy model
/// carries only the node shapes, so the names are written here, in the `amazon.datazone.`
/// namespace this service owns its own types in ([`super::SERVICE_FORM_TYPE_NAMESPACE`],
/// the prefix `FormTypeName`'s own pattern admits, smithy_query shape="FormTypeName").
/// There is one name per thing an OpenLineage run event reports: the datasets the run read
/// and wrote, the job, and the run itself.
pub const LINEAGE_NODE_TYPE_DATASET: &str = "amazon.datazone.DatasetLineageNodeType";
/// The type of the node the `job` an OpenLineage run event names contributes.
pub const LINEAGE_NODE_TYPE_JOB: &str = "amazon.datazone.JobLineageNodeType";
/// The type of the node the `run` an OpenLineage run event reports contributes.
pub const LINEAGE_NODE_TYPE_JOB_RUN: &str = "amazon.datazone.JobRunLineageNodeType";

/// The `EdgeDirection` members (model enum `com.amazonaws.datazone#EdgeDirection`:
/// DOWNSTREAM | UPSTREAM) — which side of a node's edges a call asks about.
pub const EDGE_DIRECTION_UPSTREAM: &str = "UPSTREAM";
/// The other member of that same enum.
pub const EDGE_DIRECTION_DOWNSTREAM: &str = "DOWNSTREAM";

/// The revision the managed DATASET node type stands at.
///
/// A node reports the revision of the MANAGED TYPE it is an instance of, and the managed
/// types are the service's own: each stands at whatever revision the service has taken it to,
/// which a node of that type then reports however old the node itself is. The model carries
/// no catalog of the managed node types (only the node shapes — smithy_query
/// query="operation" operation="GetLineageNode", member `typeRevision` targets `Revision`),
/// so the revisions are written here beside the type names they belong to
/// ([`LINEAGE_NODE_TYPE_DATASET`]), from the same source: the recorded wire, which serves a
/// dataset node's `typeRevision` as this value.
const LINEAGE_NODE_TYPE_DATASET_REVISION: &str = "5";

/// The revision the managed JOB node type stands at: the recorded wire serves a job node's
/// `typeRevision` as the type's first revision, so the service has not revised it.
const LINEAGE_NODE_TYPE_JOB_REVISION: &str = super::FIRST_REVISION;

/// The revision the managed JOB RUN node type stands at. No recording of this service serves
/// a job-run node's `typeRevision`, so it stands where a managed type the service has not
/// revised stands ([`super::FIRST_REVISION`]).
const LINEAGE_NODE_TYPE_JOB_RUN_REVISION: &str = super::FIRST_REVISION;

/// The `typeRevision` a node of the managed type `type_name` reports: the revision that
/// managed type stands at.
///
/// The one place the revision of a managed node type is resolved, so a node read, a node
/// history, a graph query and a search over the types cannot report one type at two
/// revisions. A name that is no managed node type of this service stands at the first
/// revision, which is where a type nothing has revised stands.
#[must_use]
pub fn lineage_node_type_revision(type_name: &str) -> &'static str {
    match type_name {
        LINEAGE_NODE_TYPE_DATASET => LINEAGE_NODE_TYPE_DATASET_REVISION,
        LINEAGE_NODE_TYPE_JOB => LINEAGE_NODE_TYPE_JOB_REVISION,
        LINEAGE_NODE_TYPE_JOB_RUN => LINEAGE_NODE_TYPE_JOB_RUN_REVISION,
        _ => super::FIRST_REVISION,
    }
}

/// The separator between the namespace and the name of a DATASET node's `sourceIdentifier`.
///
/// An OpenLineage dataset name is a namespace plus a name unique in it, and the service
/// names the dataset's node by those parts joined this way — the same way the namespaces
/// OpenLineage itself uses (`s3://bucket`, `postgres://host:port`) separate their parts.
const DATASET_SOURCE_IDENTIFIER_SEPARATOR: char = '/';

/// The separator between the namespace and the name of a JOB node's `sourceIdentifier`.
///
/// A job's alternate id is DOTTED where a dataset's is slashed: the identifier reads as one
/// dotted name, so a job namespace that itself contains `/` (as OpenLineage namespaces
/// normally do) still splits back into namespace and job name on the last separator.
const JOB_SOURCE_IDENTIFIER_SEPARATOR: char = '.';

/// The separator between a job's `sourceIdentifier` and the `runId` of one run of it.
///
/// A run is one execution OF a job, so its identifier EXTENDS the job's dotted identifier
/// rather than standing alone, and the extension is marked off from the job's own name.
const JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR: char = '/';

/// The most datasets of ONE side of a run event that its graph records.
///
/// The model bounds what a node reports its neighbours as at 100 per side
/// (`LineageNodeReferenceList`, length max 100 — smithy_query query="operation"
/// operation="GetLineageNode"), so a run event that lists more datasets on one side than a
/// node can report neighbours for has its graph recorded for the first 100 of them.
pub const MAX_LINEAGE_NEIGHBORS: usize = 100;

/// The most lineage nodes this emulator keeps in one domain.
///
/// A CHOSEN ceiling, not a published quota: one posted event may name as many datasets as
/// its payload holds, so the per-domain node map has to be bounded or a post loop grows the
/// emulator's heap without limit. Past it, an event still adds versions to the nodes the
/// domain already holds and contributes no new ones.
pub const MAX_LINEAGE_NODES_PER_DOMAIN: usize = 2_000;

/// The most historical versions this emulator keeps of ONE lineage node.
///
/// A CHOSEN ceiling, with the same reason as the node count: a producer may post events
/// about one job for as long as it runs. The NEWEST versions are the ones kept — a history
/// reader asks what has happened to a node lately — so the oldest is dropped when a new
/// version takes this node past the ceiling.
pub const MAX_LINEAGE_NODE_VERSIONS: usize = 100;

/// One stored lineage node: what it is, the identifier the events name it by, and every
/// version of it this domain holds.
#[derive(Debug, Clone)]
pub struct LineageNode {
    /// The node's `LineageNodeId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`] — the fixed-width
    /// alphanumeric body the model's `^[a-zA-Z0-9_-]{1,36}$` pattern admits (smithy_query
    /// shape="LineageNodeId"). Shared by every version of this node: a version is named by
    /// the id and the event instant together.
    pub id: String,
    pub domain_id: String,
    /// One of the [`LINEAGE_NODE_TYPE_DATASET`] … constants.
    pub type_name: String,
    /// The identifier the posted events name this node by: "the alternate ID of the data
    /// lineage node" (smithy_query query="doc" shape="LineageNodeItem"
    /// member="sourceIdentifier"), built by [`dataset_source_identifier`],
    /// [`job_source_identifier`] and [`job_run_source_identifier`] from what the event
    /// stated — one rule per node KIND.
    pub source_identifier: String,
    /// The name the event gave the thing this node stands for.
    pub name: Option<String>,
    /// When the FIRST event naming this node was processed, which is when the node came
    /// into being; every version of it reports this as its `createdAt`.
    pub created_at_ms: i64,
    pub created_by: String,
    /// The node's versions, keyed by the epoch-millisecond instant of the event each one
    /// came from and by that event's own identifier: a node gains ONE version per INSTANT
    /// an event names it at, and a later event stating an instant the node already stands at
    /// replaces the version there rather than adding a second one beside it — the pair
    /// (node id, `eventTimestamp`) is what a `LineageNodeReference` names one version of a
    /// node with (smithy_query shape="LineageNodeReference"), so that pair has to name
    /// exactly one. A `BTreeMap` keeps them in instant order, so a history reads in one
    /// stable order and a pagination token can resume from a key.
    pub versions: BTreeMap<(i64, String), LineageNodeVersion>,
}

impl LineageNode {
    /// Whether `identifier` addresses this node.
    ///
    /// "Both, a lineage node identifier generated by Amazon DataZone and a
    /// sourceIdentifier of the lineage node are supported" (smithy_query query="doc"
    /// shape="GetLineageNodeInput" member="identifier"), so a call reaches a node either by
    /// the id the service minted for it or by the identifier the events name it by. The one
    /// rule every node operation resolves an identifier with.
    ///
    /// A RUN is named by one more identifier, and by the same rule: OpenLineage requires a
    /// `runId` to be unique across runs, so that id names the run on its own as much as it
    /// does inside the job-qualified identifier the node reports, and both address the one
    /// run. Nothing else is named by a part of its identifier — a dataset's name is unique
    /// only inside the namespace the event stated it in, so the name alone names no node.
    #[must_use]
    pub fn addressed_by(&self, identifier: &str) -> bool {
        self.id == identifier
            || self.source_identifier == identifier
            || (self.type_name == LINEAGE_NODE_TYPE_JOB_RUN
                && self.name.as_deref() == Some(identifier))
    }

    /// This node at `version`, as the modelled `LineageNodeSummary` a history reports one
    /// version with.
    ///
    /// Every member is read off the stored node and the stored version, so two operations
    /// cannot describe one version differently.
    #[must_use]
    pub fn version_summary(
        &self,
        version: &LineageNodeVersion,
    ) -> crate::ops::types::LineageNodeSummary {
        crate::ops::types::LineageNodeSummary {
            domain_id: self.domain_id.clone(),
            id: self.id.clone(),
            type_name: self.type_name.clone(),
            type_revision: Some(lineage_node_type_revision(&self.type_name).to_string()),
            name: self.name.clone(),
            // An OpenLineage run event states no description for the things it names, so
            // there is none to report until something else describes the node.
            description: None,
            source_identifier: Some(self.source_identifier.clone()),
            event_timestamp: Some(date_time(version.event_timestamp_ms)),
            created_at: Some(date_time(self.created_at_ms)),
            created_by: Some(self.created_by.clone()),
            updated_at: Some(date_time(version.recorded_at_ms)),
            updated_by: Some(version.recorded_by.clone()),
        }
    }

    /// This node as the graph store holds it NOW: its newest version, the one a later event
    /// naming the node added last.
    ///
    /// A node's versions are its history, and the last of them is what it currently states —
    /// its edges included, since each version carries the neighbours the ones before it
    /// stated ([`Self::record_version`]). The one place a reader resolves "the node as it
    /// stands" from, so a graph query and a node read cannot disagree about it. `None` only
    /// for a node no event has contributed a version to.
    #[must_use]
    pub fn latest_version(&self) -> Option<&LineageNodeVersion> {
        self.versions.values().next_back()
    }

    /// This node as it stood at the whole second `at_secs`: the newest of its versions the
    /// posted events had reached by then, or `None` when every version of it came later —
    /// nothing was known about the node as of that instant.
    ///
    /// The comparison is at the WHOLE-SECOND resolution every instant this service reports is
    /// rendered in, which is the resolution a history's timestamp bounds select on too, so a
    /// caller asking for an instant an answer showed it addresses the version that answer
    /// described.
    ///
    /// A node that keeps ONE record reports that record at every instant: a run node holds
    /// the one execution it stands for, updated in place by each event about it
    /// ([`Self::record_version`]), so there is no earlier version of it left to report and a
    /// read as of an earlier instant still names the run it named then.
    #[must_use]
    pub fn version_as_of(&self, at_secs: i64) -> Option<&LineageNodeVersion> {
        let reached = self
            .versions
            .values()
            .rev()
            .find(|version| version.event_timestamp_ms.div_euclid(1000) <= at_secs);
        match reached {
            Some(version) => Some(version),
            None if self.keeps_one_version() => self.versions.values().next(),
            None => None,
        }
    }

    /// Whether this node keeps ONE record rather than a version per event: a node that
    /// stands for one RUN does, because each event about that run reports a later state of
    /// the same execution.
    #[must_use]
    fn keeps_one_version(&self) -> bool {
        self.type_name == LINEAGE_NODE_TYPE_JOB_RUN
    }

    /// This node at `version`, as the modelled `LineageNodeReference` that names ONE version
    /// of a node: its id and the event instant that version stands at (smithy_query
    /// shape="LineageNodeReference").
    #[must_use]
    pub fn version_reference(
        &self,
        version: &LineageNodeVersion,
    ) -> crate::ops::types::LineageNodeReference {
        crate::ops::types::LineageNodeReference {
            id: Some(self.id.clone()),
            event_timestamp: Some(date_time(version.event_timestamp_ms)),
        }
    }

    /// Record `version` on this node, and re-apply [`MAX_LINEAGE_NODE_VERSIONS`].
    ///
    /// A version states the neighbours its own event stated, and KEEPS what the version
    /// before it stated on a side that event said nothing about: an event reporting a later
    /// state of a run does not un-read what the run had read, while an event that does name
    /// a side is a fresh report of that side and replaces it — a dataset written again is
    /// written by the run that wrote it then, not by every run that ever did.
    ///
    /// One version per INSTANT: an event stating an instant this node already stands at is a
    /// further report ABOUT that instant, so the node keeps standing at one version there
    /// rather than at a second one the same `LineageNodeReference` would name — and that
    /// version states what EVERY event about that instant reported, so two runs that wrote
    /// one dataset at the same instant are both beside it. A node that keeps ONE record
    /// ([`Self::keeps_one_version`]) replaces that record instead: each event about one run
    /// reports a later state of the same execution, so the run stays one node with one
    /// current record of it.
    fn record_version(&mut self, mut version: LineageNodeVersion) {
        let key = (version.event_timestamp_ms, version.source_event_id.clone());
        let earlier = self
            .versions
            .iter()
            .rev()
            .find(|((instant, _), _)| *instant <= version.event_timestamp_ms)
            .map(|(_, earlier)| {
                (
                    earlier.upstream_node_ids.clone(),
                    earlier.downstream_node_ids.clone(),
                )
            });
        if let Some((upstream, downstream)) = earlier {
            inherit_neighbors(&mut version.upstream_node_ids, &upstream);
            inherit_neighbors(&mut version.downstream_node_ids, &downstream);
        }
        if self.keeps_one_version() {
            self.versions.clear();
        }
        // What was already stated AT this instant: the node stands at one version there, and
        // it states every report about that instant, so the version taking its place adds
        // the neighbours the earlier reports named instead of taking them off the node.
        let at_this_instant: Vec<LineageNodeVersion> = {
            let keys: Vec<(i64, String)> = self
                .versions
                .range((version.event_timestamp_ms, String::new())..)
                .take_while(|((instant, _), _)| *instant == version.event_timestamp_ms)
                .map(|(key, _)| key.clone())
                .collect();
            keys.iter()
                .filter_map(|key| self.versions.remove(key))
                .collect()
        };
        for stated in &at_this_instant {
            merge_neighbors(&mut version.upstream_node_ids, &stated.upstream_node_ids);
            merge_neighbors(&mut version.downstream_node_ids, &stated.downstream_node_ids);
        }
        self.versions.insert(key, version);
        while self.versions.len() > MAX_LINEAGE_NODE_VERSIONS {
            let Some(oldest) = self.versions.keys().next().cloned() else {
                break;
            };
            self.versions.remove(&oldest);
        }
    }
}

/// Add the neighbours `stated` names on one side to the ones this version already names
/// there, once each and up to the bound a node reports its neighbours by
/// ([`MAX_LINEAGE_NEIGHBORS`]).
///
/// What two reports ABOUT ONE INSTANT come to: the node stands at one version at that instant,
/// so that version names what both of them stated.
fn merge_neighbors(into: &mut Vec<String>, stated: &[String]) {
    for neighbor in stated {
        if into.len() >= MAX_LINEAGE_NEIGHBORS {
            return;
        }
        if !into.iter().any(|kept| kept == neighbor) {
            into.push(neighbor.clone());
        }
    }
}

/// Keep the neighbours `earlier` stated on one side when the event this version came from
/// stated NOTHING about that side, up to the bound a node reports its neighbours by
/// ([`MAX_LINEAGE_NEIGHBORS`]).
///
/// An event is a report about the sides it names: one that names a side states that side in
/// full, and one that is silent about it leaves what was already known there.
fn inherit_neighbors(into: &mut Vec<String>, earlier: &[String]) {
    if !into.is_empty() {
        return;
    }
    into.extend(earlier.iter().take(MAX_LINEAGE_NEIGHBORS).cloned());
}

/// The key one version is ordered and paged by: the instant of the event that made it and
/// that event's own identifier, which is the key its node holds it under.
///
/// The separator is a NUL, which no identifier this service mints admits, so the key cannot
/// be ambiguous between its two parts.
#[must_use]
pub fn lineage_version_page_key(version: &LineageNodeVersion) -> String {
    format!(
        "{}\u{0}{}",
        version.event_timestamp_ms, version.source_event_id
    )
}

/// The (instant, event) pair a page key names, or `None` when it is not one of these keys.
#[must_use]
pub fn lineage_version_resume_key(key: &str) -> Option<(i64, String)> {
    let (instant, event) = key.split_once('\u{0}')?;
    Some((instant.parse().ok()?, event.to_string()))
}

/// One historical version of a lineage node: the instant of the event that made it, the
/// neighbours that event stated, and what the event said about the run.
#[derive(Debug, Clone)]
pub struct LineageNodeVersion {
    /// The `eventTimestamp` this version stands at: the instant the posted event stated,
    /// which is what orders a node's history.
    pub event_timestamp_ms: i64,
    /// When this version was RECORDED — the instant the posting event's processing
    /// completed, which is what the version reports as its `updatedAt`.
    pub recorded_at_ms: i64,
    pub recorded_by: String,
    /// The nodes this one is downstream OF at this version: for a dataset a job wrote, the
    /// JOB that wrote it; for the job and for each run of it, the datasets that read side
    /// names.
    pub upstream_node_ids: Vec<String>,
    /// The nodes this one is upstream OF at this version: the mirror of
    /// [`Self::upstream_node_ids`] — a dataset a job read names that job, and the job and its
    /// runs name the datasets they wrote.
    pub downstream_node_ids: Vec<String>,
    /// The `OpenLineageRunState` the event stated, when it stated one (smithy_query
    /// shape="OpenLineageRunState"): the state the run had reached at this instant, which
    /// is what makes one version of a job run node differ from the next.
    pub run_state: Option<String>,
    /// The `LineageEventIdentifier` of the event this version came from, so the version a
    /// given event contributed is still identifiable once it is stored.
    pub source_event_id: String,
}

impl LineageNodeVersion {
    /// Whether this version has a neighbour in `direction`, an `EdgeDirection` member
    /// (smithy_query shape="EdgeDirection").
    ///
    /// What the direction filter of a history selects on: "if direction is UPSTREAM, the
    /// ListLineageNodeHistory API responds with historical versions with upstream
    /// neighbors only" (smithy_query query="doc" shape="ListLineageNodeHistoryInput"
    /// member="direction").
    #[must_use]
    pub fn has_neighbor(&self, direction: &str) -> bool {
        match direction {
            EDGE_DIRECTION_UPSTREAM => !self.upstream_node_ids.is_empty(),
            EDGE_DIRECTION_DOWNSTREAM => !self.downstream_node_ids.is_empty(),
            // A direction outside the modelled member set selects nothing; the handlers
            // refuse one before they reach a version.
            _ => false,
        }
    }
}

/// The `sourceIdentifier` of the node an OpenLineage DATASET name contributes: the
/// namespace it is unique in and the name, joined by [`DATASET_SOURCE_IDENTIFIER_SEPARATOR`]
/// — and the name alone for an event that states no namespace, because then the name is all
/// the event gave the dataset.
#[must_use]
pub fn dataset_source_identifier(name: &LineageName) -> String {
    join_source_identifier(name, DATASET_SOURCE_IDENTIFIER_SEPARATOR)
}

/// The `sourceIdentifier` of the node the `job` an OpenLineage run event names contributes:
/// the same two parts a dataset's is built from, joined by the separator a JOB's identifier
/// uses ([`JOB_SOURCE_IDENTIFIER_SEPARATOR`]) — and the name alone for an event that states
/// no namespace, because then the name is all the event gave the job.
#[must_use]
pub fn job_source_identifier(job: &LineageName) -> String {
    join_source_identifier(job, JOB_SOURCE_IDENTIFIER_SEPARATOR)
}

/// The `sourceIdentifier` of the node a `run` contributes: the JOB's identifier and the
/// `runId`, joined — a run is one execution OF a job, so its identifier extends the job's
/// rather than standing alone, and two jobs that happen to report the same `runId` still
/// name two runs.
#[must_use]
pub fn job_run_source_identifier(job: &LineageName, run_id: &str) -> String {
    format!(
        "{}{JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR}{run_id}",
        job_source_identifier(job)
    )
}

/// An OpenLineage name as one identifier: its namespace and its name joined by `separator`,
/// and the name alone when the event stated no namespace.
fn join_source_identifier(name: &LineageName, separator: char) -> String {
    match name.namespace.as_deref() {
        Some(namespace) => format!("{namespace}{separator}{}", name.name),
        None => name.name.clone(),
    }
}

/// One node of the graph an event contributes: what it is, and what it is called.
#[derive(Debug, Clone)]
pub struct PlannedLineageNode {
    pub type_name: &'static str,
    pub source_identifier: String,
    pub name: String,
}

impl PlannedLineageNode {
    /// What makes two planned nodes the SAME node: its type and the identifier the events
    /// name it by.
    fn same_as(&self, other: &Self) -> bool {
        self.type_name == other.type_name && self.source_identifier == other.source_identifier
    }
}

/// The nodes and the edges ONE processed run event contributes.
///
/// The event reports that a run of a job read some datasets and wrote others, so the graph
/// it states is `inputs -> job -> outputs`, walkable from either end: the edges between the
/// datasets and the job are recorded on both of their ends. The RUN reports those same
/// datasets as what THAT execution read and wrote, which is its own record of the run rather
/// than a step of the path between two datasets.
#[derive(Debug, Clone)]
pub struct LineageNodePlan {
    pub inputs: Vec<PlannedLineageNode>,
    pub outputs: Vec<PlannedLineageNode>,
    pub job: PlannedLineageNode,
    pub job_run: PlannedLineageNode,
}

impl LineageNodePlan {
    /// Every DISTINCT node of the plan, in the order the event named them: the datasets the
    /// run read, the ones it wrote, the job, then the run. A dataset an event lists on both
    /// sides is one node, and appears once here.
    #[must_use]
    pub fn distinct(&self) -> Vec<&PlannedLineageNode> {
        let mut distinct: Vec<&PlannedLineageNode> = Vec::new();
        for planned in self
            .inputs
            .iter()
            .chain(self.outputs.iter())
            .chain([&self.job, &self.job_run])
        {
            if !distinct.iter().any(|kept| kept.same_as(planned)) {
                distinct.push(planned);
            }
        }
        distinct
    }
}

/// The graph the run event `summary` reports, as the nodes and edges to record for it.
#[must_use]
pub fn lineage_node_plan(summary: &RunEventSummary) -> LineageNodePlan {
    LineageNodePlan {
        inputs: summary
            .inputs
            .iter()
            .take(MAX_LINEAGE_NEIGHBORS)
            .map(dataset_node)
            .collect(),
        outputs: summary
            .outputs
            .iter()
            .take(MAX_LINEAGE_NEIGHBORS)
            .map(dataset_node)
            .collect(),
        job: PlannedLineageNode {
            type_name: LINEAGE_NODE_TYPE_JOB,
            source_identifier: job_source_identifier(&summary.job),
            name: summary.job.name.clone(),
        },
        job_run: PlannedLineageNode {
            type_name: LINEAGE_NODE_TYPE_JOB_RUN,
            source_identifier: job_run_source_identifier(&summary.job, &summary.run_id),
            // A run is named by the `runId` the event reports it under: that is the only
            // name an OpenLineage run carries.
            name: summary.run_id.clone(),
        },
    }
}

/// The node one dataset an event listed contributes.
fn dataset_node(name: &LineageName) -> PlannedLineageNode {
    PlannedLineageNode {
        type_name: LINEAGE_NODE_TYPE_DATASET,
        source_identifier: dataset_source_identifier(name),
        name: name.name.clone(),
    }
}

/// What the clock needs from a processed lineage event to build its nodes: the event's own
/// identity, the instant it stated, the instant its processing finished, who posted it, and
/// what the service read out of it.
///
/// Taken off the stored event rather than cloning it, so building a graph never copies the
/// posted payload.
#[derive(Debug, Clone)]
pub struct ProcessedLineageEvent {
    pub id: String,
    pub event_timestamp_ms: i64,
    /// When the event's processing finished: the instant the clock owed that step
    /// ([`LineageEvent::processing_completed_at_ms`]), which is what the nodes it builds
    /// report as their own instants, so they do not vary with when a caller polls.
    pub completed_at_ms: i64,
    pub created_by: String,
    pub summary: RunEventSummary,
}

impl ProcessedLineageEvent {
    /// The processed event `event` is, as the clock needs it.
    #[must_use]
    pub fn of(event: &LineageEvent) -> Self {
        Self {
            id: event.id.clone(),
            event_timestamp_ms: event.event_time_ms,
            // An event this is built for has reached its terminal status, so it carries the
            // instant that happened at; the post's own instant is what is left if it
            // somehow does not.
            completed_at_ms: event
                .processing_completed_at_ms
                .unwrap_or(event.created_at_ms),
            created_by: event.created_by.clone(),
            summary: event.summary.clone(),
        }
    }
}

/// The oldest event of `domain` whose processing is finished and whose nodes are not
/// recorded yet, when the domain holds one.
///
/// Oldest FIRST (by the instant the events stated), so a domain several spans behind builds
/// its graph in the order the events happened and the newest event's version of a node is
/// the last one recorded.
#[must_use]
pub fn next_unrecorded_lineage_event(domain: &Domain) -> Option<ProcessedLineageEvent> {
    domain
        .lineage_events
        .values()
        .filter(|event| {
            event.processing_status == super::LINEAGE_EVENT_PROCESSING_STATUS_SUCCESS
                && !event.nodes_recorded
        })
        .min_by_key(|event| (event.event_time_ms, event.id.as_str()))
        .map(ProcessedLineageEvent::of)
}

/// How many nodes of `event`'s graph `domain` does not hold yet: how many ids the clock has
/// to mint before [`record_lineage_nodes`] can record it.
#[must_use]
pub fn missing_lineage_node_count(domain: &Domain, event: &ProcessedLineageEvent) -> usize {
    lineage_node_plan(&event.summary)
        .distinct()
        .iter()
        .filter(|planned| stored_node_id(domain, planned).is_none())
        .count()
}

/// The id of the stored node `planned` names, when `domain` already holds it.
///
/// A linear scan, deliberately: the node map is bounded by
/// [`MAX_LINEAGE_NODES_PER_DOMAIN`], and one identity rule shared with
/// [`record_lineage_nodes`] is worth more than a second index to keep in step.
fn stored_node_id(domain: &Domain, planned: &PlannedLineageNode) -> Option<String> {
    domain
        .lineage_nodes
        .values()
        .find(|node| {
            node.type_name == planned.type_name
                && node.source_identifier == planned.source_identifier
        })
        .map(|node| node.id.clone())
}

/// Record the nodes and edges `event` contributes to `domain`, using `minted` as the ids of
/// the nodes the domain does not hold yet ([`missing_lineage_node_count`] of them).
///
/// The one place a lineage node or one of its versions is created, so no later path can
/// shape the graph differently. A node the domain already holds KEEPS its id and gains a
/// version at this event's instant: that sequence of versions is the node's history. Every
/// instant the graph reports is the one the event's processing finished at
/// ([`ProcessedLineageEvent::completed_at_ms`]), so it does not depend on when a caller
/// settled the clock.
pub fn record_lineage_nodes(
    domain: &mut Domain,
    event: &ProcessedLineageEvent,
    mut minted: Vec<String>,
) {
    let plan = lineage_node_plan(&event.summary);
    let completed_at = event.completed_at_ms;

    // Every node of the plan resolved to its id: the one the domain already holds for it,
    // or a minted one for a node this event is the first to name. Past the ceiling on what
    // a domain keeps, a new node is not created at all and the event records no version for
    // it — the nodes the domain does hold still get theirs.
    let mut resolved: Vec<(&PlannedLineageNode, String)> = Vec::new();
    for planned in plan.distinct() {
        let id = match stored_node_id(domain, planned) {
            Some(id) => id,
            None => {
                if domain.lineage_nodes.len() >= MAX_LINEAGE_NODES_PER_DOMAIN {
                    continue;
                }
                let Some(id) = minted.pop() else {
                    continue;
                };
                domain.lineage_nodes.insert(
                    id.clone(),
                    LineageNode {
                        id: id.clone(),
                        domain_id: domain.id.clone(),
                        type_name: planned.type_name.to_string(),
                        source_identifier: planned.source_identifier.clone(),
                        name: Some(planned.name.clone()),
                        created_at_ms: completed_at,
                        created_by: event.created_by.clone(),
                        versions: BTreeMap::new(),
                    },
                );
                id
            }
        };
        resolved.push((planned, id));
    }

    // The ends of the edges the event states: the datasets the run read, the ones it wrote,
    // and the RUN that read and wrote them. The event reports what ONE EXECUTION did, so the
    // run is the node between the data: a dataset the run wrote is downstream of that run,
    // and a client walking upstream from a dataset reaches the execution that produced it
    // and, from there, what that execution read. The JOB reports the same two sides, which
    // is the job-level summary of the run it was told about.
    let input_ids = resolved_ids(&resolved, &plan.inputs);
    let output_ids = resolved_ids(&resolved, &plan.outputs);
    let run_ids = resolved_ids(&resolved, std::slice::from_ref(&plan.job_run));

    for (planned, id) in &resolved {
        let is_input = plan.inputs.iter().any(|input| input.same_as(planned));
        let is_output = plan.outputs.iter().any(|output| output.same_as(planned));
        let is_run = plan.job.same_as(planned) || plan.job_run.same_as(planned);

        // A dataset the RUN wrote is downstream of that run; one it read is upstream of it;
        // and the run, with the job it is one execution of, reports the datasets that were
        // read and written — the record of what that one execution did. A dataset an event
        // lists on both sides has neighbours on both.
        let mut upstream: Vec<String> = Vec::new();
        let mut downstream: Vec<String> = Vec::new();
        if is_output {
            upstream.extend(run_ids.iter().cloned());
        }
        if is_input {
            downstream.extend(run_ids.iter().cloned());
        }
        if is_run {
            upstream.extend(input_ids.iter().cloned());
            downstream.extend(output_ids.iter().cloned());
        }
        upstream.retain(|neighbor| neighbor != id);
        downstream.retain(|neighbor| neighbor != id);
        // What a node reports its neighbours as is bounded per side, so the edges one event
        // states are kept up to that bound ([`MAX_LINEAGE_NEIGHBORS`]).
        upstream.truncate(MAX_LINEAGE_NEIGHBORS);
        downstream.truncate(MAX_LINEAGE_NEIGHBORS);

        let Some(node) = domain.lineage_nodes.get_mut(id) else {
            continue;
        };
        node.record_version(LineageNodeVersion {
            event_timestamp_ms: event.event_timestamp_ms,
            recorded_at_ms: completed_at,
            recorded_by: event.created_by.clone(),
            upstream_node_ids: upstream,
            downstream_node_ids: downstream,
            run_state: event.summary.event_type.clone(),
            source_event_id: event.id.clone(),
        });
    }
}

/// The ids `resolved` holds for `wanted`, once each and in the order they were named.
fn resolved_ids(
    resolved: &[(&PlannedLineageNode, String)],
    wanted: &[PlannedLineageNode],
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for planned in wanted {
        let Some((_, id)) = resolved.iter().find(|(kept, _)| kept.same_as(planned)) else {
            continue;
        };
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

impl super::ComAmazonawsDatazoneDatazoneState {
    /// Rebuild the lineage graph of the domain `domain_id` from the events it STILL holds,
    /// as of `now`.
    ///
    /// The graph is what the processed events state, so once an event is no longer one of
    /// them the graph has to be what the rest of them state: the versions every node holds
    /// are dropped and the events whose nodes they were are owed their graph again, which
    /// [`Self::settle_clock`] records in the order those events happened — exactly as it
    /// first did. A node the remaining events still name KEEPS its `LineageNodeId` and the
    /// instant it came into being, because the node map is keyed by that id and a node is
    /// resolved by what it stands for ([`stored_node_id`]), so a client holding an
    /// identifier still addresses the same node; a node no remaining event names is left
    /// with no version at all and goes.
    ///
    /// Called by the one operation that takes an event back out of the store
    /// (`crate::ops::delete_lineage_event`), so the nodes an event alone contributed do not
    /// outlive it. Bounded by the events and nodes one domain keeps
    /// ([`super::MAX_LINEAGE_EVENTS_PER_DOMAIN`], [`MAX_LINEAGE_NODES_PER_DOMAIN`]).
    pub fn rebuild_lineage_graph(&mut self, domain_id: &str, now: i64) {
        let Some(domain) = self.domains.get_mut(domain_id) else {
            return;
        };
        for node in domain.lineage_nodes.values_mut() {
            node.versions.clear();
        }
        for event in domain.lineage_events.values_mut() {
            event.nodes_recorded = false;
        }
        // The graph every remaining event owes, recorded by the one pass that records it.
        self.settle_clock(now);
        let Some(domain) = self.domains.get_mut(domain_id) else {
            return;
        };
        domain
            .lineage_nodes
            .retain(|_, node| !node.versions.is_empty());
    }
}

/// The node of `domain` that `identifier` addresses, when the domain holds one.
///
/// The one lookup every lineage node operation resolves its `identifier` with
/// ([`LineageNode::addressed_by`]), so none of them can reach a node the others cannot.
/// A request carries no node TYPE, so an identifier two nodes of different types happen to
/// share resolves to the one the domain holds first, which is stable across reads: the map
/// is keyed by the minted id, so it is the node that was named first.
#[must_use]
pub fn lineage_node<'a>(domain: &'a Domain, identifier: &str) -> Option<&'a LineageNode> {
    domain
        .lineage_nodes
        .values()
        .find(|node| node.addressed_by(identifier))
}

/// The `sourceIdentifier` of the JOB `node` is one execution of, when `node` is a RUN node.
///
/// A run's identifier EXTENDS its job's ([`job_run_source_identifier`]), so the job it
/// belongs to is that identifier with the run's own part taken off again: the identifier the
/// job node itself reports. `None` for every node that is not a run, and for a run whose
/// identifier does not end in the `runId` it is named by.
#[must_use]
pub fn job_source_identifier_of_run(node: &LineageNode) -> Option<&str> {
    if node.type_name != LINEAGE_NODE_TYPE_JOB_RUN {
        return None;
    }
    let run_id = node.name.as_deref()?;
    node.source_identifier
        .strip_suffix(&format!("{JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR}{run_id}"))
}

/// The JOB node of `domain` that `node` is one execution of, when `node` is a run node and
/// the domain holds the job it belongs to.
///
/// The job stands ABOVE its runs, so this is how a reader that relates data at JOB
/// granularity — a graph query's lineage relation ([`super::graph_traversal`]) — resolves
/// the job of a run the graph names, without a second edge being stored for it.
#[must_use]
pub fn job_of_run<'a>(domain: &'a Domain, node: &LineageNode) -> Option<&'a LineageNode> {
    let job_identifier = job_source_identifier_of_run(node)?;
    domain.lineage_nodes.values().find(|candidate| {
        candidate.type_name == LINEAGE_NODE_TYPE_JOB
            && candidate.source_identifier == job_identifier
    })
}

/// The rows a HISTORY of `node` reports: each row the node it describes and the version of
/// that node the row stands at, oldest first.
///
/// A node's history is what has HAPPENED to the thing the node stands for. For everything an
/// event names once per instant — a dataset, and one run — that is the node's own sequence of
/// versions, each version standing at the instant of the event that made it.
///
/// A JOB is the exception, because of what a job IS: a job is not a thing events report later
/// states of, it is the thing whose EXECUTIONS the events report, so what has happened to a
/// job is its runs. The history of a job node is therefore one row per run of it — each row
/// that run's own node, so it carries the run's own `LineageNodeId`, the run node type and
/// the instant of the event that reported that execution — and a client reading the history
/// to enumerate a job's executions can address each one it names.
///
/// Ordered by the instant each row stands at and then by the event that made it, which is the
/// key a page token carries ([`lineage_version_page_key`]), so the order is TOTAL and a page
/// resumes exactly after the row the one before it ended on.
#[must_use]
pub fn lineage_node_history<'a>(
    domain: &'a Domain,
    node: &'a LineageNode,
) -> Vec<(&'a LineageNode, &'a LineageNodeVersion)> {
    if node.type_name != LINEAGE_NODE_TYPE_JOB {
        return node
            .versions
            .values()
            .map(|version| (node, version))
            .collect();
    }
    let mut runs: Vec<(&LineageNode, &LineageNodeVersion)> = domain
        .lineage_nodes
        .values()
        .filter(|candidate| {
            job_source_identifier_of_run(candidate) == Some(node.source_identifier.as_str())
        })
        .filter_map(|run| run.latest_version().map(|version| (run, version)))
        .collect();
    runs.sort_by(|(_, left), (_, right)| {
        (left.event_timestamp_ms, left.source_event_id.as_str())
            .cmp(&(right.event_timestamp_ms, right.source_event_id.as_str()))
    });
    runs
}

/// The `LineageNodeReference`s one side of a node's edges names, as a read of that node
/// reports them: one reference per neighbour the version states, each naming the version the
/// neighbour itself stood at as of `at_ms`.
///
/// An edge names a node by its id, so the node it names is the one the domain holds under
/// that id; an id the domain holds nothing under, and a neighbour nothing was known about as
/// of that instant, name no node to report. The list is bounded by the model's own ceiling on
/// a `LineageNodeReferenceList` ([`MAX_LINEAGE_NEIGHBORS`]), which the recorded edges already
/// satisfy.
#[must_use]
pub fn neighbor_references(
    domain: &Domain,
    neighbor_ids: &[String],
    at_ms: i64,
) -> Vec<crate::ops::types::LineageNodeReference> {
    neighbor_ids
        .iter()
        .take(MAX_LINEAGE_NEIGHBORS)
        .filter_map(|id| domain.lineage_nodes.get(id))
        .filter_map(|neighbor| {
            neighbor
                .version_as_of(at_ms.div_euclid(1000))
                .map(|version| neighbor.version_reference(version))
        })
        .collect()
}

/// The `formName` the metadata form of a JOB RUN node is reported under.
///
/// A hand-written name, for the same reason the node types above are
/// ([`LINEAGE_NODE_TYPE_DATASET`]): the service defines the forms its own lineage nodes
/// carry and the model declares none of them. Unqualified, as `FormName`'s own pattern
/// requires (`^(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$`, smithy_query shape="FormName"), while
/// the TYPE it is an instance of is in the service's namespace
/// ([`JOB_RUN_FORM_TYPE_NAME`]).
pub const JOB_RUN_FORM_NAME: &str = "JobRunForm";

/// The form type the metadata form of a job run node is an instance of: the one the service
/// defines for it ([`super::MANAGED_FORM_TYPES`]), so a client can read its model.
pub const JOB_RUN_FORM_TYPE_NAME: &str = "amazon.datazone.JobRunFormType";

/// The metadata form the node TYPE `type_name` defines: the `formName` it is reported under
/// and the form type it is an instance of, or `None` for a type that defines none.
///
/// The one place the rule lives: a DATASET and a JOB node type define no form — an
/// OpenLineage run event states no metadata for the data it names or for the job itself —
/// while a JOB RUN node type defines the one form the run itself is reported in. Read both
/// by a read of a node ([`lineage_node_forms`]) and by a search over the types
/// ([`super::type_entries`]), so the two cannot disagree about which types carry a form.
#[must_use]
pub fn lineage_node_type_form(type_name: &str) -> Option<(&'static str, &'static str)> {
    (type_name == LINEAGE_NODE_TYPE_JOB_RUN).then_some((JOB_RUN_FORM_NAME, JOB_RUN_FORM_TYPE_NAME))
}

/// The metadata forms a read of `node` at `version` reports.
///
/// A DATASET and a JOB node carry none: an OpenLineage run event states no metadata for the
/// data it names or for the job itself, so there is nothing to report for them until
/// something else describes them. A JOB RUN node carries one — the run is what the event is
/// a report ABOUT, so the node for it reports that run: the `runId` the event named it by,
/// the `OpenLineageRunState` the event stated for it (smithy_query
/// shape="OpenLineageRunState"), the alternate id the node is addressed by, and the job the
/// run is one execution of, named by that job's own alternate id.
///
/// Every value is read off the stored node and the stored version, so a read reports the
/// run as the posted events left it and nothing a caller sent is echoed.
#[must_use]
pub fn lineage_node_forms(
    node: &LineageNode,
    version: &LineageNodeVersion,
) -> Vec<crate::ops::types::FormOutput> {
    let Some((form_name, form_type_name)) = lineage_node_type_form(&node.type_name) else {
        return Vec::new();
    };
    let mut content = serde_json::Map::new();
    if let Some(run_id) = node.name.as_deref() {
        content.insert("jobRunId".to_string(), run_id.into());
    }
    // A run is one execution OF a job, so the node reports the job it belongs to, named by
    // that job's own alternate id ([`job_source_identifier_of_run`]).
    if let Some(job) = job_source_identifier_of_run(node) {
        content.insert("job".to_string(), serde_json::json!({ "id": job }));
    }
    if let Some(run_state) = version.run_state.as_deref() {
        content.insert("status".to_string(), run_state.into());
    }
    content.insert(
        "jobRunSourceIdentifier".to_string(),
        node.source_identifier.as_str().into(),
    );
    vec![crate::ops::types::FormOutput {
        form_name: form_name.to_string(),
        type_name: Some(form_type_name.to_string()),
        // The revision of the managed FORM type the form is an instance of, which the
        // service has not revised ([`super::MANAGED_FORM_TYPES`]) — not the node type's own.
        type_revision: Some(super::FIRST_REVISION.to_string()),
        content: serde_json::to_string(&serde_json::Value::Object(content)).ok(),
    }]
}
