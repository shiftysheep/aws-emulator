// SPDX-License-Identifier: CC0-1.0

//! What an Event API with an `eventConfig.logConfig` WRITES to CloudWatch Logs about each call
//! its data plane RAN ([`super::publish`]).
//!
//! `EventLogConfig` is not a label: it is "the CloudWatch Logs configuration for the Event
//! API", naming "The IAM service role that AppSync assumes to publish CloudWatch Logs in your
//! account" (`EventLogConfig$cloudWatchLogsRoleArn`) and "The type of information to log for
//! the Event API" (`EventLogConfig$logLevel`). So an API that configures one has records in
//! CloudWatch Logs after a call, and every line of one call NAMES THE REQUEST it is of — the
//! id that call's answer carries in [`super::REQUEST_ID_FIELD`] — which is what correlates a
//! publisher's answer with what was logged about serving it.
//!
//! # What one call writes
//!
//! A call is logged as the EXECUTION it ran: the line that begins it and the line that ends
//! it, each naming the operation the call made and the channel it made it on
//! ([`BEGIN_EXECUTION`], [`END_EXECUTION`]), ONE summary of the HANDLER the channel namespace
//! ran between them ([`HANDLER_SUMMARY`]), and then ONE summary of the request as a whole
//! ([`REQUEST_SUMMARY`]), carrying what the call was answered with and how long it took. So a
//! reader of the group sees, for one request id, what the API did, on which channel and what
//! came of it, and a call whose execution never finished is a request whose beginning stands
//! alone.
//!
//! # Which calls are logged
//!
//! What `logLevel` states, over the values the type carries
//! (`smithy_query(query="shape",shape="EventLogLevel")`): `NONE` logs nothing at all, `ERROR`
//! logs the executions that went wrong — one whose channel namespace could not accept every
//! event of the batch — and every other value (`ALL`, `INFO`, `DEBUG`) logs every execution, as
//! the levels above `ERROR` do in the same service's own field-level rule
//! ([`crate::service::graphql_api::field_logs`]).//!
//! # Where they go
//!
//! Into the log group AppSync publishes an API's logs under, `/aws/appsync/apis/<apiId>` — the
//! group both families of API publish under, so the ONE reading of that name serves both
//! ([`crate::service::graphql_api::field_logs::log_group`]) — through the tree's one
//! vended-logs write (`service_common::cloudwatch_logs::delivered_over`), in a stream named by
//! the REQUEST, so a client holding the id of its answer reaches what was logged about that
//! answer directly. The group comes into existence with the FIRST record written into it, for
//! the reason a GraphQL API's does: configuring logging names the role AppSync publishes
//! under, not a group of the account's.
//!
//! Delivery is BEST EFFORT, as every vended-logs delivery is: a write CloudWatch Logs refuses,
//! or an emulator assembled without it, loses the records and never fails the call the endpoint
//! has already answered.

use ::std::time::Duration;

use ::serde_json::json;

use super::PlaneContext;
use crate::service::graphql_api::field_logs::log_group;
use crate::state::ComAmazonawsAppsyncAwsdeepdishcontrolplaneserviceState as ServiceStore;

/// What the two lines of one execution state, before the operation and the channel they name.
pub const BEGIN_EXECUTION: &str = "Begin Execution";
pub const END_EXECUTION: &str = "End Execution";

/// What the line summarising the request as a whole states, before the summary itself, and
/// what the line summarising the HANDLER the channel namespace ran states before its own.
pub const REQUEST_SUMMARY: &str = "Request Summary: ";
pub const HANDLER_SUMMARY: &str = "Handler Summary: ";

/// The `logType` the summary of the request as a whole carries, which is what a reader selects
/// one kind of record by — the kind of record it is, as the same service's own request records
/// name theirs ([`crate::service::graphql_api::field_logs`]).
pub const REQUEST_SUMMARY_LOG_TYPE: &str = "RequestSummary";

/// What the `logType` of a HANDLER's summary ends in, after the handler it names
/// ([`handler_log_type`]).
const HANDLER_LOG_TYPE_SUFFIX: &str = "Handler";

