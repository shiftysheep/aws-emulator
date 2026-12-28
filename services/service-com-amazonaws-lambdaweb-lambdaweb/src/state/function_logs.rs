// SPDX-License-Identifier: CC0-1.0

//! What a web function's RUN leaves in its log groups.
//!
//! `LoggingConfig$logGroup` is "the name of the Amazon CloudWatch Logs log group the web
//! function sends logs to", so a run of a revision's code is reported WHERE that member
//! says: the records go into CloudWatch Logs through that service's own ingest path
//! ([`::service_common::cloudwatch_logs::delivered_over`]), so a record this service
//! delivered and one a client reads back with `FilterLogEvents` cannot disagree. Two groups
//! receive them — the one the configuration names and its `.local` twin
//! ([`LOCAL_GROUP_SUFFIX`]) — because a web function's output is published both centrally
//! and beside the environment that produced it, and a consumer reading either group reads
//! the same run.
//!
//! What one run leaves is what the run actually produced and nothing else:
//!
//! * the APPLICATION records — the lines the revision's own code wrote to its standard
//!   output and error ([`super::web_runtime::RunReport::output`]), one record each, at the
//!   level an unclassified line carries ([`LEVEL_INFO`]), each stating the Region the
//!   environment that wrote it runs in ([`RunLog::region`]), so a consumer that filters,
//!   groups or routes records by where they were produced reads it off the record itself —
//!   and, for a line the code wrote WHILE SERVING the request rather than while it was being
//!   loaded ([`RunLog::serving_from`]), the request it was answering and the endpoint that
//!   request addressed;
//! * for a run whose INITIALIZATION failed — the code raised while it was being loaded,
//!   before it could serve anything ([`super::web_runtime::HandlerOutcome::InitFailed`]) —
//!   one further application record at [`LEVEL_ERROR`], naming the platform class of that
//!   failure and carrying the message the code's own error worded
//!   ([`init_code_error_message`]);
//! * the PLATFORM record of the initialization itself ([`init_report`]), which states — in
//!   the `record` member a platform event carries its own fields in — what the phase came to,
//!   the revision that was initialized and the request whose environment it was: a run that
//!   went on to serve succeeded, and one whose code raised while loading failed under that
//!   same class. It is what a client's alarm on a deployment that cannot start reads, so it
//!   is written for every run whose initialization SETTLED rather than only for the failing
//!   one.
//!
//! Nothing here is synthesised: a record exists because the run produced it, and the only
//! variable part of the failure records is the message the revision's code threw. A request
//! that reached no run of the revision's code at all leaves NOTHING here — no output to
//! report, and no initialization to report the outcome of — and neither does a run whose
//! initialization a bound ended before it settled ([`Initialization`]): a status for a phase
//! nothing watched finish would report work nothing performed.
//!
//! The delivery is BEST EFFORT, as every vended-logs write is: the client at the published
//! address has already been answered, so a group the account has since deleted, or a write
//! CloudWatch Logs refuses, is reported in tracing rather than failing the answer.

use std::time::SystemTime;

/// The in-process transport this service's log records are delivered over, held by the data
/// plane because a published endpoint answers requests long after the call that opened it
/// returned and has no request context of its own.
///
/// Established where the endpoint's address is opened ([`super::open_endpoint_plane`]) —
/// the one path that has both a request's context and this store — exactly as the key leg
/// beside it is ([`super::revision_key::KeyLeg`]). `None` is the answer for a store nothing
/// has established it on, which delivers nothing.
#[derive(Clone, Default)]
pub struct LogTransport {
    callback: Option<::smithy_server_runtime::EmbeddedEmulator>,
}

/// Written by hand rather than derived: the transport is a router handle and carries no
/// `Debug`. What is diagnosable is whether records can be delivered at all.
impl std::fmt::Debug for LogTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LogTransport")
            .field("established", &self.callback.is_some())
            .finish()
    }
}

