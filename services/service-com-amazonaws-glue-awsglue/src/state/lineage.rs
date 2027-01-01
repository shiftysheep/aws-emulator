// SPDX-License-Identifier: CC0-1.0

//! The data LINEAGE graph of the Data Catalog: the nodes a posted lineage event
//! contributes, and the one lookup a node read resolves an identifier with.
//!
//! "Publishes a lineage event to the Glue Data Catalog. The event describes a run and the
//! datasets that it reads and writes. Glue uses the event to build the lineage graph that
//! you retrieve with GetLineageNode" (`smithy_query(query="operation",
//! operation="PostLineageEvent")`): a posted event is a REPORT, and processing it is what
//! turns that report into the graph a node read serves — one node per thing the event
//! names, carrying the neighbours the event stated.
//!
//! The graph a RUN event states is `dataset -> JOB -> dataset`: the datasets the job read are
//! upstream of the job node and the ones it wrote are downstream of it, so a client walking
//! upstream from a dataset reaches the job that produced it and, from there, what that job
//! read. The node of the RUN itself stands BESIDE that path rather than on it: it reports the
//! datasets that one execution read and wrote as its own record of the execution, and the job
//! node carries the latest run of the job ([`LineageNodeEntry::forms`]), which is how a client
//! that knows a job reaches its current execution — this surface binds no operation that lists
//! a job's runs.
//!
//! A node stands for ONE thing, so every event naming that thing again reports a later state
//! of it rather than a second node: a run that has started and then completed is one run
//! node, whose reported instant and run state are the LATEST event's
//! ([`LineageNodeEntry::report`]). The edges accumulate instead, because the graph is what
//! every processed event states together and this surface serves no per-instant view of it
//! (the model binds a node READ and the event write and nothing that reads a node's
//! history).
//!
//! Nodes are keyed by the identifier the events name them by rather than by the id the
//! catalog minted, so the thing a second event names resolves to the node the first one
//! built; both forms address it ([`LineageNodeEntry::addressed_by`]), which is what
//! `GetLineageNode$Identifier` admits ("Both a lineage node identifier and the
//! SourceIdentifier of the lineage node are supported").

use super::ComAmazonawsGlueAwsglueState;

/// The type name of the node an OpenLineage DATASET contributes — one of the three kinds of
/// thing a posted event names.
///
/// A hand-written catalog: lineage node types are the catalog's OWN definitions and the
/// model declares none of them (`LineageNodeTypeName` is a bare string, `smithy_query(
/// query="shape",shape="LineageNodeTypeName")`), so the names are written here, from the
/// recorded wire: the catalog names a node type for the thing it stands for, unqualified and
/// suffixed with what it is — a lineage node.
pub const LINEAGE_NODE_TYPE_DATASET: &str = "DatasetLineageNode";

/// The type name of the node the `job` of an OpenLineage run event contributes; see
/// [`LINEAGE_NODE_TYPE_DATASET`] for where these names come from.
pub const LINEAGE_NODE_TYPE_JOB: &str = "JobLineageNode";

/// The type name of the node the `run` an OpenLineage run event reports contributes; see
/// [`LINEAGE_NODE_TYPE_DATASET`] for where these names come from.
pub const LINEAGE_NODE_TYPE_JOB_RUN: &str = "JobRunLineageNode";

/// The `LineageForm$TypeName` the form a RUN node carries is an instance of.
///
/// Named the way the node types above are ([`LINEAGE_NODE_TYPE_DATASET`]) and for the same
/// reason: the catalog defines the forms its own lineage nodes carry and the model declares
/// none of them, so the name is written here, naming the thing the form describes.
pub const JOB_RUN_FORM_TYPE_NAME: &str = "JobRun";

/// The `LineageForm$TypeName` the form a JOB node carries is an instance of: the form of a
/// job, named the way the run's is ([`JOB_RUN_FORM_TYPE_NAME`]).
pub const JOB_FORM_TYPE_NAME: &str = "Job";

/// The `LineageForm$TypeName` the form a DATASET node carries is an instance of: the form of
/// a dataset, named the way the two above are.
pub const DATASET_FORM_TYPE_NAME: &str = "Dataset";

/// What separates the namespace of an OpenLineage DATASET from its name in the identifier
/// the events name its node by.
///
/// An OpenLineage dataset is a name unique inside a namespace, and the namespaces
/// OpenLineage itself uses (`s3://bucket`, `postgres://host:port`) separate their parts this
/// way.
const DATASET_SOURCE_IDENTIFIER_SEPARATOR: char = '/';

/// What separates the namespace of an OpenLineage JOB from its name in the identifier the
/// events name its node by.
///
/// A job's identifier is DOTTED where a dataset's is slashed, so a job namespace that itself
/// contains `/` — as OpenLineage namespaces normally do — still splits back into its
/// namespace and the job name, and a run's identifier ([`job_run_source_identifier`]) can
/// extend it on a separator the job's own name cannot hold.
const JOB_SOURCE_IDENTIFIER_SEPARATOR: char = '.';

/// What separates a job's identifier from the `runId` of one run of it: a run is one
/// execution OF a job, so its identifier EXTENDS the job's rather than standing alone.
const JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR: char = '/';

/// The most neighbours ONE side of a node reports: the model's own ceiling on the list a
/// read answers them in (`LineageNodeReferenceList`, `@length` max 250 — `smithy_query(
/// query="operation",operation="GetLineageNode")`), so an event naming more datasets on one
/// side than a node can report has its graph recorded for the first 250 of them.
pub const MAX_LINEAGE_NODE_NEIGHBORS: usize = 250;