/// The operation a call made on the channel, as a line names it, and the channel namespace's
/// handler that operation runs: publishing to a channel is the one operation the HTTP endpoint
/// serves ([`super::publish`]), and `onPublish` is the handler it runs
/// ([`super::handlers`]).
pub const PUBLISH_OPERATION: &str = "Publish";
pub const PUBLISH_HANDLER: &str = super::handlers::ON_PUBLISH;

/// The `logType` the summary of ONE handler's execution carries: the NAME OF THE HANDLER that
/// ran, so the field a reader filters and routes on — a Logs Insights query, a metric filter or
/// a subscription filter selecting one `logType` — selects the executions of that one handler
/// and tells a publish's handler apart from a subscribe's. It is the handler's own name
/// ([`super::handlers::ON_PUBLISH`], [`super::handlers::ON_SUBSCRIBE`]) capitalised and
/// followed by [`HANDLER_LOG_TYPE_SUFFIX`], which is how the Event API's records name a
/// handler: `onPublish` reads as `OnPublishHandler` and `onSubscribe` as `OnSubscribeHandler`.
#[must_use]
pub fn handler_log_type(handler: &str) -> String {
    let mut named = String::with_capacity(handler.len() + HANDLER_LOG_TYPE_SUFFIX.len());
    for (at, character) in handler.char_indices() {
        if at == 0 {
            named.extend(character.to_uppercase());
        } else {
            named.push(character);
        }
    }
    named.push_str(HANDLER_LOG_TYPE_SUFFIX);
    named
}

/// The `EventLogLevel` values this module reads by name; the rest of them log the executions
/// `ERROR` does not ([`Level`]).
const NONE_LEVEL: &str = "NONE";
const ERROR_LEVEL: &str = "ERROR";

/// Which executions a level logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Nothing at all.
    None,
    /// The executions that went wrong.
    FailedExecutions,
    /// Every execution the endpoint ran.
    EveryExecution,
}

impl Level {
    /// The level `log_level` names.
    #[must_use]
    pub fn of(log_level: &str) -> Self {
        match log_level {
            NONE_LEVEL => Self::None,
            ERROR_LEVEL => Self::FailedExecutions,
            _ => Self::EveryExecution,
        }
    }

    /// Whether an execution that `failed` is logged at this level.
    fn logs(self, failed: bool) -> bool {
        match self {
            Self::None => false,
            Self::FailedExecutions => failed,
            Self::EveryExecution => true,
        }
    }
}

/// The level `api_id` logs at, read from the API's own record, or `None` when its
/// `eventConfig` carries no `logConfig` — which is an API nothing is logged for.
#[must_use]
pub fn logging(store: &ServiceStore, api_id: &str) -> Option<Level> {
    let config = store
        .event_apis
        .get(api_id)?
        .event_config
        .log_config
        .as_ref()?;
    Some(Level::of(&config.log_level))
}

/// One execution this plane ran, as the API's logs report it.
#[derive(Debug)]
pub struct Executed<'a> {
    /// The request id the call's answer carries in [`super::REQUEST_ID_FIELD`], which every
    /// line of this execution names first.
    pub request_id: &'a str,
    /// The operation the call made ([`PUBLISH_OPERATION`]).
    pub operation: &'a str,
    /// The channel namespace's handler that operation ran ([`PUBLISH_HANDLER`]).
    pub handler: &'a str,
    /// The channel it made it on, as the plane normalises one.
    pub channel: &'a str,
    /// How many events the call CARRIED, and how many of them went out — the ones the channel
    /// namespace accepted. Every event of a batch is one or the other, so a call whose
    /// namespace refused an event is one with fewer out than in ([`Executed::failed`]).
    pub in_events: usize,
    pub out_events: usize,
    /// The sentence each event the channel namespace REFUSED was refused with, in the order
    /// the batch carried them — empty for a handler that refused none.
    pub errors: &'a [&'a str],
    /// The status the call was answered with.
    pub status: u16,
    /// How long answering it took.
    pub latency: Duration,
}