impl LogTransport {
    /// Establish this transport from `callback` unless it is established already.
    ///
    /// Idempotent and never re-established, for the same reason the key leg beside it is:
    /// one process has one emulator, so the first endpoint published on it states the
    /// transport for every request any endpoint of it serves afterwards.
    pub fn establish(&mut self, callback: &::smithy_server_runtime::EmbeddedEmulator) {
        if self.callback.is_none() {
            self.callback = Some(callback.clone());
        }
    }
}

/// The suffix of the second log group a web function's records are written into: beside the
/// group the configuration names, the records are published in that group's `.local` twin.
pub const LOCAL_GROUP_SUFFIX: &str = ".local";

/// The level an application record carries when the line that produced it names none, which
/// is every line a server writes to its standard output.
const LEVEL_INFO: &str = "INFO";

/// The level the record of a failure carries.
const LEVEL_ERROR: &str = "ERROR";

/// The PLATFORM class of a web function whose code raised while it was being loaded, before
/// it could serve: the class the endpoint reports such a request with, and the one the
/// record of the failed initialization names.
pub const INIT_CODE_ERROR: &str = "Application.InitCodeError";

/// The kind of platform record that states what an initialization came to.
const INIT_REPORT_TYPE: &str = "platform.initReport";

/// What an initialization came to, as its own record states it.
const STATUS_SUCCESS: &str = "success";
const STATUS_FAILURE: &str = "failure";

/// What one run of a revision's code is reported as leaving in the function's log groups.
#[derive(Debug, Clone)]
pub struct RunLog<'run> {
    /// The Region the execution environment that produced these records runs in — the Region
    /// the function the run served belongs to ([`super::FunctionKey::region`]) — which every
    /// application record states.
    pub region: &'run str,
    /// The revision whose code ran, which the record of the initialization names.
    pub revision_id: &'run str,
    /// The id the response this run answered under was reported by
    /// (`lambda-web-request-id`), which names the environment the run happened in: this
    /// emulator builds one engine per request, so one run is one environment and the stream
    /// its records are written to is that environment's.
    pub request_id: &'run str,
    /// The endpoint the request this run served was addressed to, which the records of the
    /// lines written while serving it name beside that request
    /// ([`RunLog::serving_from`]).
    pub endpoint_name: &'run str,
    /// The lines the code itself wrote while it ran, in the order it wrote them.
    pub output: &'run [String],
    /// Where in [`Self::output`] the lines the code wrote WHILE SERVING the request begin
    /// ([`super::web_runtime::RunReport::serving_from`]): the lines before it belong to the
    /// run's initialization and name no request, and the ones from it on were written with
    /// the request in hand.
    pub serving_from: usize,
    /// What the run's INITIALIZATION came to, which the platform record of the phase states.
    pub initialization: Initialization<'run>,
}

/// What a run's INITIALIZATION — the loading of the revision's code, before it serves
/// anything — came to.
///
/// Only a phase whose END this run observed is reported as one: the record of an
/// initialization states what the phase came to, so a run whose loading nothing saw the end
/// of leaves its own output and no platform record, rather than a status for a phase nobody
/// watched finish.
#[derive(Debug, Clone, Copy)]
pub enum Initialization<'run> {
    /// The code got past loading: the phase completed, whatever the request then came to.
    Completed,
    /// It raised while it was being loaded, with the message its own error carried.
    Failed(&'run str),
    /// A bound of the run ended it before the phase got either way, so what it came to is
    /// not known.
    Unsettled,
}

/// The message the record of a failed initialization carries: the platform class of the
/// failure, and the message the revision's own code threw.
#[must_use]
pub fn init_code_error_message(raised: &str) -> String {
    format!("{INIT_CODE_ERROR}: could not load customer code: {raised}")
}