/// The most lineage nodes this emulator keeps.
///
/// A CHOSEN ceiling, not a published quota: one posted event may name as many datasets as
/// its payload holds, so the node map has to be bounded or a post loop grows the emulator's
/// heap without limit. Past it a post is refused with the limit error the operation models.
pub const MAX_LINEAGE_NODES: usize = 2_000;

/// A thing an OpenLineage event names: the namespace it lives in and its name inside that
/// namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageName {
    /// The `namespace` the event stated, or `None` for an event that stated none.
    pub namespace: Option<String>,
    pub name: String,
}

/// What the catalog read out of a posted OpenLineage event: the thing it reports and, for a
/// run event, the datasets that run read and wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineageEventReport {
    /// A RUN event: the run's own id, the job it belongs to, the state the event stated for
    /// it (`eventType`, when the event stated one) and the datasets it read and wrote.
    Run {
        event_type: Option<String>,
        run_id: String,
        job: LineageName,
        inputs: Vec<LineageName>,
        outputs: Vec<LineageName>,
    },
    /// A DATASET event: one dataset, reported on its own. "Supported event types are run
    /// events and dataset events" (`PostLineageEventRequest$Event`), and a dataset event
    /// names no run, so it contributes the dataset's node and no edge.
    Dataset { dataset: LineageName },
}

/// A payload `PostLineageEvent` has read as an OpenLineage event: the instant it states and
/// what the catalog read out of it.
#[derive(Debug, Clone)]
pub struct PostedLineageEvent {
    /// The instant the event states, as the modelled timestamp a node reports it as: parsed
    /// ONCE, where the payload is read, so nothing later re-derives an instant from a number.
    pub event_instant: ::aws_smithy_types::DateTime,
    pub report: LineageEventReport,
}

/// One instant as the pair that ORDERS two of them: whole seconds, then the nanoseconds
/// inside that second.
///
/// The comparison every "is this event later than the last one about this node" question is
/// decided by. It is a total order over every instant the modelled timestamp can carry, before
/// the epoch as well as after it, and it reads the parsed instant's own parts rather than
/// converting it to a number and back.
fn instant_order(at: &::aws_smithy_types::DateTime) -> (i64, u32) {
    (at.secs(), at.subsec_nanos())
}

/// What one event reports about a run, as the node reporting that run records it.
#[derive(Debug, Clone)]
struct ReportedRun {
    run_id: String,
    /// The `eventType` the event stated, when it stated one.
    status: Option<String>,
    /// The instant the event stated, as the parsed timestamp the catalog records it as.
    event_instant: ::aws_smithy_types::DateTime,
}

impl ReportedRun {
    /// Whether this event reports the run ENDING ([`RUN_END_STATES`]) rather than its start or
    /// its progress.
    fn ends_the_run(&self) -> bool {
        self.status
            .as_deref()
            .is_some_and(|status| RUN_END_STATES.contains(&status))
    }
}

/// The payload member an OpenLineage event states its instant in.
const EVENT_TIME: &str = "eventTime";

/// The payload member an OpenLineage run event states the state of its run in.
const EVENT_TYPE: &str = "eventType";

/// The payload members that make an OpenLineage event a RUN event: the run it reports and
/// the job that run belongs to.
const RUN: &str = "run";
const RUN_ID: &str = "runId";
const JOB: &str = "job";

/// The payload member an OpenLineage DATASET event reports its dataset in.
const DATASET: &str = "dataset";

/// The payload members an OpenLineage event lists the datasets a run read and wrote in.
const INPUTS: &str = "inputs";
const OUTPUTS: &str = "outputs";

/// The members EVERY OpenLineage event has to state, whichever kind it is: the software that
/// emitted it and the version of the specification it is written against.
///
/// A hand-written catalog, from the OpenLineage event schema, whose base event requires
/// `eventTime`, `producer` and `schemaURL` of every event kind — the Glue model carries the
/// posted event as one opaque string (`LineageEvent`, `smithy_query(query="shape",
/// shape="LineageEvent")`), so it states nothing about the document's own members. A payload
/// leaving one of them out states less than an event has to state.
const REQUIRED_EVENT_MEMBERS: [&str; 2] = ["producer", "schemaURL"];

/// The members a thing an event names is read from.
const NAME: &str = "name";
const NAMESPACE: &str = "namespace";

/// The `OpenLineage` run states a run event may state, as OpenLineage itself defines them.
///
/// A hand-written catalog, from the OpenLineage run-event schema (`eventType`:
/// `START | RUNNING | COMPLETE | ABORT | FAIL | OTHER`) — the Glue model carries the posted
/// event as one opaque string (`LineageEvent`), so it enumerates nothing of the document's
/// own vocabulary. A run event stating a value outside it reports a state the catalog cannot
/// record, so the payload is not an event it serves.
const RUN_STATES: [&str; 6] = ["START", "RUNNING", "COMPLETE", "ABORT", "FAIL", "OTHER"];

/// The run states of [`RUN_STATES`] that report a run ENDING: the three ways one execution
/// comes to rest, as OpenLineage defines them. The instant such an event states is the instant
/// the run ended at; every other event about a run reports it running.
const RUN_END_STATES: [&str; 3] = ["COMPLETE", "ABORT", "FAIL"];