impl Executed<'_> {
    /// Whether this execution went WRONG: a channel namespace that could not accept every
    /// event of the batch, which is the class the `ERROR` level logs.
    fn failed(&self) -> bool {
        self.out_events < self.in_events
    }
}

/// Write what the API logs about one execution into that API's log group.
///
/// Reads the API's `logConfig` as it stands NOW, so a client that changed the level with
/// `UpdateApi` is logged at the level in force when the call was served. Call it with NO store
/// guard held — it awaits.
pub async fn delivered(context: &PlaneContext, executed: &Executed<'_>) {
    let Some(level) = logging(&context.state.lock(), &context.api_id) else {
        return;
    };
    let lines = lines(&context.api_id, level, executed);
    if lines.is_empty() {
        return;
    }
    let group = log_group(&context.api_id);
    if !::service_common::cloudwatch_logs::delivered_over(
        &context.calls.callback,
        &context.calls.region,
        &group,
        executed.request_id,
        &lines,
    )
    .await
    {
        ::tracing::debug!(
            api_id = %context.api_id,
            log_group = %group,
            "what this API logs about a call could not be delivered to CloudWatch Logs"
        );
    }
}

/// The lines one execution writes at `level`, in the order they are written — and none at all
/// for an execution the level does not log.
#[must_use]
pub fn lines(api_id: &str, level: Level, executed: &Executed<'_>) -> Vec<String> {
    if !level.logs(executed.failed()) {
        return Vec::new();
    }
    vec![
        line(executed, &execution_stage(BEGIN_EXECUTION, executed)),
        line(executed, &handler_summary(executed)),
        line(executed, &execution_stage(END_EXECUTION, executed)),
        line(executed, &request_summary(api_id, executed)),
    ]
}

/// The line that BEGINS or ENDS the execution: which operation the call made, and the channel
/// it made it on.
fn execution_stage(stage: &str, executed: &Executed<'_>) -> String {
    format!(
        "{stage} - Operation: {} - Channel {}",
        executed.operation, executed.channel
    )
}

/// The summary of the HANDLER the channel namespace ran for this call: which handler it was —
/// the name its own `logType` carries ([`handler_log_type`]) — what it did with the events,
/// how many came in and how many it let out, and what it refused any of them with.
fn handler_summary(executed: &Executed<'_>) -> String {
    let summary = json!({
        "logType": handler_log_type(executed.handler),
        "requestId": executed.request_id,
        "channel": executed.channel,
        "handler": executed.handler,
        "inEvents": executed.in_events,
        "outEvents": executed.out_events,
        "errors": executed.errors,
        "latency": nanos(executed.latency),
    });
    format!("{HANDLER_SUMMARY}{summary}")
}

/// The summary of the request as a whole: what it was answered with, how long that took and
/// what became of the events it carried — how many came IN and how many went OUT.
fn request_summary(api_id: &str, executed: &Executed<'_>) -> String {
    let summary = json!({
        "logType": REQUEST_SUMMARY_LOG_TYPE,
        "requestId": executed.request_id,
        "apiId": api_id,
        "channel": executed.channel,
        "operation": executed.operation,
        "statusCode": executed.status,
        "inEvents": executed.in_events,
        "outEvents": executed.out_events,
        "latency": nanos(executed.latency),
    });
    format!("{REQUEST_SUMMARY}{summary}")
}

/// `span` in NANOSECONDS, which is the unit a record states a latency in — the unit the same
/// service's own request records state one in ([`crate::service::graphql_api::field_logs`]). A
/// span longer than the widest number a record can carry saturates rather than wrapping.
fn nanos(span: Duration) -> u64 {
    u64::try_from(span.as_nanos()).unwrap_or(u64::MAX)
}