/// Deliver `run` into the log groups of the function `log_group` configures, in `region`.
///
/// Call it for a run that STARTED the revision's code ([`super::web_runtime::RunReport::
/// started`]) and for no other: a request that reached no run at all produced nothing for
/// these groups to hold, and a record of it would report work nothing performed.
///
/// Both groups receive the same records: the group the configuration names and its `.local`
/// twin. The groups are PUBLISHED by this service — a web function's log group is one Lambda
/// creates for it, not one the account was asked to create — so the write creates each group
/// it does not find, which is what [`::service_common::cloudwatch_logs::delivered_over`] does.
///
/// Call it with NO store guard held: it awaits.
pub async fn delivered(
    transport: &LogTransport,
    region: &str,
    log_group: &str,
    run: &RunLog<'_>,
) {
    let Some(callback) = transport.callback.as_ref() else {
        return;
    };
    let at = SystemTime::now();
    let stream = run_stream(at, run);
    let records = records(at, run);
    for group in [
        log_group.to_string(),
        format!("{log_group}{LOCAL_GROUP_SUFFIX}"),
    ] {
        let written = ::service_common::cloudwatch_logs::delivered_over(
            callback, region, &group, &stream, &records,
        )
        .await;
        if !written {
            ::tracing::warn!(
                log_group = %group,
                revision_id = %run.revision_id,
                "a web function run's log records could not be delivered to its log group"
            );
        }
    }
}

/// The log STREAM one run's records are written to: the day they were written, the revision
/// that ran and the environment it ran in, which is the layout a reader of a function's log
/// group walks its streams in.
fn run_stream(at: SystemTime, run: &RunLog<'_>) -> String {
    let day = ::chrono::DateTime::<::chrono::Utc>::from(at).format("%Y/%m/%d");
    let revision = run.revision_id;
    let environment = run.request_id;
    format!("{day}/[{revision}]{environment}")
}

/// The records one run leaves, in the order a reader of the group reads them: the code's own
/// output, the failure record of an initialization that did not complete, and the platform
/// record of the initialization itself — which only a run whose phase settled leaves
/// ([`Initialization`]).
fn records(at: SystemTime, run: &RunLog<'_>) -> Vec<String> {
    let served = Served {
        request_id: run.request_id,
        endpoint_name: run.endpoint_name,
    };
    let mut records: Vec<String> = run
        .output
        .iter()
        .enumerate()
        .map(|(written, line)| {
            application_record(
                at,
                run.region,
                LEVEL_INFO,
                line,
                // The lines from the boundary on were written with the request in hand; the
                // ones before it are the initialization's and name no request.
                (written >= run.serving_from).then_some(served),
            )
        })
        .collect();
    if let Initialization::Failed(raised) = run.initialization {
        // Code that raised while it was being LOADED never served anything, so the record of
        // that failure names no request.
        records.push(application_record(
            at,
            run.region,
            LEVEL_ERROR,
            &init_code_error_message(raised),
            None,
        ));
    }
    match run.initialization {
        Initialization::Completed => records.push(init_report(at, run, false)),
        Initialization::Failed(_) => records.push(init_report(at, run, true)),
        Initialization::Unsettled => {}
    }
    records
}

/// ONE application record: the instant it was written, the level of the line, the line
/// itself and the Region of the environment that wrote it, as the structured log format
/// states them.
///
/// A line the run wrote WHILE SERVING a request names that request and the endpoint it was
/// addressed to as well (`served`), so a consumer reads which request a line belongs to off
/// the record; a line the run's initialization wrote belongs to no request and names none.
fn application_record(
    at: SystemTime,
    region: &str,
    level: &str,
    message: &str,
    served: Option<Served<'_>>,
) -> String {
    let mut record = ::serde_json::json!({
        "timestamp": instant(at),
        "level": level,
        "message": message,
        "region": region,
    });
    if let (Some(served), Some(members)) = (served, record.as_object_mut()) {
        members.insert(
            "requestId".to_string(),
            ::serde_json::json!(served.request_id),
        );
        members.insert(
            "endpointName".to_string(),
            ::serde_json::json!(served.endpoint_name),
        );
    }
    record.to_string()
}

/// The request a line was written while SERVING: the response it is answered under and the
/// endpoint it was addressed to.
#[derive(Debug, Clone, Copy)]
struct Served<'run> {
    request_id: &'run str,
    endpoint_name: &'run str,
}

