// SPDX-License-Identifier: CC0-1.0

//! WHAT A DATASET GENERATION DOES: read the agent sessions out of the trace source it was
//! started with, and count what each stage of the generation made of them.
//!
//! WHY THIS EXISTS. `GetDatasetGeneration` reports "counts of the sessions, scenarios and
//! examples the generation has processed" (`smithy_query(query="shape",
//! shape="GenerationResults")`), so those counts are a report of REAL sessions: a generation
//! whose source holds traced sessions inside the window the start settled has matched them,
//! and one whose source holds none has matched none. The sessions are read from the component
//! that OWNS them — the account's CloudWatch Logs — rather than from a figure kept beside
//! them, so a client that recorded its agent's traces and then generated from them cannot be
//! told its traces were not found.
//!
//! WHAT A SESSION IS, in a log group of agent traces: a span naming it. `serviceNames` is "the
//! service name of the agent, which matches the `service.name` resource attribute in its
//! traces" (`smithy_query(query="shape", shape="CloudWatchLogsSourceConfig")`), so the reading
//! of one record is the SHARED one this crate already has
//! ([`super::span_reading_of`] / [`super::span_attribute`]) rather than a second copy of it:
//! one trace record is one span, read for the session, the trace and the service it names.
//!
//! WHICH SOURCE IS READ. All three sources of `TraceSourceConfig` end in log groups of agent
//! traces, so all three are read the same way ([`TraceRead`]):
//!
//! * `cloudWatchLogs` names its groups itself, by name or by prefix;
//! * `onlineEvaluation` names a configuration of the control plane, whose own data source names
//!   them, and whose results group holds the evaluation results of those sessions;
//! * `batchEvaluation` names a job of this plane, whose data source names them, and whose
//!   recorded scores say which of its sessions were evaluated.
//!
//! A source naming a resource this account does not hold is read as holding nothing, for the
//! same reason a group CloudWatch Logs does not hold yields no event: what a generation
//! processed is established from what the owning component said.
//!
//! WHAT IS COUNTED, stage by stage, is in [`counted_stages`], and WHAT IS WRITTEN is in
//! [`written_examples`]: "when the generation finishes, AgentCore adds the examples to the
//! dataset's draft", so each scenario that survives is an example the component that OWNS the
//! dataset holds and reports from its own reads. Each count is derived from the stage before
//! it, and the examples counted as written are the ones that component accepted.
//!
//! The read is BOUNDED, because a caller chooses how many groups it points a generation at and
//! how much is in them: at most [`MAX_GENERATION_SOURCE_LOG_GROUPS`] groups are read, at most
//! [`super::MAX_EVENTS_READ_PER_LOG_GROUP`] records of each, at most
//! [`MAX_SESSIONS_PER_DATASET_GENERATION`] sessions are kept, and the text kept to write the
//! examples from is bounded by [`MAX_RECORDED_TURNS_PER_SESSION`],
//! [`MAX_RECORDED_TURNS_PER_GENERATION`] and [`MAX_RECORDED_TEXT`].

use std::ops::ControlFlow;

use ::serde_json::Value;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use crate::ops::types::{
    GenerationAttributeFilter, GenerationFilterValue, GenerationResults, GenerationSelection,
    GenerationSource, GroundTruthConfig, TraceGenerationSource, TraceSourceConfig,
};

use super::GenerationWindow;

/// The most log groups one generation reads. An EMULATOR ceiling: `logGroupNames` and
/// `logGroupNamePrefixes` are each `@length(1..5)` (`smithy_query(query="shape",
/// shape="CloudWatchLogsSourceConfig")`), so a request names at most five of either, and a
/// prefix a caller chose may resolve to as many groups as the account holds under it.
///
/// Named for the GENERATION plane: the batch-evaluation plane states a ceiling of its own for
/// the groups one of its runs reads ([`super::MAX_SOURCE_LOG_GROUPS`]), and the two are each
/// read off their own operation's modelled list.
pub const MAX_GENERATION_SOURCE_LOG_GROUPS: usize = 10;

/// The most sessions one generation keeps. An EMULATOR ceiling, set at the most scenarios one
/// generation may produce (`maxScenarios` is `@range(1..1000)`, `smithy_query(query="shape",
/// shape="GenerationSamplingConfig")`), since a session past that count can change no reported
/// stage.
pub const MAX_SESSIONS_PER_DATASET_GENERATION: usize = 1_000;

/// How many scenarios a generation produces when the request states no sampling: "The default
/// is 100" (source: `smithy_query(query="doc", shape="GenerationSamplingConfig",
/// member="maxScenarios")`).
pub const DEFAULT_MAX_SCENARIOS: i32 = 100;

/// The most turns a session may have and still be selected: "Sessions with more than 100 turns
/// are never selected" (source: `smithy_query(query="doc", shape="GenerationFilters",
/// member="turnCount")`), which is also the maximum either bound of `TurnCountRange` admits.
pub const MAX_SESSION_TURNS: i32 = 100;

/// The most turns of ONE session this emulator keeps the recorded text of, to write that
/// session's example from. An EMULATOR ceiling: an example states the conversation a scenario
/// replays, and a caller chooses how long the conversations in its log groups are.
pub const MAX_RECORDED_TURNS_PER_SESSION: usize = 10;

/// The most turns ONE generation keeps the recorded text of, over every session together — the
/// ceiling on what one accepted start holds in memory before the examples are written.
pub const MAX_RECORDED_TURNS_PER_GENERATION: usize = 2_000;

/// The most characters of ONE recorded text (a turn's input, the answer to it) an example
/// carries. An EMULATOR ceiling on text a caller wrote into its log groups.
pub const MAX_RECORDED_TEXT: usize = 512;

/// The member a generated example carries its scenario's identity under, which is one of the
/// fields the AgentCore evaluation schemas define for an example
/// (`crate::state` of the control plane, `required_example_fields`).
const EXAMPLE_SCENARIO_ID_FIELD: &str = "scenario_id";

/// The member a generated example carries the session it was generated from under.
const EXAMPLE_SESSION_ID_FIELD: &str = "session_id";

/// The member a generated example carries its turns under, the second field the predefined
/// evaluation schema defines ("dataset with pre-written inputs per conversation turn").
const EXAMPLE_TURNS_FIELD: &str = "turns";

/// The member a generated example carries one turn's input under, and the field the
/// third-party schema defines for an example of its own ("single-turn (string input)").
const EXAMPLE_INPUT_FIELD: &str = "input";

