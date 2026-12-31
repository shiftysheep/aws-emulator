// SPDX-License-Identifier: CC0-1.0

//! What a batch evaluation job DOES: read the agent sessions out of the log groups it was
//! pointed at, and write one result per session where its output configuration says the
//! results go.
//!
//! WHY THIS EXISTS. `StartBatchEvaluation` answers 202 Accepted and a client then reads the
//! results out of CloudWatch Logs — "Batch evaluations pull agent traces from CloudWatch Logs
//! […] and run specified evaluators and insights against them". A job that only moved through
//! its statuses would leave that client reading an empty log group forever, so the run is
//! carried out here: the sessions are DISCOVERED in the groups the data source names and a
//! result event is DELIVERED for each of them, through CloudWatch Logs' own ingest path, so a
//! reader of the destination group and this plane's own counters cannot disagree about how
//! many sessions the job got through.
//!
//! WHAT A SESSION IS, in a log group of agent traces: a span naming it. `serviceNames` is "the
//! service name of the agent, which matches the `service.name` resource attribute in its
//! traces" (source: smithy_query query="shape" shape="CloudWatchLogsSourceConfig", member
//! `serviceNames`), so a span is read for the service it belongs to and for the session it
//! belongs to, wherever in the record those attributes sit — a trace record nests its
//! attributes differently depending on who wrote it, so the reading
//! ([`span_attribute`]) looks for the attribute by NAME rather than at a fixed path, and
//! understands both the plain member form and the key/value form an OpenTelemetry attribute
//! list carries. Nothing is inferred from a record that names no session: a group of records
//! that are not agent spans yields no session at all.
//!
//! WHAT IS WRITTEN is a RESULT carrying the RATING one evaluator gave one session: one event per
//! session per evaluator, with the job that evaluated it, the session, the trace its spans belong
//! to, the log group they were read from, the evaluator it belongs to and the score it was rated
//! with — the value, the label that value falls under and the sentence saying what was measured.
//! No judge model runs in this emulator, so that score is never a model's opinion: it is a
//! MEASUREMENT over the session's own spans and the ground truth the start stated for it
//! ([`super::rate_session`]), and the very same measurement is what the job's per-evaluator
//! summaries are folded from and what the datapoint published into its metrics namespace carries.
//!
//! WHERE THE SCORES GO beside the results: one CloudWatch datapoint per score, into the metrics
//! namespace the start resolved for the job ([`super::publish_evaluation_scores`]) — which is
//! what a dashboard plots and an alarm is evaluated against, so a run that rated sessions and
//! published nothing would leave every metrics consumer of batch evaluation reading an empty
//! namespace. A run that rated no session publishes nothing at all.
//!
//! WHERE it is written is the destination the start already resolved
//! ([`super::resolved_output_config`]): the dedicated results group under the stream of the
//! job's own run, or — under `SOURCE_LOG_GROUP` — back into the very log group that session's
//! spans were read from. The write is the one vended-logs write this workspace makes
//! ([`::service_common::cloudwatch_logs::delivered_over`]), so the group and the stream are
//! created and the events go in as ingestions of the destination group.
//!
//! The run is BOUNDED, because a caller chooses both how many groups it points the job at and
//! how much is in them: at most [`MAX_SOURCE_LOG_GROUPS`] groups are read, at most
//! [`MAX_EVENTS_READ_PER_LOG_GROUP`] records of each, at most
//! [`MAX_SESSIONS_PER_BATCH_EVALUATION`] sessions are evaluated, and the runs this service
//! carries out at once are bounded by the start's own run slots.
//!
//! WHAT THIS IS NOT a second copy of: `Evaluate` reads the spans a REQUEST submits, as the
//! modelled `Document`s they arrive as, to decide whether one unit's span data is complete.
//! This module reads the records a LOG GROUP holds, as the JSON text CloudWatch Logs holds
//! them as, to find which sessions are in it. The attribute names both read are the
//! conventions' own, not a reading either of them invented.
//!
//! It is also BEST EFFORT, as every cross-service delivery of this tree is: a destination the
//! account has since deleted, or an emulator assembled without CloudWatch Logs to read and
//! write, leaves the job with the sessions it got through and is traced rather than failing a
//! start the caller has already been answered for.

use std::collections::BTreeMap;

use ::serde_json::Value;

use crate::ops::types::{CloudWatchFilterConfig, CloudWatchLogsSource, DataSourceConfig, OutputConfig};

/// The most source log groups one run reads: `logGroupNames` is `@length(max: 10)` (source:
/// smithy_query query="shape" shape="CloudWatchLogsSource"), which is the most a caller can
/// name, and a prefix resolves to no more groups than that.
pub const MAX_SOURCE_LOG_GROUPS: usize = 10;

/// The most records one run reads out of ONE source log group. An EMULATOR ceiling: a group a
/// client has been writing traces to holds more records than a job needs to walk to find the
/// sessions in it.
pub const MAX_EVENTS_READ_PER_LOG_GROUP: usize = 2_000;

/// The most sessions one run evaluates: `CloudWatchFilterConfig$sessionIds` is
/// `@length(max: 500)` (source: smithy_query query="shape" shape="CloudWatchFilterConfig"), so
/// 500 is the most sessions a caller can name for one job.
pub const MAX_SESSIONS_PER_BATCH_EVALUATION: usize = 500;

/// The most EVALUATORS one run leaves a result of: "Maximum of 10 evaluators" (source:
/// smithy_query query="operation" operation="StartBatchEvaluation", member `evaluators`), which
/// `EvaluatorList` carries as its `@length(max: 10)`, so the request boundary refuses a longer
/// list before a job is started. The run holds to it AGAIN here, because what it multiplies by
/// is a list a caller chose and a bound it cannot reach is no bound.
pub const MAX_EVALUATORS_PER_BATCH_EVALUATION: usize = 10;