/// Read `payload` as the OpenLineage event a post carries, or say why it is not one.
///
/// The ONE reading of a posted payload. What makes a payload servable is that it is an
/// OpenLineage RUN event — a JSON object reporting a `run` with a `runId`, the `job` that run
/// belongs to and the datasets it read and wrote — or a DATASET event, which reports one
/// dataset ("Supported event types are run events and dataset events",
/// `PostLineageEventRequest$Event`); and that it states every member such an event has to
/// state: the three of [`REQUIRED_EVENT_MEMBERS`] and the instant, and, for each thing it
/// names, the name it is known by ([`lineage_name`]).
///
/// Every payload that is not one — text that is no JSON document, a document reporting
/// neither a run nor a dataset, one leaving a required member out and one stating a member
/// no value can be read from — is refused by [`NOT_A_LINEAGE_EVENT_MESSAGE`], and nothing is
/// recorded for it. The one member read against a FIXED set of values, the run state of
/// [`RUN_STATES`], is judged separately and refused by [`invalid_event_type_message`], which
/// names that member and the values it admits.
pub fn posted_lineage_event(payload: &str) -> Result<PostedLineageEvent, String> {
    let not_an_event = || NOT_A_LINEAGE_EVENT_MESSAGE.to_string();
    let document: ::serde_json::Value =
        ::serde_json::from_str(payload).map_err(|_| not_an_event())?;
    let object = document.as_object().ok_or_else(not_an_event)?;

    // A member whose value is read against a FIXED set of values is judged on its own and
    // refused naming that member and the values it admits ([`invalid_event_type_message`]),
    // so the field whose value was rejected and the values it would have taken are both in
    // the refusal rather than collapsed into the one sentence below.
    stated_run_state(object.get(EVENT_TYPE)).ok_or_else(invalid_event_type_message)?;

    read_lineage_event(object).ok_or_else(not_an_event)
}

/// The event the document's members state, or `None` for a document that states none: the
/// reading itself, with [`posted_lineage_event`] carrying the one sentence every failure of it
/// is refused by, so no branch below can word a refusal of its own.
fn read_lineage_event(
    object: &::serde_json::Map<String, ::serde_json::Value>,
) -> Option<PostedLineageEvent> {
    // The instant the event happened at: every OpenLineage event states one, so a payload
    // that states none — or states one no instant can be read from — is not an event the
    // catalog can record.
    let event_instant = stated_instant(object.get(EVENT_TIME).and_then(::serde_json::Value::as_str)?)?;

    // And the members every event states beside that instant ([`REQUIRED_EVENT_MEMBERS`]).
    for required in REQUIRED_EVENT_MEMBERS {
        object
            .get(required)
            .and_then(::serde_json::Value::as_str)
            .filter(|stated| !stated.is_empty())?;
    }

    // Which kind of event the payload reports, read off the member that names the kind: a
    // payload carrying `run` reports a run however readable that run is, so one whose `runId`
    // or `job` cannot be read is a run event missing a member it has to state rather than an
    // event of another kind.
    let report = if object.contains_key(RUN) {
        let run_id = object
            .get(RUN)
            .and_then(::serde_json::Value::as_object)
            .and_then(|run| run.get(RUN_ID))
            .and_then(::serde_json::Value::as_str)
            .filter(|run_id| !run_id.is_empty())?;
        LineageEventReport::Run {
            event_type: stated_run_state(object.get(EVENT_TYPE))?,
            run_id: run_id.to_string(),
            job: object.get(JOB).and_then(lineage_name)?,
            inputs: lineage_names(object.get(INPUTS))?,
            outputs: lineage_names(object.get(OUTPUTS))?,
        }
    } else {
        LineageEventReport::Dataset {
            dataset: object.get(DATASET).and_then(lineage_name)?,
        }
    };

    Some(PostedLineageEvent {
        event_instant,
        report,
    })
}

/// The run state a run event stated, when it stated one: a member of [`RUN_STATES`], and
/// `None` for a value outside it — a state the catalog has no record for is not one it can
/// report back, so the payload is no event it serves. `Some(None)` for a run event that
/// states none, which the OpenLineage run event schema leaves optional.
fn stated_run_state(stated: Option<&::serde_json::Value>) -> Option<Option<String>> {
    match stated {
        None | Some(::serde_json::Value::Null) => Some(None),
        Some(stated) => {
            let state = stated
                .as_str()
                .map(str::to_uppercase)
                .filter(|state| RUN_STATES.contains(&state.as_str()))?;
            Some(Some(state))
        }
    }
}

/// The thing a payload object names, when it names one: a non-empty `name`, and the
/// `namespace` it is unique in when the event states one.
fn lineage_name(value: &::serde_json::Value) -> Option<LineageName> {
    let object = value.as_object()?;
    let stated = |member: &str| {
        object
            .get(member)
            .and_then(::serde_json::Value::as_str)
            .filter(|stated| !stated.is_empty())
            .map(str::to_string)
    };
    Some(LineageName {
        namespace: stated(NAMESPACE),
        name: stated(NAME)?,
    })
}

/// The datasets a payload member lists, in the order the event listed them, or `None` when it
/// lists an entry that names nothing fully ([`lineage_name`]) — a run event states the
/// datasets it read and wrote, so one of them stated incompletely is a member of the event
/// that cannot be read. A member the event omits lists none.
fn lineage_names(value: Option<&::serde_json::Value>) -> Option<Vec<LineageName>> {
    let Some(value) = value else {
        return Some(Vec::new());
    };
    value
        .as_array()?
        .iter()
        .map(lineage_name)
        .collect::<Option<Vec<LineageName>>>()
}