/// The `GroundTruthField` values a request may ask to have copied into the examples: "the
/// reference fields to copy. Values are copied from the session as observed, not generated"
/// (source: `smithy_query(query="shape", shape="GroundTruthField")`), so each one names the
/// member the copied value is carried under.
const GROUND_TRUTH_EXPECTED_RESPONSE: &str = "expected_response";
/// See [`GROUND_TRUTH_EXPECTED_RESPONSE`].
const GROUND_TRUTH_EXPECTED_TRAJECTORY: &str = "expected_trajectory";

/// Where one generation's trace source is READ from in this emulator, whichever of the three
/// sources the request named: the log groups of agent traces it ends in, the one service whose
/// spans belong to it, and what is already known about which of its sessions were evaluated.
#[derive(Debug, Clone, Default)]
struct TraceRead {
    /// The groups the source names outright.
    log_group_names: Vec<String>,
    /// The prefixes its groups are resolved under, against CloudWatch Logs' own prefix match.
    log_group_name_prefixes: Vec<String>,
    /// The service whose spans count: "specify exactly one". An empty list leaves every span of
    /// the groups counted, which is what a source naming no service asks for.
    service_names: Vec<String>,
    /// Groups holding the EVALUATION RESULTS of those sessions, for the sources that have any.
    result_log_group_names: Vec<String>,
    /// Sessions the component that evaluated them already reports a result for.
    scored_sessions: Vec<String>,
}

/// One turn of a session, as its spans recorded it: what the agent was given and what it
/// answered, each bounded by [`MAX_RECORDED_TEXT`], and the tool the span called.
///
/// This is what a generated example is WRITTEN from, so every value in it comes from a span of
/// the session rather than from anything this emulator made up; a span that recorded none of the
/// three carries none.
#[derive(Debug, Clone, Default)]
struct RecordedTurn {
    input: Option<String>,
    response: Option<String>,
    tool: Option<String>,
}

/// One session a generation READ out of its source: what it recorded, and what the request's
/// conditions make of it.
#[derive(Debug, Clone, Default)]
struct ReadSession {
    session_id: String,
    /// Whether any of its spans belongs to a trace the request NAMED. Folded as the spans are
    /// read rather than kept as the set of traces the session recorded, so one session costs a
    /// bounded amount however many traces its spans name.
    names_a_selected_trace: bool,
    /// Whether any of its spans was recorded inside the window the start settled, which is what
    /// puts the session in the generation's window at all.
    in_window: bool,
    /// How many turns it recorded. The model documents no mapping from a trace record to a
    /// conversational turn, so this emulator counts one recorded span of a session as one turn
    /// of it — which is what the turn-count condition and the 100-turn ceiling are read against.
    turns: i32,
    /// What the first [`MAX_RECORDED_TURNS_PER_SESSION`] of those turns recorded, which is what
    /// this session's generated example is written from.
    recorded: Vec<RecordedTurn>,
    /// Whether each of the request's attribute conditions has been met by SOME span of this
    /// session: "an attribute on a span matches when any span in the session meets the
    /// condition" (source: `smithy_query(query="doc", shape="GenerationFilters",
    /// member="attributeFilters")`), so the flags are folded over the session's spans as they
    /// are read.
    attribute_conditions_met: Vec<bool>,
}

/// What one generation found in its source: the sessions, and the sessions anything in the read
/// reported an evaluation result for.
#[derive(Debug, Clone, Default)]
pub struct SourceReading {
    sessions: Vec<ReadSession>,
    scored_sessions: Vec<String>,
    /// How many turns of recorded text the whole reading has kept
    /// ([`MAX_RECORDED_TURNS_PER_GENERATION`]).
    recorded_turns: usize,
}

/// The sessions a generation over `source` READS, with the window the start settled.
///
/// The sessions are read from the component that owns them, so this AWAITS: call it with no
/// state guard held. A source this account holds nothing under is read as holding no session,
/// which is the one case every count is zero in.
pub async fn read_generation_sessions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    source: &GenerationSource,
    window: Option<GenerationWindow>,
) -> SourceReading {
    let GenerationSource::traceGeneration(trace) = source;
    let read = trace_read(engine, &trace.source_config);
    read_sessions(callback, region, &read, window, trace).await
}

/// What a generation over `source` MADE of the sessions it read, as `GetDatasetGeneration`
/// reports it — and, for each scenario that survived, the example it adds to the dataset's
/// draft, written through the component that owns the dataset.
///
/// Takes no state guard of this service and awaits nothing: the dataset is reached the way every
/// other cross-plane read of this crate reaches it.
pub fn generation_results_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    dataset_id: &str,
    generation_id: &str,
    source: &GenerationSource,
    reading: &SourceReading,
    now: ::std::time::SystemTime,
) -> GenerationResults {
    let GenerationSource::traceGeneration(trace) = source;
    let stages = counted_stages(reading, trace);
    // The examples the surviving scenarios produce, written where the dataset's own reads
    // report them: a generation that reports examples as written has to have added them.
    let written = written_examples(
        engine,
        dataset_id,
        generation_id,
        &stages.generated,
        trace.ground_truth.as_ref(),
        now,
    );
    reported_results(&stages, written, copies_ground_truth(trace))
}

/// Where `source_config` is read from ([`TraceRead`]), resolved against the component that owns
/// the resource it names.
fn trace_read<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source_config: &TraceSourceConfig,
) -> TraceRead {
    match source_config {
        TraceSourceConfig::cloudWatchLogs(logs) => TraceRead {
            log_group_names: logs.log_group_names.clone().unwrap_or_default(),
            log_group_name_prefixes: logs.log_group_name_prefixes.clone().unwrap_or_default(),
            service_names: logs.service_names.clone(),
            ..TraceRead::default()
        },
        TraceSourceConfig::onlineEvaluation(online) => {
            online_evaluation_read(engine, &online.online_evaluation_config_arn)
        }
        TraceSourceConfig::batchEvaluation(job) => {
            batch_evaluation_read(engine, &job.batch_evaluation_arn)
        }
    }
}

/// Where the sessions of an `onlineEvaluation` source are read from: the configuration's own
/// data source names the groups of agent traces it watches, and the results of the evaluation
/// it runs are in the group that configuration writes them to
/// ([`control_plane::state::evaluation_results_log_group`]).
///
/// A configuration this account does not hold names nothing to read.
fn online_evaluation_read<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> TraceRead {
    let Some(control) = control_plane::state::service_state(engine) else {
        return TraceRead::default();
    };
    let store = control.lock();
    let Some(config) = store
        .online_evaluation_configs
        .values()
        .find(|held| held.online_evaluation_config_arn == arn)
    else {
        return TraceRead::default();
    };
    let control_plane::ops::types::DataSourceConfig::cloudWatchLogs(logs) =
        &config.data_source_config;
    TraceRead {
        log_group_names: logs.log_group_names.clone().unwrap_or_default(),
        log_group_name_prefixes: logs.log_group_name_prefixes.clone().unwrap_or_default(),
        service_names: logs.service_names.clone(),
        result_log_group_names: vec![control_plane::state::evaluation_results_log_group(
            &config.online_evaluation_config_id,
        )],
        scored_sessions: Vec::new(),
    }
}