/// The most results one run writes: a result belongs to one session under one evaluator, so
/// the run's output is the PRODUCT of the two factors above, and that product — not each factor
/// on its own — is what one accepted start can make this process hold in memory before a write.
pub const MAX_RESULTS_PER_BATCH_EVALUATION: usize =
    MAX_SESSIONS_PER_BATCH_EVALUATION * MAX_EVALUATORS_PER_BATCH_EVALUATION;

/// How long one run may take from end to end. An EMULATOR bound and the last one: a run that
/// cannot get through its sources and its writes inside it is given up rather than left reading
/// and writing for as long as it likes.
pub const BATCH_EVALUATION_RUN_CEILING: ::std::time::Duration =
    ::std::time::Duration::from_secs(60);

/// How deep into one trace record the attribute reading looks. A span nests its attributes
/// under a resource, a scope and the span itself, and a bounded walk is what keeps a record
/// a caller wrote from costing the run unbounded work.
///
/// Deep enough for the OTLP/JSON envelope an exporter writes a span in, which nests a span's own
/// attribute entries nine levels down (`resourceSpans` → the resource span → `scopeSpans` → the
/// scope span → `spans` → the span → `attributes` → the entry → its value): a record in that
/// envelope names its session and its content on the span, so a shallower walk would read a span
/// as belonging to no session at all.
pub const MAX_SPAN_DEPTH: usize = 12;

/// The attribute naming the SESSION a span belongs to, in the spellings a trace record carries
/// it in: the OpenTelemetry `session.id` attribute, and the same name as a plain member.
/// Matched by name rather than by path; see this module's header.
const SESSION_ATTRIBUTE_NAMES: [&str; 2] = ["session.id", "sessionId"];

/// The attribute naming the SERVICE a span belongs to — "matches the `service.name` resource
/// attribute in its traces" — in the same two spellings.
const SERVICE_ATTRIBUTE_NAMES: [&str; 2] = ["service.name", "serviceName"];

/// The attribute naming the TRACE a span belongs to, which is what a job restricted to
/// particular traces of a session is restricted by.
const TRACE_ATTRIBUTE_NAMES: [&str; 3] = ["trace.id", "traceId", "trace_id"];

/// What one span of a trace record says about where it belongs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpanReading {
    /// The session the span belongs to, or `None` for a record naming none — which is a record
    /// this run reads no session out of.
    pub session_id: Option<String>,
    /// The service the span belongs to, or `None` for a record naming none.
    pub service_name: Option<String>,
    /// The trace the span belongs to, or `None` for a record naming none.
    pub trace_id: Option<String>,
    /// Whether the record is one a batch evaluation itself WROTE ([`RESULT_RECORD_NAME`])
    /// rather than an agent span: a results destination may be the very group the traces were
    /// read from, so a run has to tell the two apart.
    pub is_evaluation_result: bool,
}

/// Read one log record of a source group as an agent span.
///
/// `None` for a record that is not a JSON document at all: a group of records that are not
/// agent traces yields no session, rather than a session read out of arbitrary text.
#[must_use]
pub fn span_reading(message: &str) -> Option<SpanReading> {
    let document: Value = ::serde_json::from_str(message).ok()?;
    Some(span_reading_of(&document))
}

/// The same reading, of a record already read as the JSON document it is — which is what the run
/// itself holds, because the SPANS of a session are what its score is measured from
/// ([`super::rate_session`]) and a record is parsed once for both.
#[must_use]
pub fn span_reading_of(document: &Value) -> SpanReading {
    SpanReading {
        session_id: span_attribute(document, &SESSION_ATTRIBUTE_NAMES),
        service_name: span_attribute(document, &SERVICE_ATTRIBUTE_NAMES),
        trace_id: span_attribute(document, &TRACE_ATTRIBUTE_NAMES),
        is_evaluation_result: document
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name == RESULT_RECORD_NAME),
    }
}

/// Whether an attribute SPELLED one way is the attribute wanted: the comparison ignores case
/// and the separators a trace record spells an attribute with, so `session.id`, `sessionId` and
/// `session_id` are one name. It is the whole name that has to match: a member whose name merely
/// ENDS with the wanted one (`parent_session_id`) names something else.
fn same_attribute(spelled: &str, wanted: &str) -> bool {
    let normalise = |name: &str| {
        name.chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect::<String>()
    };
    normalise(spelled) == normalise(wanted)
}

/// The value one of `names` is carried under anywhere in `document`, in either of the two
/// forms a trace record carries an attribute in: a plain member (`{"session.id": "s"}`) and the
/// key/value entry of an OpenTelemetry attribute list (`{"key": "session.id", "value":
/// {"stringValue": "s"}}`).
#[must_use]
pub fn span_attribute(document: &Value, names: &[&str]) -> Option<String> {
    attribute_at(document, names, MAX_SPAN_DEPTH, attribute_string)
}

/// The same reading for an attribute carrying the span's CONTENT rather than its identity: the
/// value is read for the text it holds whatever shape it has
/// ([`super::attribute_leaf_text`]), because an instrumentation carries a prompt or an answer as
/// text, as an OTLP typed value or as the structure of a chat-message list.
#[must_use]
pub fn span_attribute_text(document: &Value, names: &[&str]) -> Option<String> {
    attribute_at(document, names, MAX_SPAN_DEPTH, super::attribute_leaf_text)
        .filter(|text| !text.trim().is_empty())
}