/// The instant an OpenLineage `eventTime` states, as the modelled timestamp, or `None` when no
/// instant can be read from it.
///
/// OpenLineage states an event's instant as an ISO-8601 date-time: either in UTC (`Z`) or at
/// an offset from it, so both renderings are read and either is the same instant. The parse is
/// the Smithy runtime's own, which returns an error for text that is no date-time rather than
/// panicking on it, and the instant it answers is the one a node reports — nothing converts it
/// to a number and back.
fn stated_instant(stated: &str) -> Option<::aws_smithy_types::DateTime> {
    ::aws_smithy_types::DateTime::from_str(stated, ::aws_smithy_types::date_time::Format::DateTime)
        .or_else(|_| {
            ::aws_smithy_types::DateTime::from_str(
                stated,
                ::aws_smithy_types::date_time::Format::DateTimeWithOffset,
            )
        })
        .ok()
}

/// The message a post whose payload is no OpenLineage event is refused with, carried by the
/// `InvalidInputException` the operation models for an input it cannot read.
///
/// ONE sentence for every payload it refuses — text that is not JSON, a document reporting
/// neither a run nor a dataset, one leaving out the instant every event states — because what
/// each of them fails is the same requirement: the event must carry the fields an OpenLineage
/// run or dataset event is required to carry ("The lineage event that you want to post, in
/// OpenLineage format. Supported event types are run events and dataset events",
/// `PostLineageEventRequest$Event`). Fixed text with no variable part, so one payload's
/// contents are never echoed back.
pub const NOT_A_LINEAGE_EVENT_MESSAGE: &str = "Event contains invalid or missing required fields";

/// The message a post whose event states a run state outside [`RUN_STATES`] is refused with,
/// carried by the same modelled `InvalidInputException` as the sentence above.
///
/// A member read against a fixed set of values is its OWN requirement, so its refusal names the
/// member that was rejected and lists the values it admits, in the order the set declares them —
/// a client repairing the document learns which field to change and what it may say. Fixed text
/// over the catalog of allowed values, so nothing of the refused payload is echoed back.
#[must_use]
pub fn invalid_event_type_message() -> String {
    format!("Invalid {}; must be one of {}", EVENT_TYPE, RUN_STATES.join(", "))
}

/// The message a node read is refused with for an identifier this catalog holds no lineage
/// node under: the value of that refusal's `EntityNotFoundException$Message`.
///
/// The lineage surface words no sentence for a node it holds nothing under — the refusal
/// carries the error class alone, so a client reads WHICH error it is and nothing else — and
/// the identifier the request addressed is therefore never echoed back. This is unlike the
/// business-metadata front end, which words and wraps its own misses
/// ([`super::glossary_not_found_message`], [`super::form_type_not_found_message`]).
pub const LINEAGE_NODE_NOT_FOUND_MESSAGE: &str = "";

/// One stored lineage node: what it is, the identifier the events name it by, what the latest
/// event about it reported, and the neighbours the events have stated.
#[derive(Debug, Clone)]
pub struct LineageNodeEntry {
    /// The node's `LineageNodeId`: minted by [`super::new_generated_identifier`] when the
    /// first event naming this thing is processed, and kept through every later event, so a
    /// client that holds the id from one read still addresses the node after the next event
    /// has moved it on. Thirty-six characters, which is exactly what `LineageNodeId`'s
    /// `@length 1..36` admits.
    pub id: String,
    /// One of the [`LINEAGE_NODE_TYPE_DATASET`] … constants.
    pub type_name: String,
    /// "The source identifier of the lineage node, such as the ARN of a Data Catalog table"
    /// (`GetLineageNodeResponse$SourceIdentifier`): the identifier the posted events name
    /// this node by, built by [`dataset_source_identifier`], [`job_source_identifier`] and
    /// [`job_run_source_identifier`] — one rule per node KIND.
    pub source_identifier: String,
    /// The name the event gave the thing this node stands for.
    pub name: String,
    /// The instant of the LATEST event about this node: "The timestamp of the event
    /// described in the lineage node" (`GetLineageNodeResponse$EventTimestamp`). Held as the
    /// modelled timestamp the read reports, parsed where the event was read.
    pub event_timestamp: ::aws_smithy_types::DateTime,
    /// The run the latest event about this node reported: for a node that stands for one RUN,
    /// the `runId` it stands for; for a JOB node, the `runId` of the latest run of it an event
    /// has reported. `None` for a dataset, which no run event names a run for.
    pub run_id: Option<String>,
    /// The `eventType` the latest event about that run stated, as the event stated it: the
    /// state of the run as of that event. `None` for a node no run event has stated one for.
    pub run_status: Option<String>,
    /// The instant the run ENDED, as the event that reported its end stated it
    /// ([`RUN_END_STATES`]). `None` while no event has reported the run ending, which is what
    /// a run still in flight reports.
    pub run_ended_at: Option<::aws_smithy_types::DateTime>,
    /// The instant this catalog RECORDED the node: the clock when the first event naming the
    /// thing it stands for was processed. Kept through every later event, so the node reports
    /// one creation instant however many events have named it since.
    pub created_at: ::aws_smithy_types::DateTime,
    /// The instant this catalog last processed an event naming this node, which is when the
    /// record a read reports was last written.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The nodes this one is downstream OF, as the processed events have stated them: for a
    /// dataset a job wrote, that job; for a job and for each run of it, the datasets that were
    /// read.
    pub upstream_node_ids: Vec<String>,
    /// The mirror of [`Self::upstream_node_ids`]: a dataset a job read names that job, and a
    /// job and its runs name the datasets they wrote.
    pub downstream_node_ids: Vec<String>,
}