/// The PLATFORM record of one initialization: the instant and the kind of event it is, and
/// the `record` member every platform event carries ITS OWN fields in — what the phase came
/// to, the class of the failure for a phase that failed (the field a client reads to tell WHY
/// a deployment could not start; a phase that succeeded names none, because there is none),
/// the revision that was initialized, and the request whose environment it was initialized
/// for.
///
/// A platform event states nothing of its own outside that member, exactly as the structured
/// platform records of this workspace's other Lambda runtime do: a consumer reads the event's
/// kind off `type` and everything that kind reports off `record`.
fn init_report(at: SystemTime, run: &RunLog<'_>, failed: bool) -> String {
    let mut reported = ::serde_json::json!({
        "status": if failed { STATUS_FAILURE } else { STATUS_SUCCESS },
    });
    if let Some(members) = reported.as_object_mut() {
        if failed {
            members.insert(
                "errorType".to_string(),
                ::serde_json::json!(INIT_CODE_ERROR),
            );
        }
        members.insert(
            "revisionId".to_string(),
            ::serde_json::json!(run.revision_id),
        );
        members.insert("requestId".to_string(), ::serde_json::json!(run.request_id));
    }
    ::serde_json::json!({
        "time": instant(at),
        "type": INIT_REPORT_TYPE,
        "record": reported,
    })
    .to_string()
}