/// [`span_attribute`] with the depth left to walk ([`MAX_SPAN_DEPTH`]) and the reading of one
/// attribute's value, which is what the identity reading and the content reading differ in.
fn attribute_at(
    document: &Value,
    names: &[&str],
    depth: usize,
    read: fn(&Value) -> Option<String>,
) -> Option<String> {
    if depth == 0 {
        return None;
    }
    match document {
        Value::Object(members) => {
            // The key/value form first: an attribute list entry names the attribute in `key`
            // and holds it in `value`, so the member names of the entry itself say nothing.
            if let Some(key) = members.get("key").and_then(Value::as_str) {
                if names.iter().any(|wanted| same_attribute(key, wanted)) {
                    if let Some(held) = members.get("value").and_then(read) {
                        return Some(held);
                    }
                }
            }
            for (name, held) in members {
                if names.iter().any(|wanted| same_attribute(name, wanted)) {
                    if let Some(value) = read(held) {
                        return Some(value);
                    }
                }
            }
            members
                .values()
                .find_map(|held| attribute_at(held, names, depth - 1, read))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|held| attribute_at(held, names, depth - 1, read)),
        _ => None,
    }
}

/// One attribute's value as the string it names, in both the plain form and the typed form an
/// OpenTelemetry attribute value carries (`{"stringValue": "s"}`).
fn attribute_string(held: &Value) -> Option<String> {
    match held {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        Value::Object(members) => members
            .get("stringValue")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
        _ => None,
    }
}

/// Whether a span belonging to `service` is one this job evaluates: the job names exactly one
/// service, and a span of another service in the same group is not its own.
///
/// A span naming NO service is not excluded by this filter: it names no service to be told
/// apart by, and the session it belongs to is in the group the job was pointed at.
fn names_the_service(span: &SpanReading, service_names: &[String]) -> bool {
    let Some(named) = span.service_name.as_deref() else {
        return true;
    };
    service_names.is_empty() || service_names.iter().any(|wanted| wanted == named)
}