impl LineageNodeEntry {
    /// Whether `identifier` addresses this node.
    ///
    /// "Both a lineage node identifier and the SourceIdentifier of the lineage node are
    /// supported" (`GetLineageNodeRequest$Identifier`), so a call reaches a node either by the
    /// id the catalog minted for it or by the identifier the events name it by. A RUN is
    /// reached by its `runId` as well, which OpenLineage requires to be unique across runs, so
    /// that id names the run on its own as much as it does inside the job-qualified identifier
    /// the node reports. Nothing else is addressed by its bare name: a dataset's name is
    /// unique only inside the namespace the event stated it in.
    #[must_use]
    pub fn addressed_by(&self, identifier: &str) -> bool {
        self.id == identifier
            || self.source_identifier == identifier
            || (self.type_name == LINEAGE_NODE_TYPE_JOB_RUN && self.name == identifier)
    }

    /// Record what `reported` says about the run this node reports.
    ///
    /// A further event about the SAME run reports a later state of that one execution: the
    /// state it states, and — for an event reporting the run coming to rest
    /// ([`RUN_END_STATES`]) — the instant it ended at. An event about ANOTHER run of the same
    /// job is a different execution, so the node takes that run and nothing of the one before
    /// it.
    fn report_run(&mut self, reported: &ReportedRun) {
        if self.run_id.as_deref() != Some(reported.run_id.as_str()) {
            self.run_id = Some(reported.run_id.clone());
            self.run_ended_at = None;
        }
        self.run_status.clone_from(&reported.status);
        if reported.ends_the_run() {
            self.run_ended_at = Some(reported.event_instant);
        }
    }

    /// This node as `GetLineageNode` reports it.
    ///
    /// Every member is read off the stored node, so two reads of one node cannot describe it
    /// differently and nothing a caller sent is echoed back. Both neighbour lists are reported
    /// — a side with no neighbour as the empty list, which is what the graph states about it —
    /// bounded by the model's own ceiling ([`MAX_LINEAGE_NODE_NEIGHBORS`]). The two instants
    /// the catalog holds for the record itself are reported beside them: when it recorded this
    /// node and when it last wrote it.
    #[must_use]
    pub fn report(&self) -> crate::ops::types::GetLineageNodeOutput {
        crate::ops::types::GetLineageNodeOutput {
            id: self.id.clone(),
            type_name: self.type_name.clone(),
            source_identifier: Some(self.source_identifier.clone()),
            event_timestamp: Some(self.event_timestamp),
            name: Some(self.name.clone()),
            // A posted event states no description for the things it names, so there is none
            // to report.
            description: None,
            upstream_nodes: Some(node_references(&self.upstream_node_ids)),
            downstream_nodes: Some(node_references(&self.downstream_node_ids)),
            forms_output: Some(self.forms()),
            created_at: Some(self.created_at),
            updated_at: Some(self.updated_at),
        }
    }

    /// "The metadata of the specified lineage node, as a list of forms"
    /// (`GetLineageNodeResponse$FormsOutput`).
    ///
    /// Every node carries the form of the thing it stands for, and that form's content
    /// describes THAT thing and nothing else:
    ///
    /// * a DATASET node carries the dataset form ([`DATASET_FORM_TYPE_NAME`]) with an empty
    ///   document, because an OpenLineage event states no typed attribute for the data it
    ///   names, and a form with nothing in it is still the form the node carries;
    /// * every node an event reports a RUN for carries the form of that RUN
    ///   ([`JOB_RUN_FORM_TYPE_NAME`]): the instant that run came to rest, the job it is one
    ///   execution of and the state the latest event about it stated. A JOB node carries it
    ///   for the LATEST run of that job, because this surface binds nothing that lists a
    ///   job's runs — `GetLineageNode` and `PostLineageEvent` are the whole of it — so a
    ///   client that knows a job reaches its current execution from the job node;
    /// * a JOB node carries the form of the JOB as well ([`JOB_FORM_TYPE_NAME`]), which names
    ///   that current execution: the identifier of the node of its latest run. A run node
    ///   carries no job form — which run of a job is its latest is the JOB's state, not one
    ///   run's.
    ///
    /// Every value is read off the stored node, so a read reports the run as the posted events
    /// left it and nothing a caller sent is echoed back, and each key is one the form's own
    /// kind describes: a consumer reading the document finds the thing it was built for and
    /// nothing beside it.
    #[must_use]
    pub fn forms(&self) -> Vec<crate::ops::types::LineageForm> {
        let mut forms: Vec<crate::ops::types::LineageForm> = Vec::new();

        if self.type_name == LINEAGE_NODE_TYPE_DATASET {
            forms.push(lineage_form(
                DATASET_FORM_TYPE_NAME,
                ::serde_json::Map::new(),
            ));
            return forms;
        }

        if self.run_id.is_none() {
            return forms;
        }
        let run_identifier = self.run_source_identifier();

        if self.type_name == LINEAGE_NODE_TYPE_JOB {
            let mut job = ::serde_json::Map::new();
            job.insert("latestRunId".to_string(), run_identifier.as_str().into());
            forms.push(lineage_form(JOB_FORM_TYPE_NAME, job));
        }

        let mut run = ::serde_json::Map::new();
        // The instant the run came to rest, as the event that reported its end stated it,
        // stated at the resolution this form states an instant to ([`form_instant`]).
        if let Some(ended_at) = self.run_ended_at {
            run.insert("endTime".to_string(), form_instant(ended_at).into());
        }
        if let Some(job) = self.job_source_identifier() {
            run.insert("job".to_string(), ::serde_json::json!({ "id": job }));
        }
        if let Some(status) = self.run_status.as_deref() {
            run.insert("status".to_string(), status.into());
        }
        forms.push(lineage_form(JOB_RUN_FORM_TYPE_NAME, run));
        forms
    }