/// One line of an execution: the id of the request it belongs to, then what the line states
/// about that request.
///
/// The request comes FIRST because that is how a reader selects the lines of one call: the
/// client that published holds the id its answer carried and nothing else of what was logged,
/// so every line of one call is reachable from that id alone.
///
/// A line is cut at [`MAX_LINE_CHARACTERS`]: it holds request-derived values, so what one call
/// may put in the group is bounded here rather than by how long those values were.
fn line(executed: &Executed<'_>, stated: &str) -> String {
    let line = format!("{} {stated}", executed.request_id);
    match line.char_indices().nth(MAX_LINE_CHARACTERS) {
        // Cut on a character boundary, so what is delivered is still text.
        Some((at, _)) => line[..at].to_string(),
        None => line,
    }
}

/// How long one line this module writes may be, in characters.
///
/// An emulator bound, well inside what one `PutLogEvents` batch carries: the values a line
/// states — the channel a publish addressed, and the sentences its channel namespace refused
/// events with — come from the call, so a call cannot choose how much its API writes about it.
/// What a cut line keeps is its beginning, which is the request it belongs to and what it
/// states about that request.
const MAX_LINE_CHARACTERS: usize = 8 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    /// One execution, as the endpoint hands one to this module: a batch of three events, of
    /// which `failed` were not accepted, each refused with a sentence of the handler's own.
    fn executed(failed: usize) -> Executed<'static> {
        const REFUSED: [&str; 3] = [
            "payload.ok must be true",
            "payload.ok must be true",
            "payload.ok must be true",
        ];
        let in_events = 3;
        Executed {
            request_id: "11111111-2222-4333-8444-555555555555",
            operation: PUBLISH_OPERATION,
            handler: PUBLISH_HANDLER,
            channel: "/default/room1",
            in_events,
            out_events: in_events - failed,
            errors: &REFUSED[..failed],
            status: 200,
            latency: Duration::from_millis(3),
        }
    }

    /// RULE: `logLevel` decides WHICH executions are logged — none, the ones that went wrong,
    /// or every one — and every value the model carries beyond `NONE` and `ERROR` logs every
    /// execution. Source: `EventLogLevel`'s own values
    /// (`smithy_query(query="shape",shape="EventLogLevel")`).
    #[test]
    fn each_level_logs_the_executions_its_own_rule_names() {
        // The rows span what the rule generalises over: the level (every value the model
        // carries, and one it does not) and what became of the batch — every event accepted,
        // one event the namespace could not accept, and a batch none of which it could.
        for level in ["NONE", "ERROR", "ALL", "INFO", "DEBUG", "SOMETHING_ELSE"] {
            for (case, failed) in [
                ("every event accepted", 0),
                ("one event the namespace could not accept", 1),
                ("a batch none of which it accepted", 3),
            ] {
                let written = lines("abcd1234", Level::of(level), &executed(failed));
                let expected = match Level::of(level) {
                    Level::None => false,
                    Level::FailedExecutions => failed > 0,
                    Level::EveryExecution => true,
                };
                assert_eq!(
                    !written.is_empty(),
                    expected,
                    "case ({level:?}, {case:?}): expected the execution to be logged={expected}, \
                     got {written:?}"
                );
                for written in &written {
                    assert!(
                        written.starts_with(&format!("{} ", executed(failed).request_id)),
                        "case ({level:?}, {case:?}): expected a line naming the request first, \
                         got {written:?}"
                    );
                }
            }
        }
    }

    /// RULE: a logged execution writes the line that begins it, the line that ends it — each
    /// naming the operation the call made and the channel it made it on — the summary of the
    /// handler the channel namespace ran, and ONE summary of the request as a whole, carrying
    /// what the call was answered with.
    #[test]
    fn an_execution_is_written_as_its_begin_end_and_summary_lines() {
        // The rows span the channels a publish addresses: one of a namespace's own paths, a
        // nested path, and the namespace itself.
        for channel in ["/default/room1", "/default/room1/thread", "/default"] {
            let executed = Executed {
                channel,
                ..executed(0)
            };
            let written = lines("abcd1234", Level::EveryExecution, &executed);
            let texts: Vec<&str> = written
                .iter()
                .filter_map(|line| line.split_once(' ').map(|(_request, text)| text))
                .collect();
            for stage in [BEGIN_EXECUTION, END_EXECUTION] {
                let stated = format!("{stage} - Operation: Publish - Channel {channel}");
                assert!(
                    texts.contains(&stated.as_str()),
                    "case {channel:?}: expected a line reading {stated:?}, got {texts:?}"
                );
            }
            let summaries: Vec<&&str> = texts
                .iter()
                .filter(|text| text.starts_with(REQUEST_SUMMARY))
                .collect();
            assert_eq!(
                summaries.len(),
                1,
                "case {channel:?}: expected one summary of the request, got {texts:?}"
            );
            let summary: ::serde_json::Value = summaries
                .first()
                .and_then(|text| text.strip_prefix(REQUEST_SUMMARY))
                .and_then(|document| ::serde_json::from_str(document).ok())
                .unwrap_or_else(|| panic!("case {channel:?}: expected a summary, got {texts:?}"));
            assert_eq!(
                (
                    summary["requestId"].as_str(),
                    summary["apiId"].as_str(),
                    summary["channel"].as_str(),
                    summary["operation"].as_str(),
                    summary["statusCode"].as_u64(),
                    summary["inEvents"].as_u64(),
                    summary["outEvents"].as_u64(),
                ),
                (
                    Some(executed.request_id),
                    Some("abcd1234"),
                    Some(channel),
                    Some(PUBLISH_OPERATION),
                    Some(u64::from(executed.status)),
                    Some(executed.in_events as u64),
                    Some(executed.out_events as u64),
                ),
                "case {channel:?}: expected the summary of this request, got {summary}"
            );

            // And ONE summary of the handler the namespace ran, stating which handler it was
            // and what it did with the events.
            let handlers: Vec<&&str> = texts
                .iter()
                .filter(|text| text.starts_with(HANDLER_SUMMARY))
                .collect();
            assert_eq!(
                handlers.len(),
                1,
                "case {channel:?}: expected one summary of the handler, got {texts:?}"
            );
            let handler: ::serde_json::Value = handlers
                .first()
                .and_then(|text| text.strip_prefix(HANDLER_SUMMARY))
                .and_then(|document| ::serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!("case {channel:?}: expected a handler summary, got {texts:?}")
                });
            let log_type = handler_log_type(PUBLISH_HANDLER);
            assert_eq!(
                (
                    handler["logType"].as_str(),
                    handler["channel"].as_str(),
                    handler["handler"].as_str(),
                    handler["inEvents"].as_u64(),
                    handler["outEvents"].as_u64(),
                    handler["errors"].as_array().map(Vec::len),
                ),
                (
                    Some(log_type.as_str()),
                    Some(channel),
                    Some(PUBLISH_HANDLER),
                    Some(executed.in_events as u64),
                    Some(executed.out_events as u64),
                    Some(0),
                ),
                "case {channel:?}: expected the summary of the handler, got {handler}"
            );
        }
    }

    /// RULE: the `logType` a handler's summary carries NAMES THE HANDLER that ran — its own
    /// name capitalised and followed by `Handler` — rather than restating the kind of line the
    /// label already gave, so the field a reader filters on tells one handler's executions from
    /// another's.
    #[test]
    fn the_handler_summary_log_type_names_the_handler_that_ran() {
        // The rows span the handlers a channel namespace runs — the one a publish runs and the
        // one a subscribe runs, as the namespace's code exports them
        // (`super::handlers::ON_PUBLISH`, `super::handlers::ON_SUBSCRIBE`) — and the operation
        // each is run for. A name of one character and an empty one are the edges of the
        // capitalising itself.
        for (case, operation, handler, expected) in [
            ("a publish", PUBLISH_OPERATION, PUBLISH_HANDLER, "OnPublishHandler"),
            (
                "a subscribe",
                "Subscribe",
                super::super::handlers::ON_SUBSCRIBE,
                "OnSubscribeHandler",
            ),
            ("a one-character name", "Publish", "o", "OHandler"),
            ("no name at all", "Publish", "", "Handler"),
        ] {
            assert_eq!(
                handler_log_type(handler),
                expected,
                "case {case:?}: expected the logType {expected:?}, got {:?}",
                handler_log_type(handler)
            );
            let executed = Executed {
                operation,
                handler,
                ..executed(0)
            };
            let written = lines("abcd1234", Level::EveryExecution, &executed);
            let summary: ::serde_json::Value = written
                .iter()
                .filter_map(|line| line.split_once(' ').map(|(_request, text)| text))
                .find_map(|text| text.strip_prefix(HANDLER_SUMMARY))
                .and_then(|document| ::serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a handler summary, got {written:?}")
                });
            assert_eq!(
                (
                    summary["logType"].as_str(),
                    summary["channel"].as_str(),
                    summary["errors"].as_array().map(Vec::len),
                ),
                (Some(expected), Some(executed.channel), Some(0)),
                "case {case:?}: expected the summary to name the handler that ran, got {summary}"
            );
            // And the record of the request as a whole keeps naming its OWN kind: the handler's
            // name belongs to the handler's record.
            let request: ::serde_json::Value = written
                .iter()
                .filter_map(|line| line.split_once(' ').map(|(_request, text)| text))
                .find_map(|text| text.strip_prefix(REQUEST_SUMMARY))
                .and_then(|document| ::serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a request summary, got {written:?}")
                });
            assert_eq!(
                request["logType"].as_str(),
                Some(REQUEST_SUMMARY_LOG_TYPE),
                "case {case:?}: expected the request summary to name its own kind, got {request}"
            );
        }
    }

    /// RULE: the summary of the handler states what it refused each event it refused with, so
    /// a reader of the group sees WHY a published event did not go out.
    #[test]
    fn the_handler_summary_states_what_the_namespace_refused() {
        // The rows span what the batch generalises over: a handler that refused none of the
        // events, one, and every one of them.
        for failed in [0, 1, 3] {
            let executed = executed(failed);
            let written = lines("abcd1234", Level::EveryExecution, &executed);
            let handler: ::serde_json::Value = written
                .iter()
                .filter_map(|line| line.split_once(' ').map(|(_request, text)| text))
                .find_map(|text| text.strip_prefix(HANDLER_SUMMARY))
                .and_then(|document| ::serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!("case {failed}: expected a handler summary, got {written:?}")
                });
            assert_eq!(
                (
                    handler["errors"].as_array().map(Vec::len),
                    handler["outEvents"].as_u64(),
                ),
                (Some(failed), Some((executed.in_events - failed) as u64)),
                "case {failed}: expected the events the handler refused, got {handler}"
            );
        }
    }

    /// RULE: what one call puts in the group is bounded by the API's own rule rather than by
    /// how long the values the call carried were.
    #[test]
    fn one_call_writes_no_more_than_the_bound_however_long_its_values_are() {
        // The rows span what the length generalises over: a channel of ordinary length, one at
        // the longest a channel path takes, and a refusal sentence far past the bound — the
        // value a handler's own output can make arbitrarily long.
        let long_sentence = "s".repeat(MAX_LINE_CHARACTERS * 4);
        let sentences = [long_sentence.as_str()];
        for (case, channel, errors) in [
            ("an ordinary channel", "/default/room1", &[][..]),
            ("a long channel path", "/default/room1/thread/reply/leaf", &[][..]),
            ("a long refusal sentence", "/default/room1", &sentences[..]),
        ] {
            let executed = Executed {
                channel,
                errors,
                out_events: 3 - errors.len(),
                ..executed(0)
            };
            for written in lines("abcd1234", Level::EveryExecution, &executed) {
                let characters = written.chars().count();
                assert!(
                    characters <= MAX_LINE_CHARACTERS,
                    "case {case:?}: expected at most {MAX_LINE_CHARACTERS} characters, got \
                     {characters}"
                );
            }
        }
    }
}