/// Whether the session (and trace) a span belongs to is one the job's filter admits.
///
/// `sessionIds` names "a list of specific session IDs to evaluate. If specified, only these
/// sessions are included" and `sessionTraceIds` "restrict evaluation to specific traces within a
/// session […] only the listed traces are evaluated" (source: smithy_query query="shape"
/// shape="CloudWatchFilterConfig") — so each one the request carried narrows the set and one it
/// left out narrows nothing. `timeRange` is not one of them: it selects SESSIONS rather than
/// spans ([`has_activity_in_range`]).
fn admitted_by_filter(
    span: &SpanReading,
    session_id: &str,
    filter: Option<&CloudWatchFilterConfig>,
) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    if let Some(named) = filter.session_ids.as_ref() {
        if !named.is_empty() && !named.iter().any(|wanted| wanted == session_id) {
            return false;
        }
    }
    if let Some(traces) = filter.session_trace_ids.as_ref() {
        if !traces.is_empty() {
            let Some(named) = traces
                .iter()
                .find(|named| named.session_id == session_id)
            else {
                return false;
            };
            // A span of a session whose traces are listed is evaluated only when it belongs to
            // one of them; a span naming no trace at all belongs to the session as a whole.
            if let Some(trace_id) = span.trace_id.as_deref() {
                if !named.trace_ids.is_empty()
                    && !named.trace_ids.iter().any(|wanted| wanted == trace_id)
                {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether a span recorded at `at` (epoch milliseconds) is ACTIVITY inside the job's time range —
/// which is what decides whether the SESSION it belongs to is one the job evaluates.
///
/// `timeRange` is "the time range filter for selecting sessions to evaluate", and its bounds say
/// what selects one: "only sessions with activity at or after this timestamp are included"
/// (`startTime`) and "only sessions with activity before this timestamp are included" (`endTime`)
/// (source: smithy_query query="shape" shape="CloudWatchFilterConfig,SessionFilterConfig"). So
/// the window is half-open — a span AT the start is activity inside it, one at the end is not —
/// and a bound the request left out bounds nothing on that side. A request carrying no range at
/// all leaves every session selected.
///
/// What it decides is SELECTION, not what a selected session is rated from: a session with
/// activity in the window is evaluated over everything it recorded, because the filter narrows
/// "which sessions are included" rather than which of a session's spans count.
#[must_use]
fn has_activity_in_range(at: i64, filter: Option<&CloudWatchFilterConfig>) -> bool {
    let Some(range) = filter.and_then(|filter| filter.time_range.as_ref()) else {
        return true;
    };
    if let Some(start) = range.start_time {
        if at < start.to_millis().unwrap_or(i64::MIN) {
            return false;
        }
    }
    if let Some(end) = range.end_time {
        if at >= end.to_millis().unwrap_or(i64::MAX) {
            return false;
        }
    }
    true
}

/// The log groups one run reads, for the `cloudWatchLogs` data source it was started with:
/// the groups the request NAMED, or the groups CloudWatch Logs holds under the prefixes it
/// named ("Specify this instead of `logGroupNames` to match log groups by prefix", source:
/// smithy_query query="shape" shape="CloudWatchLogsSource").
///
/// The resolution itself is the SHARED one of this service
/// ([`super::source_log_groups_over`]); what this states is the run's own ceiling on it.
async fn source_log_groups(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    source: &CloudWatchLogsSource,
) -> Vec<String> {
    super::source_log_groups_over(
        callback,
        region,
        &source.log_group_names.clone().unwrap_or_default(),
        &source.log_group_name_prefixes.clone().unwrap_or_default(),
        MAX_SOURCE_LOG_GROUPS,
    )
    .await
}

/// One session a run EVALUATED: the session itself, the trace its spans belong to, the log
/// group they were read from and the spans themselves.
#[derive(Debug, Clone)]
struct EvaluatedSession {
    session_id: String,
    /// The trace the session's spans belong to, or `None` where they name none.
    trace_id: Option<String>,
    source_log_group: String,
    /// The session's own spans, as the group holds them: what its score is MEASURED from
    /// ([`super::rate_session`]), bounded by [`MAX_SPANS_READ_PER_SESSION`].
    spans: Vec<Value>,
    /// Whether any of those spans is activity inside the job's time range
    /// ([`has_activity_in_range`]), which is what SELECTS this session: a session with none is
    /// not one the job evaluates, and a job whose filter carries no range selects every session
    /// its sources hold.
    has_activity_in_range: bool,
}

/// The most spans of ONE session a run keeps to measure that session by. An EMULATOR ceiling: a
/// long conversation holds more spans than a measurement of what it recorded needs, and the
/// whole run already holds at most [`MAX_EVENTS_READ_PER_LOG_GROUP`] records per group.
pub const MAX_SPANS_READ_PER_SESSION: usize = 64;

/// The sessions one run found, each with the trace its spans belong to and the log group they
/// were read from — in the order the run came across them, which is the order their results are
/// written in.
///
/// A session the job's `timeRange` did not select is left out of the answer altogether: that
/// filter selects SESSIONS by the activity they recorded inside the window
/// ([`has_activity_in_range`]), so a session is kept or dropped as a whole and a kept one is
/// rated from everything it recorded.
async fn discovered_sessions(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    source: &CloudWatchLogsSource,
) -> Vec<EvaluatedSession> {
    let mut found: Vec<EvaluatedSession> = Vec::new();
    let groups = source_log_groups(callback, region, source).await;
    // The walk over the records of those groups is the SHARED one of this service
    // ([`super::for_each_span`]); what this states is the FOLD a run makes of each span.
    super::for_each_span(
        callback,
        region,
        &groups,
        MAX_EVENTS_READ_PER_LOG_GROUP,
        |group, event, document, span| {
            if found.len() >= MAX_SESSIONS_PER_BATCH_EVALUATION {
                return ::std::ops::ControlFlow::Break(());
            }
            if span.is_evaluation_result {
                // A result this service WROTE is not an agent span, and the session it names
                // was evaluated rather than recorded by the agent: a job whose results land
                // beside the traces they were computed from would otherwise read its own and
                // another job's results back as sessions of their own.
                return ::std::ops::ControlFlow::Continue(());
            }
            let Some(session_id) = span.session_id.clone() else {
                return ::std::ops::ControlFlow::Continue(());
            };
            if !names_the_service(span, &source.service_names) {
                return ::std::ops::ControlFlow::Continue(());
            }
            if !admitted_by_filter(span, &session_id, source.filter_config.as_ref()) {
                return ::std::ops::ControlFlow::Continue(());
            }
            let in_range = has_activity_in_range(event.timestamp, source.filter_config.as_ref());
            // One session is evaluated once, however many of its spans the group holds, and it
            // belongs to the group and the trace its first span was read from — but EVERY span of
            // it the filter admitted counts towards what the session recorded, which is what its
            // score is measured from, and ONE of them inside the time range is what selects it.
            if let Some(held) = found
                .iter_mut()
                .find(|held| held.session_id == session_id)
            {
                if held.spans.len() < MAX_SPANS_READ_PER_SESSION {
                    held.spans.push(document.clone());
                }
                held.has_activity_in_range |= in_range;
                return ::std::ops::ControlFlow::Continue(());
            }
            found.push(EvaluatedSession {
                session_id,
                trace_id: span.trace_id.clone(),
                source_log_group: group.to_string(),
                spans: vec![document.clone()],
                has_activity_in_range: in_range,
            });
            ::std::ops::ControlFlow::Continue(())
        },
    )
    .await;
    // The sessions the time range selected, in the order they were found: one it did not select
    // is no session of this job at all, so it is neither rated, counted nor written up.
    found.retain(|session| session.has_activity_in_range);
    found
}

/// The result one evaluated session leaves behind under ONE of the job's evaluators, as the log
/// event it is written as.
///
/// It carries the RATING that evaluator gave the session ([`super::rate_session`]): the score it
/// measured, the label that score fell under and the sentence saying what was measured, beside
/// the job that evaluated the session, the session, the trace its spans belong to, the log group
/// they were read from, the evaluator the result belongs to and the insights the job runs. The
/// score is a MEASUREMENT over the session's own spans and the ground truth the start stated for
/// it — no judge model runs in this emulator, so nothing here is a model's opinion — and the same
/// rating is what the job's per-evaluator summaries are folded from and what the datapoint
/// published into its metrics namespace carries.
///
/// It is written as the evaluation-result event of the GenAI convention this service's traces
/// are in — [`RESULT_RECORD_NAME`], carrying the TRACE the session's spans belong to and an
/// `attributes` map with the `session.id` and `service.name` of the session, the response it is
/// the result for, the evaluator it belongs to, the rating and the job itself under this
/// service's own attribute namespace — because a client reading a results group reads these
/// records beside the spans they were computed from and tells one session's result from
/// another's by those members.
///
/// The job is carried by every identity a reader attributes a record to it by: its ARN, its id,
/// its name, and the RUN of it that wrote the record. One job has exactly one run here, named by
/// the job's own id — the same id the job's results stream is named after
/// ([`super::results_log_stream`]) — so the run id a record carries IS that job id rather than an
/// identity of its own, and a reader of a group several jobs write into resolves a record to the
/// run that left it without resolving its ARN.
#[must_use]
fn result_event(
    job: &super::BatchEvaluationRecord,
    session: &EvaluatedSession,
    evaluator_id: Option<&str>,
    service_name: &str,
    rated: &super::SessionRating,
) -> String {
    let insights: Vec<Value> = job
        .insights
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|insight| Value::String(insight.insight_id))
        .collect();
    ::serde_json::json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": RESULT_RECORD_NAME,
        "traceId": session.trace_id,
        "attributes": {
            "session.id": session.session_id,
            "service.name": service_name,
            "gen_ai.response.id": session.trace_id,
            "gen_ai.evaluation.name": evaluator_id,
            "gen_ai.evaluation.score.value": rated.value,
            "gen_ai.evaluation.score.label": rated.label,
            "gen_ai.evaluation.explanation": rated.explanation,
            "aws.bedrock_agentcore.evaluation_job.arn": job.batch_evaluation_arn,
            "aws.bedrock_agentcore.evaluation_job.id": job.batch_evaluation_id,
            "aws.bedrock_agentcore.evaluation_job.run_id": job.batch_evaluation_id,
            "aws.bedrock_agentcore.evaluation_job.name": job.name,
        },
        "batchEvaluationId": job.batch_evaluation_id,
        "batchEvaluationArn": job.batch_evaluation_arn,
        "batchEvaluationName": job.name,
        "sessionId": session.session_id,
        "evaluatorId": evaluator_id,
        "sourceLogGroupName": session.source_log_group,
        "insights": insights,
    })
    .to_string()
}

/// What one of these records IS, under the name a trace record carries: the evaluation-result
/// event of the GenAI convention, which is what a batch evaluation's own results are.
const RESULT_RECORD_NAME: &str = "gen_ai.evaluation.result";

/// Carry out the run of the batch evaluation job `batch_evaluation_id`: discover the sessions
/// its data source holds, rate each of them with each of the job's evaluators, write one result
/// per session where its output configuration says the results go, publish one datapoint per
/// score where it says the metrics go, and record the sessions and the scores on the job itself.
///
/// The START sets this going and does not wait for it — the response is 202 Accepted and the
/// job's status is the clock's ([`super::BatchEvaluationRecord::status_as_of`]) — so this is a
/// task of this process, reading and writing CloudWatch Logs over the in-process callback into
/// this same emulator, inside one of the service's own run slots (`runs`). Holds NO state guard
/// across an await: the store is locked to read what the job was started with and again to
/// record what the run came to.
///
/// The whole run is bounded by [`BATCH_EVALUATION_RUN_CEILING`] as well as by the ceilings on
/// what it reads and writes, and the task carrying it is registered on the store
/// ([`super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::batch_evaluation_runs`]),
/// so it can be stopped: a delete of the job aborts it.
pub async fn run_batch_evaluation<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
    region: String,
    batch_evaluation_id: String,
    runs: ::std::sync::Arc<::tokio::sync::Semaphore>,
) {
    let Some(state) = super::service_state(&*engine) else {
        return;
    };
    // The job is told its run is OVER however this run ends, because that report is what lets it
    // SETTLE ([`super::BatchEvaluationRecord::finished_at`]): the report is made from a value
    // dropped at the end of the run, so a run that was given up at its ceiling, cancelled with
    // the task carrying it, or ended by a panic in a step of it still reports — a run that ended
    // without reporting would leave its job announcing work in progress that nothing is carrying
    // out until the ceiling had passed on top of the span.
    let _over = RunOver {
        state: state.clone(),
        batch_evaluation_id: batch_evaluation_id.clone(),
    };
    let bounded = ::tokio::time::timeout(
        BATCH_EVALUATION_RUN_CEILING,
        carry_out(
            &*engine,
            &state,
            &callback,
            &region,
            &batch_evaluation_id,
            &runs,
        ),
    )
    .await;
    if bounded.is_err() {
        ::tracing::warn!(
            batch_evaluation_id = %batch_evaluation_id,
            ceiling_seconds = BATCH_EVALUATION_RUN_CEILING.as_secs(),
            "this batch evaluation's run was given up at its ceiling, so the sessions it had not \
             got through are left unevaluated",
        );
    }
}