/// An instant as a record states it, rendered by the one renderer this workspace writes a
/// date-time outside a modelled member with.
///
/// An instant that renderer answers nothing for — one outside the range a date-time holds —
/// is recorded at warn level and stated as the empty string rather than dropping the record:
/// a record with no instant is still the run's own account of itself, and the warning is what
/// says the instant was unreadable rather than absent.
fn instant(at: SystemTime) -> String {
    let rendered = ::service_common::date_time_json::date_time_text_with(
        &::aws_smithy_types::DateTime::from(at),
        ::service_common::date_time_json::FractionalSeconds::Milliseconds,
    );
    if rendered.is_none() {
        ::tracing::warn!("a web function run's record states no instant this renderer could write");
    }
    rendered.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every case below is written at, as a record states it.
    const WRITTEN_AT: &str = "2026-02-03T04:05:06.750Z";

    /// That instant itself, so the records a case reads back differ only in what the run
    /// produced.
    fn at() -> SystemTime {
        let parsed = ::service_common::date_time_json::date_time_of(WRITTEN_AT)
            .expect("the instant above is one this workspace's own reader parses");
        SystemTime::try_from(parsed).expect("an instant after the epoch")
    }

    /// The `level` and `message` of each application record of `records`, and what each
    /// platform record states — its own `record` member — as a reader of the group projects
    /// them.
    fn projected(records: &[String]) -> (Vec<(String, String)>, Vec<::serde_json::Value>) {
        let mut application = Vec::new();
        let mut platform = Vec::new();
        for record in records {
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(record).expect("every record is one JSON object");
            match parsed.get("type").and_then(::serde_json::Value::as_str) {
                Some(kind) => {
                    assert_eq!(kind, INIT_REPORT_TYPE, "the only platform record of a run");
                    assert_eq!(
                        parsed.as_object().map(::serde_json::Map::len),
                        Some(3),
                        "a platform event states the instant, its kind and its own record, got \
                         {parsed:?}"
                    );
                    platform.push(parsed["record"].clone());
                }
                None => application.push((
                    parsed["level"].as_str().unwrap_or_default().to_string(),
                    parsed["message"].as_str().unwrap_or_default().to_string(),
                )),
            }
        }
        (application, platform)
    }

    /// RULE: a run whose initialization FAILED leaves the code's own output, an `ERROR`
    /// record naming the platform class of the failure and carrying the message the code
    /// threw, and a platform record of the phase reporting that class; a run that got past
    /// loading leaves its output and a record of the phase that succeeded; and a run whose
    /// initialization never settled leaves its output and NO record of the phase, because
    /// nothing watched it finish. The platform record states what it reports INSIDE its own
    /// `record` member — the status, the class of a failure, the revision that was
    /// initialized and the request whose environment it was — and nothing beside it.
    #[test]
    fn what_a_run_leaves_states_what_its_initialization_came_to() {
        // (case, the lines the code wrote, what its initialization came to)
        let rows: [(&str, &[&str], Initialization<'_>); 6] = [
            ("a run that served", &["up"], Initialization::Completed),
            ("a run that wrote nothing", &[], Initialization::Completed),
            (
                "a run whose code raised while loading",
                &["booting"],
                Initialization::Failed("refused to start"),
            ),
            (
                "a run that raised before writing anything",
                &[],
                Initialization::Failed("Cannot find module './missing'"),
            ),
            (
                "a run a bound ended while it was still loading",
                &["booting"],
                Initialization::Unsettled,
            ),
            (
                "a run a bound ended before it wrote anything",
                &[],
                Initialization::Unsettled,
            ),
        ];
        for (case, lines, initialization) in rows {
            let output: Vec<String> = lines.iter().map(|line| (*line).to_string()).collect();
            let records = records(
                at(),
                &RunLog {
                    region: "us-east-1",
                    revision_id: "1",
                    request_id: "01JQZ",
                    endpoint_name: "site",
                    output: &output,
                    serving_from: output.len(),
                    initialization,
                },
            );
            let (application, platform) = projected(&records);
            let mut expected: Vec<(String, String)> = lines
                .iter()
                .map(|line| (LEVEL_INFO.to_string(), (*line).to_string()))
                .collect();
            if let Initialization::Failed(raised) = initialization {
                expected.push((
                    LEVEL_ERROR.to_string(),
                    format!("Application.InitCodeError: could not load customer code: {raised}"),
                ));
            }
            assert_eq!(
                application, expected,
                "case {case:?}: expected the application records of that run, got {application:?}"
            );
            let reported = match initialization {
                Initialization::Failed(_) => vec![::serde_json::json!({
                    "status": "failure",
                    "errorType": "Application.InitCodeError",
                    "revisionId": "1",
                    "requestId": "01JQZ",
                })],
                Initialization::Completed => vec![::serde_json::json!({
                    "status": "success",
                    "revisionId": "1",
                    "requestId": "01JQZ",
                })],
                Initialization::Unsettled => Vec::new(),
            };
            assert_eq!(
                platform, reported,
                "case {case:?}: expected the records of the initialization, got {platform:?}"
            );
        }
    }

    /// RULE: one run's records are written to the stream of the ENVIRONMENT it ran in: the
    /// day, the revision that ran and that environment.
    #[test]
    fn a_runs_records_are_written_to_the_stream_of_its_environment() {
        let stream = run_stream(
            at(),
            &RunLog {
                region: "us-east-1",
                revision_id: "3",
                request_id: "ABCDEF",
                endpoint_name: "site",
                output: &[],
                serving_from: 0,
                initialization: Initialization::Completed,
            },
        );
        assert_eq!(
            stream, "2026/02/03/[3]ABCDEF",
            "expected the day, the revision and the environment, got {stream:?}"
        );
    }

    /// RULE: every application record a run leaves states the Region the environment that
    /// wrote it runs in, beside the instant, the level and the line itself — whatever the run
    /// wrote, whatever its initialization came to and whichever Region it ran in — and a line
    /// the run wrote WHILE SERVING the request names that request and the endpoint it
    /// addressed as well, while a line its initialization wrote names neither.
    #[test]
    fn every_application_record_states_the_region_and_a_served_line_its_request() {
        // (case, the Region the run happened in, the lines the code wrote, where the ones it
        // wrote while serving begin, what its initialization came to). The Regions are ones
        // this emulator serves a function in: a key's Region is the Region its request was
        // signed for (`crate::state::request_region`), so any Region name is one a run can
        // carry.
        let rows: [(&str, &str, &[&str], usize, Initialization<'_>); 6] = [
            (
                "one line, written while loading",
                "us-west-2",
                &["boot"],
                1,
                Initialization::Completed,
            ),
            (
                "a line written while loading and one written while serving",
                "eu-central-1",
                &["boot", "request /hello"],
                1,
                Initialization::Completed,
            ),
            (
                "every line written while serving",
                "ap-southeast-2",
                &["request /a", "request /a done"],
                0,
                Initialization::Completed,
            ),
            (
                "a run whose code raised while loading",
                "ap-southeast-2",
                &["booting"],
                1,
                Initialization::Failed("refused to start"),
            ),
            (
                "a run a bound ended while loading",
                "sa-east-1",
                &["booting"],
                1,
                Initialization::Unsettled,
            ),
            (
                "a run that wrote nothing at all",
                "us-east-1",
                &[],
                0,
                Initialization::Completed,
            ),
        ];
        for (case, region, lines, serving_from, initialization) in rows {
            let output: Vec<String> = lines.iter().map(|line| (*line).to_string()).collect();
            let written = records(
                at(),
                &RunLog {
                    region,
                    revision_id: "2",
                    request_id: "01JQZ",
                    endpoint_name: "site",
                    output: &output,
                    serving_from,
                    initialization,
                },
            );
            // Every record of the run that is one of the code's own lines or the record of a
            // failure it raised — the application records, the ones a client's consumer
            // filters by Region.
            let application: Vec<::serde_json::Value> = written
                .iter()
                .map(|record| {
                    ::serde_json::from_str(record).expect("every record is one JSON object")
                })
                .filter(|parsed: &::serde_json::Value| parsed.get("type").is_none())
                .collect();
            let expected_count = lines.len()
                + usize::from(matches!(initialization, Initialization::Failed(_)));
            assert_eq!(
                application.len(),
                expected_count,
                "case {case:?}: expected the run's application records, got {application:?}"
            );
            for (written, parsed) in application.iter().enumerate() {
                let stated = parsed
                    .get("region")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    stated, region,
                    "case {case:?}: expected the Region the run happened in, got {stated:?} in \
                     {parsed:?}"
                );
                let mut members: Vec<&str> = parsed
                    .as_object()
                    .map(|members| members.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                members.sort_unstable();
                // The record of a line the run wrote while serving names the request and the
                // endpoint beside the four members every application record carries; the
                // record of the init failure, which served nothing, names neither.
                let served = written >= serving_from && written < lines.len();
                let expected = if served {
                    vec![
                        "endpointName",
                        "level",
                        "message",
                        "region",
                        "requestId",
                        "timestamp",
                    ]
                } else {
                    vec!["level", "message", "region", "timestamp"]
                };
                assert_eq!(
                    members, expected,
                    "case {case:?}: expected the members of record {written} of that run, got \
                     {members:?}"
                );
                if served {
                    assert_eq!(
                        (
                            parsed.get("requestId").and_then(::serde_json::Value::as_str),
                            parsed
                                .get("endpointName")
                                .and_then(::serde_json::Value::as_str)
                        ),
                        (Some("01JQZ"), Some("site")),
                        "case {case:?}: expected the request and endpoint of record {written}, \
                         got {parsed:?}"
                    );
                }
            }
        }
    }

    /// RULE: every record states the instant it was written, in the structured form a reader
    /// of the group parses.
    #[test]
    fn every_record_states_the_instant_it_was_written() {
        let records = records(
            at(),
            &RunLog {
                region: "eu-west-3",
                revision_id: "7",
                request_id: "01JQZ",
                endpoint_name: "site",
                output: &["line".to_string()],
                serving_from: 1,
                initialization: Initialization::Failed("raised"),
            },
        );
        for record in &records {
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(record).expect("every record is one JSON object");
            let stated = parsed
                .get("timestamp")
                .or_else(|| parsed.get("time"))
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                stated, WRITTEN_AT,
                "expected the instant the record was written, got {stated:?} in {record:?}"
            );
        }
    }
}