    /// The identifier of the node of the run this one reports: its own, for a node that stands
    /// for one run, and the run's own identifier for the JOB node reporting the latest run of
    /// it ([`job_run_source_identifier`] is where that form is built).
    #[must_use]
    pub fn run_source_identifier(&self) -> String {
        match (self.type_name.as_str(), self.run_id.as_deref()) {
            (LINEAGE_NODE_TYPE_JOB, Some(run_id)) => format!(
                "{}{JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR}{run_id}",
                self.source_identifier
            ),
            _ => self.source_identifier.clone(),
        }
    }

    /// The identifier of the JOB the run this node reports is one execution of.
    ///
    /// For a JOB node that is the node's own identifier. For a node that stands for a run it is
    /// that identifier with the run's own part taken off again, because a run's identifier
    /// EXTENDS its job's ([`job_run_source_identifier`]). `None` for a dataset node, which
    /// belongs to no job.
    #[must_use]
    pub fn job_source_identifier(&self) -> Option<&str> {
        match self.type_name.as_str() {
            LINEAGE_NODE_TYPE_JOB => Some(&self.source_identifier),
            LINEAGE_NODE_TYPE_JOB_RUN => self.source_identifier.strip_suffix(&format!(
                "{JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR}{}",
                self.name
            )),
            _ => None,
        }
    }
}

/// One instant as a lineage form states it: the ISO-8601 UTC date-time at WHOLE-SECOND
/// resolution.
///
/// A form's instants are stated at the resolution this surface states them to, whatever
/// resolution the posted event wrote — a producer stating milliseconds and one stating whole
/// seconds describe the same moment, and a consumer parsing the document reads one form of it.
fn form_instant(at: ::aws_smithy_types::DateTime) -> String {
    ::aws_smithy_types::DateTime::from_secs(at.secs())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// One metadata form of a lineage node: the form type it is an instance of and its content,
/// "the content of the metadata form, as a JSON string" (`LineageForm$Content`).
fn lineage_form(
    type_name: &str,
    content: ::serde_json::Map<String, ::serde_json::Value>,
) -> crate::ops::types::LineageForm {
    crate::ops::types::LineageForm {
        type_name: Some(type_name.to_string()),
        content: ::serde_json::to_string(&::serde_json::Value::Object(content)).ok(),
    }
}

/// The `LineageNodeReference`s one side of a node's edges names, as a read reports them: one
/// reference per neighbour, naming it by the id the graph holds it under, bounded by the
/// model's own ceiling on the list ([`MAX_LINEAGE_NODE_NEIGHBORS`]).
fn node_references(neighbor_ids: &[String]) -> Vec<crate::ops::types::LineageNodeReference> {
    neighbor_ids
        .iter()
        .take(MAX_LINEAGE_NODE_NEIGHBORS)
        .map(|id| crate::ops::types::LineageNodeReference {
            id: Some(id.clone()),
        })
        .collect()
}

/// The identifier the node of an OpenLineage DATASET is named by: the namespace it is unique
/// in and its name, joined by [`DATASET_SOURCE_IDENTIFIER_SEPARATOR`] — and the name alone for
/// an event that stated no namespace, because then the name is all the event gave it.
#[must_use]
pub fn dataset_source_identifier(dataset: &LineageName) -> String {
    joined_identifier(dataset, DATASET_SOURCE_IDENTIFIER_SEPARATOR)
}

/// The identifier the node of an OpenLineage JOB is named by: the same two parts, joined by
/// the separator a job's identifier uses ([`JOB_SOURCE_IDENTIFIER_SEPARATOR`]).
#[must_use]
pub fn job_source_identifier(job: &LineageName) -> String {
    joined_identifier(job, JOB_SOURCE_IDENTIFIER_SEPARATOR)
}

/// The identifier the node of one RUN is named by: the job's identifier and the `runId`,
/// joined — a run is one execution OF a job, so two jobs reporting the same `runId` still name
/// two runs.
#[must_use]
pub fn job_run_source_identifier(job: &LineageName, run_id: &str) -> String {
    format!(
        "{}{JOB_RUN_SOURCE_IDENTIFIER_SEPARATOR}{run_id}",
        job_source_identifier(job)
    )
}

/// A thing an event names as one identifier: its namespace and its name joined by
/// `separator`, and the name alone when the event stated no namespace.
fn joined_identifier(named: &LineageName, separator: char) -> String {
    match named.namespace.as_deref() {
        Some(namespace) => format!("{namespace}{separator}{}", named.name),
        None => named.name.clone(),
    }
}

/// One node of the graph an event contributes: what it is, what it is called, and the
/// identifier it is named by.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedNode {
    type_name: &'static str,
    source_identifier: String,
    name: String,
}