/// Where the sessions of a `batchEvaluation` source are read from: the job's own data source
/// names the groups its sessions were read out of, and the scores the job RECORDED say which of
/// them were evaluated ([`super::BatchEvaluationRecord::scores`]).
///
/// A job this plane does not hold names nothing to read.
fn batch_evaluation_read<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> TraceRead {
    let Some(state) = super::service_state(engine) else {
        return TraceRead::default();
    };
    let store = state.lock();
    let Some(job) = store
        .batch_evaluations
        .values()
        .find(|held| held.batch_evaluation_arn == arn)
    else {
        return TraceRead::default();
    };
    let mut scored_sessions: Vec<String> = Vec::new();
    for score in &job.scores {
        if !scored_sessions.contains(&score.session_id) {
            scored_sessions.push(score.session_id.clone());
        }
    }
    let crate::ops::types::DataSourceConfig::cloudWatchLogs(logs) = &job.data_source_config else {
        return TraceRead {
            scored_sessions,
            ..TraceRead::default()
        };
    };
    TraceRead {
        log_group_names: logs.log_group_names.clone().unwrap_or_default(),
        log_group_name_prefixes: logs.log_group_name_prefixes.clone().unwrap_or_default(),
        service_names: logs.service_names.clone(),
        result_log_group_names: Vec::new(),
        scored_sessions,
    }
}

/// The groups one generation reads: the ones its source NAMED and the results group of the
/// component the source names, then the ones CloudWatch Logs holds under each prefix it named,
/// up to [`MAX_GENERATION_SOURCE_LOG_GROUPS`] of them.
///
/// The resolution itself is the SHARED one of this service
/// ([`super::source_log_groups_over`]); what this states is the generation's own ceiling on it.
async fn source_log_groups(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    read: &TraceRead,
) -> Vec<String> {
    let named: Vec<String> = read
        .log_group_names
        .iter()
        .chain(read.result_log_group_names.iter())
        .cloned()
        .collect();
    super::source_log_groups_over(
        callback,
        region,
        &named,
        &read.log_group_name_prefixes,
        MAX_GENERATION_SOURCE_LOG_GROUPS,
    )
    .await
}

/// The sessions `read` holds, each with what it recorded and what the request's conditions make
/// of it, in the order they were come across.
///
/// A record that is not an agent span yields no session: a record that is not JSON at all, one
/// naming no session, one of another service, and one that is an evaluation RESULT rather than a
/// span — the last being what says a session was evaluated, which is what an evaluator condition
/// has to compare against.
async fn read_sessions(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    read: &TraceRead,
    window: Option<GenerationWindow>,
    trace: &TraceGenerationSource,
) -> SourceReading {
    let conditions = attribute_conditions(trace);
    let named_traces = selected_trace_ids(trace);
    let mut reading = SourceReading {
        scored_sessions: read.scored_sessions.clone(),
        ..SourceReading::default()
    };
    let groups = source_log_groups(callback, region, read).await;
    // The walk over the records of those groups is the SHARED one of this service
    // ([`super::for_each_span`]); what this states is the FOLD a generation makes of each span.
    super::for_each_span(
        callback,
        region,
        &groups,
        super::MAX_EVENTS_READ_PER_LOG_GROUP,
        |_group, event, document, span| {
            let Some(session_id) = span.session_id.clone() else {
                return ControlFlow::Continue(());
            };
            if span.is_evaluation_result {
                // A result another component WROTE is not an agent span: it says the session it
                // names was evaluated, which is what an evaluator condition compares against.
                if !reading.scored_sessions.contains(&session_id) {
                    reading.scored_sessions.push(session_id);
                }
                return ControlFlow::Continue(());
            }
            if !names_the_service(span.service_name.as_deref(), &read.service_names) {
                return ControlFlow::Continue(());
            }
            let in_window = window.is_none_or(|window| {
                let start = ::service_common::cloudwatch_logs::epoch_millis(window.start);
                let end = ::service_common::cloudwatch_logs::epoch_millis(window.end);
                event.timestamp >= start && event.timestamp < end
            });
            let met: Vec<bool> = conditions
                .iter()
                .map(|condition| span_meets(document, condition))
                .collect();
            let names_a_selected_trace = span
                .trace_id
                .as_deref()
                .is_some_and(|held| named_traces.iter().any(|named| named == held));
            // What this span RECORDED, which is what the session's example is written from.
            // Kept only while the generation is inside its own text ceilings; a span past them
            // still counts as a turn, it just adds nothing to the example.
            let recorded = match reading.recorded_turns < MAX_RECORDED_TURNS_PER_GENERATION {
                true => recorded_turn(document),
                false => None,
            };
            if let Some(held) = reading
                .sessions
                .iter_mut()
                .find(|held| held.session_id == session_id)
            {
                held.turns = held.turns.saturating_add(1);
                held.in_window |= in_window;
                held.names_a_selected_trace |= names_a_selected_trace;
                for (already, now) in held.attribute_conditions_met.iter_mut().zip(met) {
                    *already |= now;
                }
                if let Some(recorded) = recorded {
                    if held.recorded.len() < MAX_RECORDED_TURNS_PER_SESSION {
                        held.recorded.push(recorded);
                        reading.recorded_turns = reading.recorded_turns.saturating_add(1);
                    }
                }
                return ControlFlow::Continue(());
            }
            if reading.sessions.len() >= MAX_SESSIONS_PER_DATASET_GENERATION {
                return ControlFlow::Break(());
            }
            let recorded: Vec<RecordedTurn> = recorded.into_iter().collect();
            reading.recorded_turns = reading.recorded_turns.saturating_add(recorded.len());
            reading.sessions.push(ReadSession {
                session_id,
                names_a_selected_trace,
                in_window,
                turns: 1,
                recorded,
                attribute_conditions_met: met,
            });
            ControlFlow::Continue(())
        },
    )
    .await;
    reading
}