/// Reports the run of one batch evaluation job as OVER when it is dropped — and gives up the
/// slot the task carrying it was registered in, so nothing is left holding a handle to a task
/// that has finished.
///
/// A DROP is what makes the report, rather than a statement at the end of the run, because every
/// way a run can end has to make it: the run got through its sessions, found none to get through,
/// was given up at [`BATCH_EVALUATION_RUN_CEILING`], was aborted with its task, or a step of it
/// panicked. The job settles on that report beside the clock
/// ([`super::BatchEvaluationRecord::finished_at`]), so a run that ended without making it would
/// hold its job in `IN_PROGRESS` for as long as a run could still have been going.
struct RunOver {
    state: ::engine::ServiceState<super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState>,
    batch_evaluation_id: String,
}

impl Drop for RunOver {
    fn drop(&mut self) {
        let mut store = self.state.lock();
        if let Some(held) = store.batch_evaluations.get_mut(&self.batch_evaluation_id) {
            held.record_run_finished(::std::time::SystemTime::now());
        }
        store
            .batch_evaluation_runs
            .remove(&self.batch_evaluation_id);
    }
}

/// The run itself, which [`run_batch_evaluation`] bounds.
async fn carry_out<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    batch_evaluation_id: &str,
    runs: &::tokio::sync::Semaphore,
) {
    // One of the service's own run slots: the reads and writes a run makes are work this
    // process does on its own, so the number of runs doing them at once is bounded whatever a
    // caller looping on the start asks for. A run waits for a slot rather than giving up, since
    // the job it belongs to has already been accepted.
    let Ok(_slot) = runs.acquire().await else {
        // The slots are gone, which happens only where the service itself is shutting down.
        return;
    };
    let Some(job) = state
        .lock()
        .batch_evaluations
        .get(batch_evaluation_id)
        .cloned()
    else {
        // The job was deleted before its run got going, so there is nothing to evaluate and
        // nowhere to record it.
        return;
    };
    // Only a job whose traces come from CloudWatch Logs has log groups to read: one pointed at
    // an online evaluation configuration names sessions this plane holds none of, so its run
    // finds none.
    let DataSourceConfig::cloudWatchLogs(source) = job.data_source_config.clone() else {
        return;
    };
    let found = discovered_sessions(callback, region, &source).await;
    if found.is_empty() {
        return;
    }

    // Where each session's result goes, by destination group: the group the start resolved, or
    // the source group the session's own spans were read from.
    let OutputConfig::cloudWatchConfig(destination) = job.output_config.clone();
    let log_stream = destination
        .log_stream_name
        .clone()
        .unwrap_or_else(|| super::results_log_stream(&job.batch_evaluation_id));
    let mut written: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // The service whose sessions this job evaluates, which is the one its data source names.
    let service_name = source.service_names.first().cloned().unwrap_or_default();
    // One result per session per EVALUATOR, as `Evaluate` answers one result per unit per
    // evaluator: a result belongs to the evaluator it is the result of, so a job running two of
    // them leaves one result of each for every session. A job that names no evaluator at all
    // leaves the session's result under no evaluator. The list a caller chose is held to the
    // documented maximum here as well as at the start, because it is a factor this run
    // MULTIPLIES by.
    let mut evaluator_ids: Vec<Option<String>> = match job.evaluators.as_ref() {
        Some(asked_for) if !asked_for.is_empty() => asked_for
            .iter()
            .map(|evaluator| Some(evaluator.evaluator_id.clone()))
            .collect(),
        _ => vec![None],
    };
    evaluator_ids.truncate(MAX_EVALUATORS_PER_BATCH_EVALUATION);
    let mut results = 0_usize;
    let mut scores: Vec<super::EvaluationScore> = Vec::new();
    for session in &found {
        let into = if destination.result_destination == super::RESULT_DESTINATION_SOURCE_LOG_GROUP {
            session.source_log_group.clone()
        } else {
            destination
                .log_group_name
                .clone()
                .unwrap_or_else(|| super::DEFAULT_RESULTS_LOG_GROUP.to_string())
        };
        // What this session RECORDED, measured against the ground truth the start stated for it:
        // the one measurement every surface of this score reports, taken once per session per
        // evaluator ([`super::rate_session`]).
        let ground_truth =
            super::ground_truth_for(job.evaluation_metadata.as_ref(), &session.session_id);
        for evaluator_id in &evaluator_ids {
            if results >= MAX_RESULTS_PER_BATCH_EVALUATION {
                // The product of the two factors is this run's own ceiling: past it the results
                // it has built are written and the rest are not held in memory at all.
                break;
            }
            results = results.saturating_add(1);
            let rated = super::rate_session(&session.spans, ground_truth);
            written.entry(into.clone()).or_default().push(result_event(
                &job,
                session,
                evaluator_id.as_deref(),
                &service_name,
                &rated,
            ));
            scores.push(super::EvaluationScore {
                session_id: session.session_id.clone(),
                evaluator_id: evaluator_id.clone(),
                value: rated.value,
                label: rated.label.to_string(),
            });
        }
        // One session's results are one step of this run: handing the runtime back between them
        // is what lets the ceiling above, a cancellation and a shutdown land while a job with
        // many sessions is being written up.
        ::tokio::task::yield_now().await;
    }
    for (into, records) in written {
        if !::service_common::cloudwatch_logs::delivered_over(
            callback, region, &into, &log_stream, &records,
        )
        .await
        {
            ::tracing::warn!(
                batch_evaluation_id = %job.batch_evaluation_id,
                log_group = %into,
                log_stream = %log_stream,
                results = records.len(),
                "the results of this batch evaluation could not be written to the log group it \
                 was started to write them to, so a client reading them there will find none",
            );
        }
    }

    // Which sessions the run got through, and what each evaluator rated them, is recorded on the
    // job, so its counters and its per-evaluator summaries report what the run really evaluated.
    // The record is re-read, because a delete may have removed the job while the run was reading
    // its sources: a job that is gone takes no scores and publishes no metrics.
    let mut recorded = false;
    {
        let mut store = state.lock();
        if let Some(held) = store.batch_evaluations.get_mut(batch_evaluation_id) {
            held.evaluated_sessions = found
                .into_iter()
                .map(|session| session.session_id)
                .collect();
            held.scores.clone_from(&scores);
            recorded = true;
        }
    }
    // The scores reach the metrics namespace the job's output configuration resolved to, which is
    // where a dashboard and an alarm over this evaluation read them. Published with no store
    // guard of this service held, because it takes CloudWatch's own.
    if recorded {
        super::publish_evaluation_scores(
            engine,
            destination.metrics_namespace.as_deref().unwrap_or_default(),
            // The job these scores belong to, as the series of one run names it: the service
            // whose sessions were evaluated and the job that evaluated them.
            &super::ScoredJob {
                service_name: service_name.clone(),
                evaluation_job_arn: job.batch_evaluation_arn.clone(),
            },
            &scores,
            ::std::time::SystemTime::now(),
        );
    }
}