/// The nodes and edges one processed event contributes.
#[derive(Debug, Clone)]
struct EventGraph {
    /// Every node the event names, each with the sides of the graph it sits on.
    nodes: Vec<PlannedNode>,
    /// The datasets the run read, as indexes into [`Self::nodes`].
    inputs: Vec<usize>,
    /// The datasets the run wrote, as indexes into [`Self::nodes`].
    outputs: Vec<usize>,
    /// The node of the RUN itself, when the event reports one.
    run: Option<usize>,
    /// The node of the JOB the run belongs to, when the event reports one.
    job: Option<usize>,
}

/// The graph `posted` states, as the nodes and edges to record for it.
fn event_graph(posted: &PostedLineageEvent) -> EventGraph {
    let mut graph = EventGraph {
        nodes: Vec::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        run: None,
        job: None,
    };
    match &posted.report {
        LineageEventReport::Dataset { dataset } => {
            graph.nodes.push(dataset_node(dataset));
        }
        LineageEventReport::Run {
            run_id,
            job,
            inputs,
            outputs,
            ..
        } => {
            for input in inputs.iter().take(MAX_LINEAGE_NODE_NEIGHBORS) {
                let at = push_node(&mut graph.nodes, dataset_node(input));
                if !graph.inputs.contains(&at) {
                    graph.inputs.push(at);
                }
            }
            for output in outputs.iter().take(MAX_LINEAGE_NODE_NEIGHBORS) {
                let at = push_node(&mut graph.nodes, dataset_node(output));
                if !graph.outputs.contains(&at) {
                    graph.outputs.push(at);
                }
            }
            graph.job = Some(push_node(
                &mut graph.nodes,
                PlannedNode {
                    type_name: LINEAGE_NODE_TYPE_JOB,
                    source_identifier: job_source_identifier(job),
                    name: job.name.clone(),
                },
            ));
            graph.run = Some(push_node(
                &mut graph.nodes,
                PlannedNode {
                    type_name: LINEAGE_NODE_TYPE_JOB_RUN,
                    source_identifier: job_run_source_identifier(job, run_id),
                    // A run is named by the `runId` the event reports it under: that is the
                    // only name an OpenLineage run carries.
                    name: run_id.to_string(),
                },
            ));
        }
    }
    graph
}

/// The node one dataset an event listed contributes.
fn dataset_node(dataset: &LineageName) -> PlannedNode {
    PlannedNode {
        type_name: LINEAGE_NODE_TYPE_DATASET,
        source_identifier: dataset_source_identifier(dataset),
        name: dataset.name.clone(),
    }
}

/// Where `planned` sits in `nodes`, appending it when it is not there yet: a dataset an event
/// lists on both sides is ONE node of the graph it states.
fn push_node(nodes: &mut Vec<PlannedNode>, planned: PlannedNode) -> usize {
    match nodes.iter().position(|kept| *kept == planned) {
        Some(at) => at,
        None => {
            nodes.push(planned);
            nodes.len() - 1
        }
    }
}

/// Add every id of `stated` to `into`, once each and up to the bound a node reports its
/// neighbours by ([`MAX_LINEAGE_NODE_NEIGHBORS`]).
///
/// The graph is what every processed event states TOGETHER, so a further event about a node
/// adds the neighbours it names rather than replacing the ones the events before it named.
fn merge_neighbors(into: &mut Vec<String>, stated: &[String]) {
    for neighbor in stated {
        if into.len() >= MAX_LINEAGE_NODE_NEIGHBORS {
            return;
        }
        if !into.iter().any(|kept| kept == neighbor) {
            into.push(neighbor.clone());
        }
    }
}

impl ComAmazonawsGlueAwsglueState {
    /// The lineage node `identifier` addresses, when this catalog holds one.
    ///
    /// The ONE lookup a lineage node read resolves its identifier with
    /// ([`LineageNodeEntry::addressed_by`]), so the graph a post built and the graph a read
    /// serves cannot disagree about which identifiers reach a node. The walk is over a map
    /// keyed by each node's own identifier, so the node answered for one identifier is the same
    /// on every call, and it is bounded by [`MAX_LINEAGE_NODES`].
    #[must_use]
    pub fn lineage_node(&self, identifier: &str) -> Option<&LineageNodeEntry> {
        self.lineage_nodes
            .get(identifier)
            .or_else(|| {
                self.lineage_nodes
                    .values()
                    .find(|node| node.addressed_by(identifier))
            })
    }

    /// Whether this catalog can still take the `wanted` nodes a post would add to its graph
    /// ([`MAX_LINEAGE_NODES`]).
    #[must_use]
    pub fn can_store_lineage_nodes(&self, wanted: usize) -> bool {
        self.lineage_nodes.len().saturating_add(wanted) <= MAX_LINEAGE_NODES
    }

    /// How many nodes of `posted`'s graph this catalog does not hold yet.
    #[must_use]
    pub fn unheld_lineage_node_count(&self, posted: &PostedLineageEvent) -> usize {
        event_graph(posted)
            .nodes
            .iter()
            .filter(|planned| !self.lineage_nodes.contains_key(&planned.source_identifier))
            .count()
    }