/// Whether a span belonging to `service` is one this generation reads.
///
/// `serviceNames` is `@required` and holds exactly one entry — "the service name of the agent,
/// which matches the `service.name` resource attribute in its traces. Specify exactly one."
/// (source: `smithy_query(query="shape", shape="CloudWatchLogsSourceConfig")`) — so a span
/// MATCHES that attribute or it is not a span of the agent the generation reads: a span of
/// another service in the same group is another agent's, and one naming no service at all
/// carries nothing for the required name to match. Only a source naming no service at all
/// leaves every span of its groups counted.
///
/// A BATCH EVALUATION reads the same groups the other way round
/// ([`super::batch_evaluation_run`]), because its own member is a different one: `serviceNames`
/// there is "the list of agent service names to FILTER traces within the specified log groups"
/// (`smithy_query(query="shape", shape="CloudWatchLogsSource")`), and a filter narrows what is
/// labelled rather than deciding what an unlabelled record is. Here the name is the agent's
/// identity: a generation turns ONE agent's sessions into examples, so a record that does not
/// say whose it is cannot be one of them.
fn names_the_service(service: Option<&str>, service_names: &[String]) -> bool {
    if service_names.is_empty() {
        return true;
    }
    service.is_some_and(|named| service_names.iter().any(|wanted| wanted == named))
}

/// The attribute conditions the request stated, which are the ones folded over each session's
/// spans as they are read; a selection stating none states no condition to fold.
fn attribute_conditions(trace: &TraceGenerationSource) -> Vec<GenerationAttributeFilter> {
    let Some(GenerationSelection::Filters(filters)) = trace.selection.as_ref() else {
        return Vec::new();
    };
    filters.attribute_filters.clone().unwrap_or_default()
}

/// The traces the request NAMED, which a session's spans are read against as they are read:
/// "the IDs of the traces to use, up to 25" (source: `smithy_query(query="doc",
/// shape="GenerationIdentifiers")`), so the list is bounded by the model.
fn selected_trace_ids(trace: &TraceGenerationSource) -> Vec<String> {
    let Some(GenerationSelection::Identifiers(identifiers)) = trace.selection.as_ref() else {
        return Vec::new();
    };
    identifiers.trace_ids.clone().unwrap_or_default()
}

/// Whether one span meets one attribute condition: the attribute the condition NAMES, read out
/// of the span wherever the record carries it ([`super::span_attribute`]), compared with the
/// value the condition states.
///
/// A span that carries no such attribute meets no condition on it, including a negated one: the
/// condition is on an attribute of the session, and a span that states none says nothing about
/// it.
fn span_meets(document: &Value, condition: &GenerationAttributeFilter) -> bool {
    let Some(held) = super::span_attribute(document, &[condition.key.as_str()]) else {
        return false;
    };
    attribute_matches(&held, &condition.operator, &condition.value)
}

/// Whether the attribute value `held` stands in the relation `operator` to `value`.
///
/// Numbers are compared as numbers where both sides are numbers, and as text otherwise, so a
/// condition on a numeric attribute orders it rather than comparing its spelling
/// (`GenerationFilterOperator`: Equals | NotEquals | GreaterThan | LessThan | GreaterThanOrEqual
/// | LessThanOrEqual | Contains | NotContains, source: `smithy_query(query="shape",
/// shape="GenerationFilterOperator")`).
fn attribute_matches(held: &str, operator: &str, value: &GenerationFilterValue) -> bool {
    let wanted = value_text(value);
    let numeric = held
        .trim()
        .parse::<f64>()
        .ok()
        .zip(value_number(value))
        .map(|(held, wanted)| held.total_cmp(&wanted));
    let ordering = numeric.unwrap_or_else(|| held.cmp(wanted.as_str()));
    match operator {
        "Equals" => ordering.is_eq(),
        "NotEquals" => !ordering.is_eq(),
        "GreaterThan" => ordering.is_gt(),
        "LessThan" => ordering.is_lt(),
        "GreaterThanOrEqual" => ordering.is_ge(),
        "LessThanOrEqual" => ordering.is_le(),
        "Contains" => held.contains(wanted.as_str()),
        "NotContains" => !held.contains(wanted.as_str()),
        // Not a value the operator's enum carries, so nothing is claimed to match it.
        _ => false,
    }
}

/// One filter value as the text an attribute is compared with.
fn value_text(value: &GenerationFilterValue) -> String {
    match value {
        GenerationFilterValue::stringValue(held) => held.clone(),
        GenerationFilterValue::doubleValue(held) => held.to_string(),
        GenerationFilterValue::booleanValue(held) => held.to_string(),
    }
}

/// One filter value as the number it states, or `None` for one that states no number.
fn value_number(value: &GenerationFilterValue) -> Option<f64> {
    match value {
        GenerationFilterValue::stringValue(held) => held.trim().parse::<f64>().ok(),
        GenerationFilterValue::doubleValue(held) => Some(*held),
        GenerationFilterValue::booleanValue(_) => None,
    }
}

/// Whether one read session is one the request's SELECTION admits, before sampling: "a session
/// must meet every condition you specify" for a filter selection, and for an identifier
/// selection the sessions and traces it names.
///
/// The turn ceiling holds whatever the selection says: "sessions with more than 100 turns are
/// never selected".
fn is_matched(session: &ReadSession, trace: &TraceGenerationSource) -> bool {
    if !session.in_window || session.turns < 1 || session.turns > MAX_SESSION_TURNS {
        return false;
    }
    match trace.selection.as_ref() {
        None => true,
        Some(GenerationSelection::Identifiers(identifiers)) => {
            let sessions = identifiers.session_ids.clone().unwrap_or_default();
            sessions.iter().any(|named| named == &session.session_id)
                || session.names_a_selected_trace
        }
        Some(GenerationSelection::Filters(filters)) => {
            if session.attribute_conditions_met.iter().any(|met| !met) {
                return false;
            }
            let Some(turns) = filters.turn_count.as_ref() else {
                return true;
            };
            turns.min.is_none_or(|min| session.turns >= min)
                && turns.max.is_none_or(|max| session.turns <= max)
        }
    }
}

/// What one generation made of the sessions it read, stage by stage, with the sessions each
/// stage left.
#[derive(Debug)]
struct CountedStages<'reading> {
    /// "The number of sessions that matched the filters or were named in the request, before
    /// sampling" ([`is_matched`]).
    matched: usize,
    /// "The number of sessions left after sampling", which is at most the `maxScenarios` the
    /// request asked for, since "the generation produces at most one scenario for each selected
    /// session".
    selected: usize,
    /// "The number of sessions left out because an evaluator filter had no result to compare":
    /// every selected session with no evaluation result where the request states evaluator
    /// conditions, and none where it states none. "A `cloudWatchLogs` source has no evaluation
    /// results", so a generation that filters on evaluation results over that source scores
    /// none of its sessions.
    unscored: usize,
    /// The sessions a scenario was GENERATED from: the selected ones left after the stages
    /// above, one scenario each, in the order they were read.
    generated: Vec<&'reading ReadSession>,
}