/// The bounds a run of this plane holds to; see this module's header.
///
/// Registering the task carrying a run on the store is what keeps it STOPPABLE: the slot is
/// keyed by the job, a run that has finished gives it up ([`run_batch_evaluation`]), and a
/// delete of the job aborts whatever is still in it ([`Self::stop_batch_evaluation_run`]).
impl super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// Hold the task carrying the run of `batch_evaluation_id`, so that run can be stopped.
    ///
    /// Bounded by [`super::MAX_BATCH_EVALUATIONS`], the ceiling on the jobs themselves: a slot
    /// whose task has finished is dropped first, and once the ceiling is reached the oldest
    /// finished slot gives way, so a caller looping on the start cannot grow this map without
    /// end.
    pub fn register_batch_evaluation_run(
        &mut self,
        batch_evaluation_id: &str,
        run: ::tokio::task::JoinHandle<()>,
    ) {
        self.batch_evaluation_runs
            .retain(|_, held| !held.is_finished());
        if self.batch_evaluation_runs.len() >= super::MAX_BATCH_EVALUATIONS {
            // Every slot is a run still going; this one is the job that was just accepted, so
            // it is carried out without a slot of its own rather than taking another's.
            return;
        }
        if let Some(replaced) = self
            .batch_evaluation_runs
            .insert(batch_evaluation_id.to_string(), run)
        {
            // One job has one run: an earlier one under the same id has nothing left to write.
            replaced.abort();
        }
    }

    /// Stop the run of `batch_evaluation_id`, for a delete that removed the job it was
    /// evaluating: there is nothing left for it to record, so it is aborted rather than left
    /// reading log groups for a job no caller can read.
    pub fn stop_batch_evaluation_run(&mut self, batch_evaluation_id: &str) {
        if let Some(run) = self.batch_evaluation_runs.remove(batch_evaluation_id) {
            run.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a span is read for the session and the service it belongs to by the NAME of those
    /// attributes, wherever in the record they sit and in either of the two forms a trace
    /// record carries an attribute in.
    #[test]
    fn a_span_is_read_for_the_session_and_service_it_names() {
        // (case, the record as the group holds it, the session it names, the service it names)
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "a flat record",
                r#"{"session.id": "sess-1", "service.name": "checkout-agent"}"#,
                Some("sess-1"),
                Some("checkout-agent"),
            ),
            (
                "the camel-cased spellings",
                r#"{"sessionId": "sess-2", "serviceName": "support-agent"}"#,
                Some("sess-2"),
                Some("support-agent"),
            ),
            (
                "nested under a resource and the span's own attributes",
                r#"{"resource": {"attributes": {"service.name": "nightly-agent"}},
                    "attributes": {"session.id": "sess-3"}}"#,
                Some("sess-3"),
                Some("nightly-agent"),
            ),
            (
                "an OpenTelemetry attribute list",
                r#"{"resource": {"attributes": [
                       {"key": "service.name", "value": {"stringValue": "otel-agent"}}]},
                    "attributes": [
                       {"key": "session.id", "value": {"stringValue": "sess-4"}}]}"#,
                Some("sess-4"),
                Some("otel-agent"),
            ),
            (
                "a record naming no session",
                r#"{"service.name": "checkout-agent", "name": "invoke"}"#,
                None,
                Some("checkout-agent"),
            ),
            (
                "an empty session attribute, which names no session",
                r#"{"session.id": "", "service.name": "checkout-agent"}"#,
                None,
                Some("checkout-agent"),
            ),
        ];
        for (case, message, session, service) in rows {
            let read = span_reading(message)
                .unwrap_or_else(|| panic!("case {case:?}: expected {message} to read as a span"));
            assert_eq!(
                read.session_id.as_deref(),
                *session,
                "case {case:?}: expected the session {session:?}, got {read:?}"
            );
            assert_eq!(
                read.service_name.as_deref(),
                *service,
                "case {case:?}: expected the service {service:?}, got {read:?}"
            );
        }
        // A record that is not a JSON document at all is no span.
        for (case, message) in [
            ("plain text", "started session sess-5"),
            ("an empty record", ""),
        ] {
            assert!(
                span_reading(message).is_none(),
                "case {case:?}: expected {message:?} to read as no span at all"
            );
        }
    }

    /// RULE: a span of ANOTHER service is not one the job evaluates, while a span naming no
    /// service at all is in the group the job was pointed at and is read.
    #[test]
    fn only_the_services_the_job_names_are_evaluated() {
        let service_names = vec!["checkout-agent".to_string()];
        // (case, the service a span names, whether the job evaluates it)
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("the service the job names", Some("checkout-agent"), true),
            ("another service in the same group", Some("search-agent"), false),
            ("a name differing only in case", Some("Checkout-Agent"), false),
            ("a span naming no service", None, true),
        ];
        for (case, named, expected) in rows {
            let span = SpanReading {
                session_id: Some("sess-1".to_string()),
                service_name: named.map(ToString::to_string),
                trace_id: None,
                is_evaluation_result: false,
            };
            assert_eq!(
                names_the_service(&span, &service_names),
                *expected,
                "case {case:?}: expected the span of {named:?} to be evaluated: {expected}"
            );
        }
    }

    /// RULE: a record a batch evaluation itself WROTE is not an agent span, so a results
    /// destination that is the very group the traces were read from cannot make one job's
    /// results another job's sessions.
    #[test]
    fn a_result_this_service_wrote_is_not_an_agent_span() {
        let result = span_reading(&result_event(
            &a_job(),
            &a_session(),
            Some("Builtin.Helpfulness"),
            "checkout-agent",
            &crate::state::rate_session(&a_session().spans, None),
        ))
        .expect("a result event reads as a JSON record");
        assert!(
            result.is_evaluation_result,
            "case a result this service wrote: expected it to be read as a result rather than as \
             an agent span, got {result:?}"
        );
        assert!(
            !span_reading(r#"{"session.id": "sess-1", "name": "invoke_agent"}"#)
                .expect("an agent span reads as a JSON record")
                .is_evaluation_result,
            "case an agent span: expected it to be read as a span rather than as a result"
        );
    }

    /// RULE: the result of a session carries the RATING the evaluator gave it — the score, the
    /// label that score falls under and the sentence saying what was measured — beside the
    /// session and the evaluator it belongs to.
    #[test]
    fn a_result_carries_the_rating_its_evaluator_gave_the_session() {
        let session = a_session();
        let rated = crate::state::rate_session(&session.spans, None);
        let written = result_event(
            &a_job(),
            &session,
            Some("Builtin.Helpfulness"),
            "checkout-agent",
            &rated,
        );
        let record: Value = ::serde_json::from_str(&written).expect("a JSON record");
        let attributes = &record["attributes"];
        assert_eq!(
            attributes["gen_ai.evaluation.score.value"].as_f64(),
            Some(rated.value),
            "case the score: expected the result to carry the score it was rated with, got \
             {record}"
        );
        assert_eq!(
            attributes["gen_ai.evaluation.score.label"].as_str(),
            Some(rated.label),
            "case the label: expected the result to carry the label that score falls under, got \
             {record}"
        );
        assert_eq!(
            attributes["gen_ai.evaluation.explanation"].as_str(),
            Some(rated.explanation.as_str()),
            "case the explanation: expected the result to say what was measured, got {record}"
        );
        assert_eq!(
            attributes["gen_ai.evaluation.name"].as_str(),
            Some("Builtin.Helpfulness"),
            "case the evaluator: expected the result to name the evaluator it belongs to, got \
             {record}"
        );
        assert_eq!(
            attributes["session.id"].as_str(),
            Some("sess-1"),
            "case the session: expected the result to name the session it is for, got {record}"
        );
    }

    /// One discovered session, as a run holds it: the spans it recorded are what its score is
    /// measured from.
    fn a_session() -> EvaluatedSession {
        EvaluatedSession {
            session_id: "sess-1".to_string(),
            trace_id: Some("4bf92f3577b34da6a3ce929d0e0e4736".to_string()),
            source_log_group: "/acme/agents".to_string(),
            spans: vec![::serde_json::json!({
                "name": "invoke_agent",
                "attributes": {"session.id": "sess-1", "gen_ai.completion": "all done"},
            })],
            has_activity_in_range: true,
        }
    }

    /// A started job, as a result event is written for one.
    fn a_job() -> crate::state::BatchEvaluationRecord {
        crate::state::BatchEvaluationRecord::started(
            1,
            "us-east-1",
            "nightly".to_string(),
            None,
            DataSourceConfig::cloudWatchLogs(CloudWatchLogsSource {
                service_names: vec!["checkout-agent".to_string()],
                log_group_names: Some(vec!["/acme/agents".to_string()]),
                log_group_name_prefixes: None,
                filter_config: None,
            }),
            Some(vec![crate::ops::types::Evaluator {
                evaluator_id: "Builtin.Helpfulness".to_string(),
            }]),
            None,
            None,
            None,
            None,
            0,
            None,
            None,
            ::std::time::SystemTime::UNIX_EPOCH,
            "a test job".to_string(),
        )
    }

    /// RULE: each member of the filter a start carried narrows the sessions evaluated, and a
    /// member it left out narrows nothing.
    #[test]
    fn the_filter_a_start_carried_narrows_the_sessions_evaluated() {
        let span = SpanReading {
            session_id: Some("sess-1".to_string()),
            service_name: Some("checkout-agent".to_string()),
            trace_id: Some("4bf92f3577b34da6a3ce929d0e0e4736".to_string()),
            is_evaluation_result: false,
        };
        let at: i64 = 1_767_225_600_000;
        // (case, the filter, the session asked about, whether it is evaluated)
        let rows: Vec<(&str, Option<CloudWatchFilterConfig>, &str, bool)> = vec![
            ("no filter at all", None, "sess-1", true),
            (
                "a session the filter names",
                Some(CloudWatchFilterConfig {
                    session_ids: Some(vec!["sess-1".to_string()]),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                true,
            ),
            (
                "a session the filter does not name",
                Some(CloudWatchFilterConfig {
                    session_ids: Some(vec!["sess-2".to_string()]),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
            (
                "an empty session list, which narrows nothing",
                Some(CloudWatchFilterConfig {
                    session_ids: Some(Vec::new()),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                true,
            ),
            (
                "inside the time range",
                Some(CloudWatchFilterConfig {
                    time_range: Some(crate::ops::types::SessionFilterConfig {
                        start_time: Some(::aws_smithy_types::DateTime::from_millis(at - 1_000)),
                        end_time: Some(::aws_smithy_types::DateTime::from_millis(at + 1_000)),
                    }),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                true,
            ),
            (
                "before the time range",
                Some(CloudWatchFilterConfig {
                    time_range: Some(crate::ops::types::SessionFilterConfig {
                        start_time: Some(::aws_smithy_types::DateTime::from_millis(at + 1_000)),
                        end_time: None,
                    }),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
            (
                "after the time range",
                Some(CloudWatchFilterConfig {
                    time_range: Some(crate::ops::types::SessionFilterConfig {
                        start_time: None,
                        end_time: Some(::aws_smithy_types::DateTime::from_millis(at - 1_000)),
                    }),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
            (
                "at the start of the time range, which is activity inside it",
                Some(CloudWatchFilterConfig {
                    time_range: Some(crate::ops::types::SessionFilterConfig {
                        start_time: Some(::aws_smithy_types::DateTime::from_millis(at)),
                        end_time: Some(::aws_smithy_types::DateTime::from_millis(at + 1_000)),
                    }),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                true,
            ),
            (
                "at the end of the time range, which is activity after it",
                Some(CloudWatchFilterConfig {
                    time_range: Some(crate::ops::types::SessionFilterConfig {
                        start_time: Some(::aws_smithy_types::DateTime::from_millis(at - 1_000)),
                        end_time: Some(::aws_smithy_types::DateTime::from_millis(at)),
                    }),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
            (
                "a trace the session's listed traces name",
                Some(CloudWatchFilterConfig {
                    session_trace_ids: Some(vec![crate::ops::types::SessionTraceIds {
                        session_id: "sess-1".to_string(),
                        trace_ids: vec!["4bf92f3577b34da6a3ce929d0e0e4736".to_string()],
                    }]),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                true,
            ),
            (
                "a trace they do not name",
                Some(CloudWatchFilterConfig {
                    session_trace_ids: Some(vec![crate::ops::types::SessionTraceIds {
                        session_id: "sess-1".to_string(),
                        trace_ids: vec!["0af7651916cd43dd8448eb211c80319c".to_string()],
                    }]),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
            (
                "a session no listed trace belongs to",
                Some(CloudWatchFilterConfig {
                    session_trace_ids: Some(vec![crate::ops::types::SessionTraceIds {
                        session_id: "sess-9".to_string(),
                        trace_ids: vec!["4bf92f3577b34da6a3ce929d0e0e4736".to_string()],
                    }]),
                    ..CloudWatchFilterConfig::default()
                }),
                "sess-1",
                false,
            ),
        ];
        for (case, filter, session_id, expected) in rows {
            // The two halves of the filter one span is read under: the session and trace it
            // belongs to, and whether it is activity inside the window that selects its session.
            let admitted = admitted_by_filter(&span, session_id, filter.as_ref())
                && has_activity_in_range(at, filter.as_ref());
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected {session_id} to be evaluated: {expected}"
            );
        }
    }
}