    /// Record the nodes and the edges `posted` contributes, as of the clock `now`.
    ///
    /// The ONE place a lineage node is created or moved on, so no later path can shape the
    /// graph differently. A node this catalog already holds KEEPS its `LineageNodeId` and its
    /// creation instant and takes the latest event's instant and run state; an event naming a
    /// thing for the first time mints that node's id and dates it. The edges the event states
    /// are ADDED to the ones already recorded, because the graph is what every processed event
    /// states together.
    ///
    /// `now` is the only clock reading here, and it dates the catalog's own WRITE: what a node
    /// reports about the thing it stands for is the instant the EVENT states, so two readers
    /// of one graph see one answer however long after the post they ask.
    pub fn record_lineage_event(
        &mut self,
        posted: &PostedLineageEvent,
        now: ::std::time::SystemTime,
    ) {
        let graph = event_graph(posted);
        let recorded_at = super::to_date_time(now);
        // What this event reports about a run, for the two kinds of node that report one: the
        // run itself and the JOB it is one execution of. A dataset event reports no run.
        let reported_run = match &posted.report {
            LineageEventReport::Run {
                run_id, event_type, ..
            } => Some(ReportedRun {
                run_id: run_id.clone(),
                status: event_type.clone(),
                event_instant: posted.event_instant,
            }),
            LineageEventReport::Dataset { .. } => None,
        };

        // Every node of the graph resolved to its id: the one this catalog already holds for
        // it, or a minted one for a thing this event is the first to name.
        let mut ids: Vec<String> = Vec::with_capacity(graph.nodes.len());
        for planned in &graph.nodes {
            let reports_the_run = matches!(
                planned.type_name,
                LINEAGE_NODE_TYPE_JOB | LINEAGE_NODE_TYPE_JOB_RUN
            );
            let run = reported_run.as_ref().filter(|_| reports_the_run);
            let id = match self.lineage_nodes.get_mut(&planned.source_identifier) {
                Some(held) => {
                    // A later event about one thing reports a later state of it: the node
                    // stands at the instant of the latest event naming it, and the run it
                    // reports is the one that event reported, as that event left it. An event
                    // stating an EARLIER instant is a report about what already happened, so it
                    // leaves both where they are.
                    if instant_order(&posted.event_instant) >= instant_order(&held.event_timestamp)
                    {
                        held.event_timestamp = posted.event_instant;
                        if let Some(run) = run {
                            held.report_run(run);
                        }
                    }
                    // The record was written by this event whatever it reported about the
                    // thing, so the instant the catalog last wrote it is this one.
                    held.updated_at = recorded_at;
                    held.id.clone()
                }
                None => {
                    if self.lineage_nodes.len() >= MAX_LINEAGE_NODES {
                        // Past the ceiling nothing new is recorded; the nodes this catalog
                        // does hold still take the event's edges.
                        String::new()
                    } else {
                        let id = super::new_generated_identifier();
                        let mut node = LineageNodeEntry {
                            id: id.clone(),
                            type_name: planned.type_name.to_string(),
                            source_identifier: planned.source_identifier.clone(),
                            name: planned.name.clone(),
                            event_timestamp: posted.event_instant,
                            run_id: None,
                            run_status: None,
                            run_ended_at: None,
                            created_at: recorded_at,
                            updated_at: recorded_at,
                            upstream_node_ids: Vec::new(),
                            downstream_node_ids: Vec::new(),
                        };
                        if let Some(run) = run {
                            node.report_run(run);
                        }
                        self.lineage_nodes
                            .insert(planned.source_identifier.clone(), node);
                        id
                    }
                }
            };
            ids.push(id);
        }

        // The ends of the edges the event states. A run event reports that a JOB read some
        // datasets and wrote others, and the JOB is the node BETWEEN the data: a dataset the
        // job wrote is downstream of the job and one it read is upstream of it, so a client
        // walking a dataset's lineage reaches the job that produced it and, from there, what
        // that job read. The RUN reports those same two sides as its own record of what that
        // one execution did, which is why it is not a step of the path between two datasets.
        let input_ids = resolved(&ids, &graph.inputs);
        let output_ids = resolved(&ids, &graph.outputs);
        let job_ids = resolved(&ids, &graph.job.into_iter().collect::<Vec<usize>>());

        for (at, planned) in graph.nodes.iter().enumerate() {
            let Some(node) = self.lineage_nodes.get_mut(&planned.source_identifier) else {
                continue;
            };
            let id = node.id.clone();
            let mut upstream: Vec<String> = Vec::new();
            let mut downstream: Vec<String> = Vec::new();
            if graph.outputs.contains(&at) {
                upstream.extend(job_ids.iter().cloned());
            }
            if graph.inputs.contains(&at) {
                downstream.extend(job_ids.iter().cloned());
            }
            if graph.run == Some(at) || graph.job == Some(at) {
                upstream.extend(input_ids.iter().cloned());
                downstream.extend(output_ids.iter().cloned());
            }
            upstream.retain(|neighbor| *neighbor != id);
            downstream.retain(|neighbor| *neighbor != id);
            merge_neighbors(&mut node.upstream_node_ids, &upstream);
            merge_neighbors(&mut node.downstream_node_ids, &downstream);
        }
    }
}

/// The ids `ids` holds at `wanted`, once each and in the order they were named; an id a node
/// past the store's ceiling was not given names no node.
fn resolved(ids: &[String], wanted: &[usize]) -> Vec<String> {
    let mut picked: Vec<String> = Vec::new();
    for at in wanted {
        let Some(id) = ids.get(*at).filter(|id| !id.is_empty()) else {
            continue;
        };
        if !picked.contains(id) {
            picked.push(id.clone());
        }
    }
    picked
}