/// What each stage of a generation over `reading` came to; see [`CountedStages`].
fn counted_stages<'reading>(
    reading: &'reading SourceReading,
    trace: &TraceGenerationSource,
) -> CountedStages<'reading> {
    let matched: Vec<&ReadSession> = reading
        .sessions
        .iter()
        .filter(|session| is_matched(session, trace))
        .collect();
    let matched_count = matched.len();
    let sampling = trace
        .sampling
        .as_ref()
        .and_then(|sampling| sampling.max_scenarios)
        .unwrap_or(DEFAULT_MAX_SCENARIOS)
        .max(0);
    let selected: Vec<&ReadSession> = matched
        .into_iter()
        .take(usize::try_from(sampling).unwrap_or_default())
        .collect();
    let scored = |session: &ReadSession| {
        reading
            .scored_sessions
            .iter()
            .any(|held| held == &session.session_id)
    };
    let evaluator_conditions = states_evaluator_conditions(trace);
    let unscored = match evaluator_conditions {
        false => 0,
        true => selected.iter().filter(|session| !scored(session)).count(),
    };
    // A scenario comes from each selected session an evaluator condition did not leave
    // unscored; nothing else drops a session, since reading a session out of a group it is held
    // in is the whole of the work.
    let generated: Vec<&ReadSession> = selected
        .iter()
        .copied()
        .filter(|session| !evaluator_conditions || scored(session))
        .collect();
    CountedStages {
        matched: matched_count,
        selected: selected.len(),
        unscored,
        generated,
    }
}

/// What one generation has produced, as a read of it reports
/// (`GetDatasetGenerationResponse$generationResults`).
///
/// Each count is derived from the stage BEFORE it ([`CountedStages`]), and the last two from
/// what the dataset's own component ACCEPTED:
///
/// * `sessionsFailed` — "the number of sessions dropped because of an error": no session read
///   here fails;
/// * `scenariosGenerated` — one scenario per selected session the stages above left;
/// * `scenariosDeduplicated` — "scenarios left out as duplicates": each scenario here comes from
///   a session of its own, so no two of them are the same scenario, and the ones the dataset's
///   draft did not take are reported as such rather than as duplicates;
/// * `examplesWritten` — the examples the DATASET now holds for this generation
///   ([`written_examples`]), which is one per surviving scenario;
/// * `examplesWithGroundTruth` — "the number of added examples that have reference fields",
///   which is every written example where the request asked for reference fields to be copied
///   and none where it asked for none.
fn reported_results(
    stages: &CountedStages<'_>,
    written: usize,
    copies_ground_truth: bool,
) -> GenerationResults {
    let generated = stages.generated.len();
    let deduplicated = 0_usize;
    let with_ground_truth = match copies_ground_truth {
        true => written,
        false => 0,
    };
    GenerationResults {
        sessions_matched: Some(counted(stages.matched)),
        sessions_selected: Some(counted(stages.selected)),
        sessions_unscored: Some(counted(stages.unscored)),
        sessions_failed: Some(counted(0)),
        scenarios_generated: Some(counted(generated)),
        scenarios_deduplicated: Some(counted(deduplicated)),
        examples_written: Some(counted(written)),
        examples_with_ground_truth: Some(counted(with_ground_truth)),
    }
}

/// Whether the request states conditions on EVALUATION RESULTS, which is what makes a session
/// with no result an unscored one.
fn states_evaluator_conditions(trace: &TraceGenerationSource) -> bool {
    let selection_filters = match trace.selection.as_ref() {
        Some(GenerationSelection::Filters(filters)) => filters
            .evaluator_filters
            .as_ref()
            .is_some_and(|stated| !stated.is_empty()),
        _ => false,
    };
    let quality_filters = trace.ground_truth.as_ref().is_some_and(|ground_truth| {
        ground_truth
            .quality_filters
            .as_ref()
            .is_some_and(|stated| !stated.is_empty())
    });
    selection_filters || quality_filters
}

/// Whether the request asked for reference fields to be copied into the examples, which is what
/// gives a written example ground truth: `GroundTruthConfig$fields` is "the reference fields to
/// copy", and `@required`, so a configuration stating one is a request for them.
fn copies_ground_truth(trace: &TraceGenerationSource) -> bool {
    trace
        .ground_truth
        .as_ref()
        .is_some_and(|ground_truth| !ground_truth.fields.is_empty())
}

/// One stage's count as the modelled `Integer` member reports it.
fn counted(of: usize) -> i32 {
    i32::try_from(of).unwrap_or(i32::MAX)
}

/// What one span of a session RECORDED, or `None` for a span that recorded none of it.
///
/// Read with the SHARED span-content reading of this crate
/// ([`super::recorded_span_content`]) — the same reading this crate's scoring measures a session
/// by and its on-demand evaluation decides a submitted span by — so a generation and an
/// evaluation cannot read one span two different ways, and a span that recorded its prompt as a
/// log record of the GenAI conventions is not read as a span inside which nothing happened.
fn recorded_turn(document: &Value) -> Option<RecordedTurn> {
    let content = super::recorded_span_content(document);
    let turn = RecordedTurn {
        input: content.request.map(bounded_text),
        response: content.response.map(bounded_text),
        tool: content.tool.map(bounded_text),
    };
    match turn.input.is_none() && turn.response.is_none() && turn.tool.is_none() {
        true => None,
        false => Some(turn),
    }
}

/// One recorded text as an example carries it, bounded by [`MAX_RECORDED_TEXT`] characters.
fn bounded_text(recorded: String) -> String {
    match recorded.chars().count() > MAX_RECORDED_TEXT {
        true => recorded.chars().take(MAX_RECORDED_TEXT).collect(),
        false => recorded,
    }
}

/// Write one example per generated scenario into the DRAFT of the dataset the generation adds
/// its examples to, and answer how many of them that dataset now holds.
///
/// "When the generation finishes, AgentCore adds the examples to the dataset's draft": the
/// examples are resources OF the dataset, so they are written through the component that owns
/// datasets and counted as written only once that component has taken them — the count this
/// reports is what `ListDatasetExamples` and the dataset's own example count then report. A
/// dataset that component does not hold, or one whose draft is full, takes none.
///
/// Call it with NO guard on this service's own state held.
fn written_examples<Eng: Send + Sync + 'static>(
    engine: &Eng,
    dataset_id: &str,
    generation_id: &str,
    scenarios: &[&ReadSession],
    ground_truth: Option<&GroundTruthConfig>,
    now: ::std::time::SystemTime,
) -> usize {
    if scenarios.is_empty() {
        return 0;
    }
    let Some(control) = control_plane::state::service_state(engine) else {
        return 0;
    };
    let mut store = control.lock();
    let Some(dataset) = store.datasets.get_mut(dataset_id) else {
        return 0;
    };
    let examples: Vec<::aws_smithy_types::Document> = scenarios
        .iter()
        .map(|session| example_document(session, ground_truth))
        .collect();
    dataset
        .add_generated_examples(generation_id, examples, now)
        .len()
}

/// The example one generated scenario is written as: the scenario's identity, the session it was
/// generated from and the turns that session RECORDED, with the reference fields the request
/// asked to have copied.
///
/// Every value in it comes from the session's own spans. The fields are the ones the dataset
/// schemas define for an example — `scenario_id` and `turns` for the AgentCore evaluation
/// schemas, `input` for the third-party one (`required_example_fields` in the component that
/// owns datasets) — so one generated example satisfies whichever schema its dataset declares. A
/// reference field is carried only where the request asked for it: "the reference fields to
/// copy. Values are copied from the session as observed, not generated", and a session that
/// recorded no such value carries none.
fn example_document(
    session: &ReadSession,
    ground_truth: Option<&GroundTruthConfig>,
) -> ::aws_smithy_types::Document {
    use ::aws_smithy_types::Document;

    let fields = ground_truth.map(|ground_truth| ground_truth.fields.as_slice());
    let copies = |field: &str| fields.is_some_and(|fields| fields.iter().any(|held| held == field));
    let mut turns: Vec<Document> = Vec::new();
    for recorded in &session.recorded {
        let mut turn: ::std::collections::HashMap<String, Document> =
            ::std::collections::HashMap::new();
        if let Some(input) = recorded.input.as_ref() {
            turn.insert(
                EXAMPLE_INPUT_FIELD.to_string(),
                Document::String(input.clone()),
            );
        }
        if copies(GROUND_TRUTH_EXPECTED_RESPONSE) {
            if let Some(response) = recorded.response.as_ref() {
                turn.insert(
                    GROUND_TRUTH_EXPECTED_RESPONSE.to_string(),
                    Document::String(response.clone()),
                );
            }
        }
        if !turn.is_empty() {
            turns.push(Document::Object(turn));
        }
    }
    let mut example: ::std::collections::HashMap<String, Document> =
        ::std::collections::HashMap::new();
    example.insert(
        EXAMPLE_SCENARIO_ID_FIELD.to_string(),
        Document::String(session.session_id.clone()),
    );
    example.insert(
        EXAMPLE_SESSION_ID_FIELD.to_string(),
        Document::String(session.session_id.clone()),
    );
    if let Some(input) = session
        .recorded
        .iter()
        .find_map(|recorded| recorded.input.clone())
    {
        example.insert(EXAMPLE_INPUT_FIELD.to_string(), Document::String(input));
    }
    example.insert(EXAMPLE_TURNS_FIELD.to_string(), Document::Array(turns));
    if copies(GROUND_TRUTH_EXPECTED_TRAJECTORY) {
        // The trajectory the session recorded: the tools its spans called, in the order they
        // were read.
        let trajectory: Vec<Document> = session
            .recorded
            .iter()
            .filter_map(|recorded| recorded.tool.clone())
            .map(Document::String)
            .collect();
        if !trajectory.is_empty() {
            example.insert(
                GROUND_TRUTH_EXPECTED_TRAJECTORY.to_string(),
                Document::Array(trajectory),
            );
        }
    }
    Document::Object(example)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{
        CloudWatchLogsSourceConfig, GenerationFilters, GenerationIdentifiers,
        GenerationSamplingConfig, GroundTruthConfig, TurnCountRange,
    };

    /// A trace source over CloudWatch Logs with the `selection`, `sampling` and `groundTruth`
    /// a row states.
    fn trace(
        selection: Option<GenerationSelection>,
        sampling: Option<i32>,
        ground_truth: Option<GroundTruthConfig>,
    ) -> TraceGenerationSource {
        TraceGenerationSource {
            source_config: TraceSourceConfig::cloudWatchLogs(CloudWatchLogsSourceConfig {
                service_names: vec!["checkout-agent".to_string()],
                ..CloudWatchLogsSourceConfig::default()
            }),
            selection,
            sampling: sampling.map(|max_scenarios| GenerationSamplingConfig {
                max_scenarios: Some(max_scenarios),
            }),
            ground_truth,
            redaction_configuration: None,
        }
    }

    /// One session that recorded `turns` turns inside the window.
    fn session(session_id: &str, turns: i32) -> ReadSession {
        ReadSession {
            session_id: session_id.to_string(),
            names_a_selected_trace: false,
            in_window: true,
            turns,
            recorded: Vec::new(),
            attribute_conditions_met: Vec::new(),
        }
    }

    /// The eight counts a reading of `sessions` comes to under `source`, with every scenario it
    /// generated taken as written — which is what the dataset accepts when it holds room for
    /// them. The rows below are about the STAGES; that the written examples are the dataset's
    /// own is asserted end to end by `tests/all/dataset_generation_results.rs`.
    fn counts_of(sessions: Vec<ReadSession>, source: &TraceGenerationSource) -> [i32; 8] {
        let reading = SourceReading {
            sessions,
            scored_sessions: Vec::new(),
            recorded_turns: 0,
        };
        let stages = counted_stages(&reading, source);
        let results = reported_results(
            &stages,
            stages.generated.len(),
            copies_ground_truth(source),
        );
        [
            results.sessions_matched.unwrap_or_default(),
            results.sessions_selected.unwrap_or_default(),
            results.sessions_unscored.unwrap_or_default(),
            results.sessions_failed.unwrap_or_default(),
            results.scenarios_generated.unwrap_or_default(),
            results.scenarios_deduplicated.unwrap_or_default(),
            results.examples_written.unwrap_or_default(),
            results.examples_with_ground_truth.unwrap_or_default(),
        ]
    }

    /// RULE: every stage is derived from the stage before it, so what the source held decides
    /// every count rather than one shared figure.
    #[test]
    fn each_stage_is_counted_from_the_one_before_it() {
        // (case, the sessions read, the source, the eight counts in the order the shape
        // declares them)
        type Row = (&'static str, Vec<ReadSession>, TraceGenerationSource, [i32; 8]);
        let rows: Vec<Row> = vec![
            (
                "a source holding nothing",
                Vec::new(),
                trace(None, None, None),
                [0, 0, 0, 0, 0, 0, 0, 0],
            ),
            (
                "one session of one turn",
                vec![session("session-01", 1)],
                trace(None, None, None),
                [1, 1, 0, 0, 1, 0, 1, 0],
            ),
            (
                "three sessions, sampling cutting them to two",
                vec![
                    session("session-01", 1),
                    session("session-02", 4),
                    session("session-03", 2),
                ],
                trace(None, Some(2), None),
                [3, 2, 0, 0, 2, 0, 2, 0],
            ),
            (
                "a session one turn past the ceiling is never selected",
                vec![
                    session("session-01", MAX_SESSION_TURNS + 1),
                    session("session-02", MAX_SESSION_TURNS),
                ],
                trace(None, None, None),
                [1, 1, 0, 0, 1, 0, 1, 0],
            ),
            (
                "a session outside the settled window",
                vec![ReadSession {
                    in_window: false,
                    ..session("session-01", 1)
                }],
                trace(None, None, None),
                [0, 0, 0, 0, 0, 0, 0, 0],
            ),
            (
                "an identifier selection takes the sessions it names",
                vec![session("session-01", 1), session("session-02", 1)],
                trace(
                    Some(GenerationSelection::Identifiers(GenerationIdentifiers {
                        session_ids: Some(vec!["session-02".to_string()]),
                        trace_ids: None,
                    })),
                    None,
                    None,
                ),
                [1, 1, 0, 0, 1, 0, 1, 0],
            ),
            (
                "an identifier selection also takes a session whose span named one of its traces",
                vec![
                    session("session-01", 1),
                    ReadSession {
                        names_a_selected_trace: true,
                        ..session("session-02", 1)
                    },
                ],
                trace(
                    Some(GenerationSelection::Identifiers(GenerationIdentifiers {
                        session_ids: None,
                        trace_ids: Some(vec!["0af7651916cd43dd8448eb211c80319c".to_string()]),
                    })),
                    None,
                    None,
                ),
                [1, 1, 0, 0, 1, 0, 1, 0],
            ),
            (
                "a turn-count condition narrows to the sessions inside it",
                vec![
                    session("session-01", 1),
                    session("session-02", 3),
                    session("session-03", 9),
                ],
                trace(
                    Some(GenerationSelection::Filters(GenerationFilters {
                        attribute_filters: None,
                        turn_count: Some(TurnCountRange {
                            min: Some(2),
                            max: Some(4),
                        }),
                        evaluator_filters: None,
                    })),
                    None,
                    None,
                ),
                [1, 1, 0, 0, 1, 0, 1, 0],
            ),
            (
                "reference fields asked for give every written example ground truth",
                vec![session("session-01", 1)],
                trace(
                    None,
                    None,
                    Some(GroundTruthConfig {
                        fields: vec!["expected_response".to_string()],
                        quality_filters: None,
                    }),
                ),
                [1, 1, 0, 0, 1, 0, 1, 1],
            ),
        ];

        for (case, sessions, source, expected) in rows {
            let actual = counts_of(sessions, &source);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the counts {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a span is the agent's only when it NAMES the service the source names.
    #[test]
    fn only_a_span_naming_the_source_service_is_read() {
        let named = vec!["checkout-agent".to_string()];
        // (case, the service the span names, the services the source names, whether it is read)
        let rows: [(&str, Option<&str>, Vec<String>, bool); 4] = [
            ("the service the source names", Some("checkout-agent"), named.clone(), true),
            ("another service in the same group", Some("search-agent"), named.clone(), false),
            ("a span naming no service at all", None, named, false),
            (
                "a source naming no service, which tells no span apart",
                None,
                Vec::new(),
                true,
            ),
        ];
        for (case, service, service_names, expected) in rows {
            let actual = names_the_service(service, &service_names);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the span read to be {expected}, got {actual}"
            );
        }
    }

    /// RULE: a session an evaluator condition has no result to compare for is left UNSCORED,
    /// and an unscored session produces no scenario.
    #[test]
    fn an_evaluator_condition_leaves_a_session_with_no_result_unscored() {
        let filtered = trace(
            Some(GenerationSelection::Filters(GenerationFilters {
                attribute_filters: None,
                turn_count: None,
                evaluator_filters: Some(vec![crate::ops::types::EvaluatorFilter {
                    evaluator_id: "Builtin.TrajectoryExactOrderMatch".to_string(),
                    evaluation_dimension_name: None,
                    operator: "GreaterThan".to_string(),
                    value: GenerationFilterValue::doubleValue(0.5),
                    aggregation: None,
                }]),
            })),
            None,
            None,
        );
        // (case, the sessions an evaluation result is held for, the unscored and generated
        // counts it leaves)
        let rows: [(&str, Vec<String>, i32, i32); 3] = [
            ("no session evaluated", Vec::new(), 2, 0),
            (
                "one of the two evaluated",
                vec!["session-01".to_string()],
                1,
                1,
            ),
            (
                "both evaluated",
                vec!["session-01".to_string(), "session-02".to_string()],
                0,
                2,
            ),
        ];
        for (case, scored_sessions, unscored, generated) in rows {
            let reading = SourceReading {
                sessions: vec![session("session-01", 1), session("session-02", 2)],
                scored_sessions,
                recorded_turns: 0,
            };
            let stages = counted_stages(&reading, &filtered);
            let actual = (
                i32::try_from(stages.unscored).unwrap_or_default(),
                i32::try_from(stages.generated.len()).unwrap_or_default(),
            );
            assert_eq!(
                actual,
                (unscored, generated),
                "case {case:?}: expected {unscored} unscored and {generated} generated, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: an attribute condition is met by a session when ANY of its spans meets it, and the
    /// comparison orders numbers as numbers.
    #[test]
    fn an_attribute_condition_is_read_off_the_span_that_carries_it() {
        // (case, the attribute value a span carries, the operator, the value compared with,
        // whether it matches)
        let rows: [(&str, &str, &str, GenerationFilterValue, bool); 8] = [
            (
                "an equal string",
                "checkout",
                "Equals",
                GenerationFilterValue::stringValue("checkout".to_string()),
                true,
            ),
            (
                "a different string",
                "search",
                "Equals",
                GenerationFilterValue::stringValue("checkout".to_string()),
                false,
            ),
            (
                "the same pair, negated",
                "search",
                "NotEquals",
                GenerationFilterValue::stringValue("checkout".to_string()),
                true,
            ),
            (
                "a substring",
                "checkout-agent",
                "Contains",
                GenerationFilterValue::stringValue("agent".to_string()),
                true,
            ),
            (
                "a number ordered as a number, not as text",
                "9",
                "GreaterThan",
                GenerationFilterValue::doubleValue(10.0),
                false,
            ),
            (
                "the bound itself, included",
                "10",
                "GreaterThanOrEqual",
                GenerationFilterValue::doubleValue(10.0),
                true,
            ),
            (
                "the bound itself, excluded",
                "10",
                "LessThan",
                GenerationFilterValue::doubleValue(10.0),
                false,
            ),
            (
                "a boolean",
                "true",
                "Equals",
                GenerationFilterValue::booleanValue(true),
                true,
            ),
        ];
        for (case, held, operator, value, expected) in rows {
            let actual = attribute_matches(held, operator, &value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {held:?} {operator} {value:?} to be {expected}, got \
                 {actual}"
            );
        }

        // The condition is read out of the span wherever the record carries it, and a span
        // carrying no such attribute meets no condition on it.
        let condition = GenerationAttributeFilter {
            key: "gen_ai.tool.name".to_string(),
            operator: "Equals".to_string(),
            value: GenerationFilterValue::stringValue("search_catalog".to_string()),
        };
        let carrying = ::serde_json::json!({
            "attributes": [{"key": "gen_ai.tool.name", "value": {"stringValue": "search_catalog"}}],
        });
        let bare = ::serde_json::json!({"attributes": {"session.id": "session-01"}});
        assert!(
            span_meets(&carrying, &condition),
            "case \"the attribute in its key/value form\": expected the span to meet the \
             condition, got that it did not"
        );
        assert!(
            !span_meets(&bare, &condition),
            "case \"a span carrying no such attribute\": expected the span to meet no condition \
             on it, got that it did"
        );
    }

    /// RULE: a generated example is written from what the session's spans RECORDED, and carries
    /// a reference field only where the request asked for that field.
    #[test]
    fn a_generated_example_is_written_from_what_the_session_recorded() {
        let recorded = |input: &str, response: &str, tool: Option<&str>| RecordedTurn {
            input: Some(input.to_string()),
            response: Some(response.to_string()),
            tool: tool.map(ToString::to_string),
        };
        let session = ReadSession {
            recorded: vec![
                recorded("where is my order", "it ships today", Some("lookup_order")),
                recorded("thanks", "you are welcome", None),
            ],
            ..session("session-01", 2)
        };

        // (case, the reference fields the request asked to copy, the members the example and its
        // first turn then carry)
        type Row = (&'static str, Vec<String>, Vec<&'static str>, Vec<&'static str>);
        let rows: Vec<Row> = vec![
            (
                "no reference fields asked for",
                Vec::new(),
                vec!["scenario_id", "session_id", "input", "turns"],
                vec!["input"],
            ),
            (
                "the expected response asked for",
                vec![GROUND_TRUTH_EXPECTED_RESPONSE.to_string()],
                vec!["scenario_id", "session_id", "input", "turns"],
                vec!["input", GROUND_TRUTH_EXPECTED_RESPONSE],
            ),
            (
                "the expected trajectory asked for",
                vec![GROUND_TRUTH_EXPECTED_TRAJECTORY.to_string()],
                vec![
                    "scenario_id",
                    "session_id",
                    "input",
                    "turns",
                    GROUND_TRUTH_EXPECTED_TRAJECTORY,
                ],
                vec!["input"],
            ),
        ];

        for (case, fields, expected_members, expected_turn_members) in rows {
            let ground_truth = GroundTruthConfig {
                fields,
                quality_filters: None,
            };
            let document = example_document(&session, Some(&ground_truth));
            let ::aws_smithy_types::Document::Object(members) = &document else {
                panic!("case {case:?}: expected the example as a JSON object, got {document:?}");
            };
            let mut named: Vec<&str> = members.keys().map(String::as_str).collect();
            named.sort_unstable();
            let mut wanted = expected_members.clone();
            wanted.sort_unstable();
            assert_eq!(
                named, wanted,
                "case {case:?}: expected the example to carry {wanted:?}, got {named:?}"
            );
            // The scenario is the session it was generated from, and the top-level input is the
            // first turn's own — both taken from the session rather than made up.
            assert_eq!(
                members.get("scenario_id"),
                Some(&::aws_smithy_types::Document::String("session-01".to_string())),
                "case {case:?}: expected the scenario to name its session, got {document:?}"
            );
            assert_eq!(
                members.get("input"),
                Some(&::aws_smithy_types::Document::String(
                    "where is my order".to_string()
                )),
                "case {case:?}: expected the first recorded input, got {document:?}"
            );
            let Some(::aws_smithy_types::Document::Array(turns)) = members.get("turns") else {
                panic!("case {case:?}: expected the turns as an array, got {document:?}");
            };
            assert_eq!(
                turns.len(),
                2,
                "case {case:?}: expected one turn per recorded span, got {turns:?}"
            );
            let ::aws_smithy_types::Document::Object(first) = &turns[0] else {
                panic!("case {case:?}: expected a turn as a JSON object, got {turns:?}");
            };
            let mut turn_members: Vec<&str> = first.keys().map(String::as_str).collect();
            turn_members.sort_unstable();
            let mut wanted_turn = expected_turn_members.clone();
            wanted_turn.sort_unstable();
            assert_eq!(
                turn_members, wanted_turn,
                "case {case:?}: expected the turn to carry {wanted_turn:?}, got {turn_members:?}"
            );
        }
    }

    /// RULE: a turn is read off the span's own prompt, answer and tool attributes, in either
    /// convention's spelling, and a span that recorded none of them records no turn.
    #[test]
    fn a_turn_is_read_off_the_attributes_the_span_carries() {
        let span = ::serde_json::json!({
            "attributes": {
                "gen_ai.prompt": "where is my order",
                "gen_ai.completion": "it ships today",
                "gen_ai.tool.name": "lookup_order",
            },
        });
        let turn = recorded_turn(&span).expect("a span carrying a prompt records a turn");
        assert_eq!(
            (
                turn.input.as_deref(),
                turn.response.as_deref(),
                turn.tool.as_deref()
            ),
            (
                Some("where is my order"),
                Some("it ships today"),
                Some("lookup_order")
            ),
            "case \"the GenAI convention's spellings\": expected the three recorded values, got \
             {turn:?}"
        );

        // The other convention's spellings, read by the same names.
        let other = ::serde_json::json!({
            "attributes": {"input.value": "ping", "output.value": "pong", "tool.name": "echo"},
        });
        let turn = recorded_turn(&other).expect("a span carrying an input records a turn");
        assert_eq!(
            (turn.input.as_deref(), turn.response.as_deref()),
            (Some("ping"), Some("pong")),
            "case \"the OpenInference spellings\": expected the recorded values, got {turn:?}"
        );

        // A span that recorded none of the three records no turn of a conversation.
        let bare = ::serde_json::json!({"attributes": {"session.id": "session-01"}});
        assert!(
            recorded_turn(&bare).is_none(),
            "case \"a span recording nothing of a turn\": expected no turn, got one"
        );

        // A recorded text past the ceiling is carried up to it and no further.
        let long = "x".repeat(MAX_RECORDED_TEXT * 2);
        let wordy = ::serde_json::json!({"attributes": {"gen_ai.prompt": long}});
        let turn = recorded_turn(&wordy).expect("a span carrying a prompt records a turn");
        assert_eq!(
            turn.input.as_deref().map(str::len),
            Some(MAX_RECORDED_TEXT),
            "case \"a recorded text past the ceiling\": expected it bounded at \
             {MAX_RECORDED_TEXT}, got {turn:?}"
        );
    }
}
