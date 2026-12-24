// SPDX-License-Identifier: CC0-1.0

//! The REQUEST ID an Event API's publish endpoint names each answer by, and what the API with
//! an `eventConfig.logConfig` LOGS about the calls that endpoint served.
//!
//! The rule these cases assert, one level above the recorded case (one publish, whose response
//! field the recorded client reads to correlate the event it published with what was logged
//! about delivering it):
//!
//! > Every HTTP answer an Event API's publish endpoint writes — the publish's own answer and
//! > every refusal that endpoint words — carries the id of the request it answers in
//! > `x-amzn-RequestId`, a UUID the emulator mints per request, and no two requests are
//! > answered under one id. An API whose `eventConfig` carries a `logConfig` writes what it
//! > logs about the publishes that endpoint RAN into the log group of that API,
//! > `/aws/appsync/apis/<apiId>`, as the line that began the execution and the line that ended
//! > it, each naming the request it belongs to first and then the operation the call made and
//! > the channel it made it on; WHICH executions are logged is what `logLevel` states — none at
//! > `NONE`, the ones that went wrong at `ERROR`, and every one at every other value — and an
//! > API that configures no logging at all leaves the account holding no such group.
//!
//! The rows differ along what the rule generalises over: the ANSWER, since the rule is of
//! every answer the endpoint writes — a publish it serves, a publish nothing authorizes, a
//! body that is no publish document, a path it does not serve, and a method it does not serve
//! the publish route with — and, for what is logged, the LEVEL the API logs at and whether the
//! namespace accepted every event of the batch.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{
    create_configured_event_api, create_event_api, create_namespace, EventApi,
};
use crate::graphql_api_field_logging::logs;
use crate::graphql_api_mapping_template_resolvers::{emulator, try_post_answer, REGION};

/// The response field an answer carries the request's own id in; the service's own copy is
/// `service::event_api::REQUEST_ID_FIELD`.
const REQUEST_ID_FIELD: &str = "x-amzn-requestid";

/// The path the HTTP endpoint publishes at; the service's own copy is
/// `service::event_api::publish::PUBLISH_PATH`.
const PUBLISH_PATH: &str = "/event";

/// What the line summarising a request as a whole states before the summary itself, and what
/// the line summarising the channel namespace's handler states before its own; the service's
/// own copies are in `service::event_api::logs`.
const REQUEST_SUMMARY: &str = "Request Summary: ";
const HANDLER_SUMMARY: &str = "Handler Summary: ";

/// The `logType` the summary of the handler a publish ran carries — the NAME of that handler,
/// which is what a reader filters one handler's executions by; the service's own copy is
/// `service::event_api::logs::handler_log_type`.
const PUBLISH_HANDLER_LOG_TYPE: &str = "OnPublishHandler";

#[tokio::test]
async fn every_answer_the_publish_endpoint_writes_names_the_request_it_answers() {
    let router = emulator();
    let api = create_event_api(&router, "publish-request-id").await;
    create_namespace(&router, &api.api_id, "default", None).await;

    /// One row: what a client sends to the announced HTTP endpoint, and the status the
    /// endpoint answers it with.
    struct Row<'a> {
        case: &'a str,
        method: &'a str,
        path: &'a str,
        body: Value,
        presents_the_key: bool,
        status: u16,
    }
    let rows: &[Row] = &[
        Row {
            case: "a publish the namespace accepts",
            method: "POST",
            path: PUBLISH_PATH,
            body: json!({"channel": "/default/room1", "events": ["{\"id\":1}"]}),
            presents_the_key: true,
            status: 200,
        },
        Row {
            case: "a publish presenting no material at all",
            method: "POST",
            path: PUBLISH_PATH,
            body: json!({"channel": "/default/room1", "events": ["{\"id\":1}"]}),
            presents_the_key: false,
            status: 401,
        },
        Row {
            case: "a body that is no publish document",
            method: "POST",
            path: PUBLISH_PATH,
            body: json!({"notAPublish": true}),
            presents_the_key: true,
            status: 400,
        },
        Row {
            case: "a path this endpoint does not serve",
            method: "POST",
            path: "/nothing-served-here",
            body: json!({"channel": "/default/room1", "events": []}),
            presents_the_key: true,
            status: 404,
        },
        Row {
            case: "the publish route addressed with another method",
            method: "GET",
            path: PUBLISH_PATH,
            body: json!({}),
            presents_the_key: true,
            status: 405,
        },
    ];

    let mut seen: Vec<String> = Vec::new();
    for row in rows {
        let case = row.case;
        // The key is filled in per row, because the row table cannot name a value the API
        // only minted at creation.
        let fields: Vec<(&str, &str)> = if row.presents_the_key {
            vec![("x-api-key", api.api_key.as_str())]
        } else {
            Vec::new()
        };
        let request_id = answered_request_id(
            case,
            &api,
            row.method,
            row.path,
            &row.body,
            &fields,
            row.status,
        )
        .await;
        // The id has the form AppSync identifies a request by — the canonical 8-4-4-4-12 UUID
        // text form — and no two requests share one.
        let groups: Vec<usize> = request_id.split('-').map(str::len).collect();
        assert_eq!(
            groups,
            vec![8, 4, 4, 4, 12],
            "case {case:?}: expected a UUID, got {request_id:?}"
        );
        assert!(
            request_id
                .chars()
                .all(|character| character == '-' || character.is_ascii_hexdigit()),
            "case {case:?}: expected hexadecimal UUID digits, got {request_id:?}"
        );
        assert!(
            !seen.contains(&request_id),
            "case {case:?}: expected an id no earlier request was answered with, got \
             {request_id:?} among {seen:?}"
        );
        seen.push(request_id);
    }
}

/// The id the endpoint answered one request under, having insisted the answer carried the
/// status the row expects and named the request at all.
async fn answered_request_id(
    case: &str,
    api: &EventApi,
    method: &str,
    path: &str,
    body: &Value,
    fields: &[(&str, &str)],
    expected_status: u16,
) -> String {
    let (status, answered, document) =
        try_post_answer(case, &api.http, path, method, body, fields)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the announced HTTP endpoint {:?} must answer this request",
                    api.http
                )
            });
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected the status {expected_status}, got {status} and {document}"
    );
    answered
        .iter()
        .find(|(field, _)| field == REQUEST_ID_FIELD)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: every answer carries {REQUEST_ID_FIELD}, got {answered:?}")
        })
}

/// The `eventConfig` of an API logging at `level`, or logging nothing at all when `level` is
/// `None` — every authorization mode `API_KEY`, as the recorded case configures one.
fn event_config(level: Option<&str>) -> Value {
    let mut config = json!({
        "authProviders": [{"authType": "API_KEY"}],
        "connectionAuthModes": [{"authType": "API_KEY"}],
        "defaultPublishAuthModes": [{"authType": "API_KEY"}],
        "defaultSubscribeAuthModes": [{"authType": "API_KEY"}],
    });
    if let Some(level) = level {
        // The role AppSync assumes to publish the API's logs
        // (`EventLogConfig$cloudWatchLogsRoleArn`), and the type of information to log
        // (`EventLogConfig$logLevel`).
        config["logConfig"] = json!({
            "logLevel": level,
            "cloudWatchLogsRoleArn":
                format!("arn:aws:iam::000000000000:role/appsync-{REGION}-events-logs"),
        });
    }
    config
}

/// A channel namespace handler that answers one event of a batch with an `error` of its own —
/// what makes an execution one that went WRONG, the class the `ERROR` level logs. Written as
/// AppSync's own handlers are, over `ctx.events`.
const GATE_HANDLER: &str = "export function onPublish(ctx) { return ctx.events.map((event) => \
     (event.payload && event.payload.ok === true) ? event \
     : ({ ...event, error: 'payload.ok must be true' })) }";

#[tokio::test]
async fn what_an_api_logs_about_a_publish_is_what_its_log_level_states() {
    /// One row: the level an API logs at (or no `logConfig` at all), and whether an execution
    /// whose every event the namespace accepted and one whose namespace refused an event are
    /// each logged at that level. Source: `EventLogConfig$logLevel` and `EventLogLevel`'s own
    /// values (`smithy_query(query="shape",shape="EventLogLevel")`).
    struct Row<'a> {
        case: &'a str,
        level: Option<&'a str>,
        accepted_execution_logged: bool,
        failed_execution_logged: bool,
    }
    let rows: &[Row] = &[
        Row {
            case: "ALL, which logs every execution",
            level: Some("ALL"),
            accepted_execution_logged: true,
            failed_execution_logged: true,
        },
        Row {
            case: "ERROR, which logs the executions that went wrong",
            level: Some("ERROR"),
            accepted_execution_logged: false,
            failed_execution_logged: true,
        },
        Row {
            case: "NONE, which logs no execution",
            level: Some("NONE"),
            accepted_execution_logged: false,
            failed_execution_logged: false,
        },
        Row {
            case: "DEBUG, a level above ERROR, which logs every execution",
            level: Some("DEBUG"),
            accepted_execution_logged: true,
            failed_execution_logged: true,
        },
        Row {
            case: "an API that configures no logging at all",
            level: None,
            accepted_execution_logged: false,
            failed_execution_logged: false,
        },
    ];
    for row in rows {
        let case = row.case;
        let router = emulator();
        let api = create_configured_event_api(
            &router,
            &format!("logs-{}", row.level.unwrap_or("absent")).to_ascii_lowercase(),
            event_config(row.level),
        )
        .await;
        create_namespace(&router, &api.api_id, "default", Some(GATE_HANDLER)).await;

        // One execution whose every event the namespace accepted, and one whose namespace
        // refused an event — the two classes the level tells apart — each read back by the id
        // its own answer carried.
        let channel = "/default/room1";
        let accepted = answered_request_id(
            case,
            &api,
            "POST",
            PUBLISH_PATH,
            &json!({"channel": channel, "events": ["{\"ok\":true}"]}),
            &[("x-api-key", api.api_key.as_str())],
            200,
        )
        .await;
        let failed = answered_request_id(
            case,
            &api,
            "POST",
            PUBLISH_PATH,
            &json!({"channel": channel, "events": ["{\"ok\":false}"]}),
            &[("x-api-key", api.api_key.as_str())],
            200,
        )
        .await;

        let logged = delivered(&router, &api.api_id).await;
        for (execution, request_id, expected, expected_out_events) in [
            (
                "a publish whose every event the namespace accepted",
                &accepted,
                row.accepted_execution_logged,
                1u16,
            ),
            (
                "a publish whose namespace refused an event",
                &failed,
                row.failed_execution_logged,
                0u16,
            ),
        ] {
            // Every line of one call NAMES that call's request first, which is how a client
            // holding the id its answer carried reaches what was logged about it.
            let stamped: Vec<&String> = logged
                .iter()
                .filter(|line| line.starts_with(&format!("{request_id} ")))
                .collect();
            assert_eq!(
                !stamped.is_empty(),
                expected,
                "case ({case:?}, {execution:?}): expected the execution to be \
                 logged={expected}, got {} line(s) in all: {logged:?}",
                logged.len()
            );
            if !expected {
                continue;
            }
            // A logged execution reads as the line that began it and the line that ended it,
            // each naming the operation the call made and the channel it made it on.
            let texts: Vec<&str> = stamped
                .iter()
                .filter_map(|line| line.split_once(' ').map(|(_request, text)| text))
                .collect();
            for stage in ["Begin Execution", "End Execution"] {
                let expected_text = format!("{stage} - Operation: Publish - Channel {channel}");
                assert!(
                    texts.contains(&expected_text.as_str()),
                    "case ({case:?}, {execution:?}): expected a line reading {expected_text:?}, \
                     got {texts:?}"
                );
            }
            // And ONE summary of the request as a whole, naming the API, the channel and what
            // the call was answered with.
            let summaries: Vec<&&str> = texts
                .iter()
                .filter(|text| text.starts_with(REQUEST_SUMMARY))
                .collect();
            assert_eq!(
                summaries.len(),
                1,
                "case ({case:?}, {execution:?}): expected one summary of the request, got \
                 {texts:?}"
            );
            let summary: Value = summaries
                .first()
                .and_then(|text| text.strip_prefix(REQUEST_SUMMARY))
                .and_then(|document| serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!("case ({case:?}, {execution:?}): expected a summary, got {texts:?}")
                });
            assert_eq!(
                (
                    summary["requestId"].as_str(),
                    summary["apiId"].as_str(),
                    summary["channel"].as_str(),
                    summary["statusCode"].as_u64(),
                    summary["inEvents"].as_u64(),
                    summary["outEvents"].as_u64(),
                ),
                (
                    Some(request_id.as_str()),
                    Some(api.api_id.as_str()),
                    Some(channel),
                    Some(200),
                    Some(1),
                    Some(u64::from(expected_out_events)),
                ),
                "case ({case:?}, {execution:?}): expected the summary of this request, got \
                 {summary}"
            );

            // And ONE summary of the handler the namespace ran, whose own `logType` NAMES that
            // handler, beside what it did with the events and what it refused any of them with.
            let handlers: Vec<&&str> = texts
                .iter()
                .filter(|text| text.starts_with(HANDLER_SUMMARY))
                .collect();
            assert_eq!(
                handlers.len(),
                1,
                "case ({case:?}, {execution:?}): expected one summary of the handler, got \
                 {texts:?}"
            );
            let handler: Value = handlers
                .first()
                .and_then(|text| text.strip_prefix(HANDLER_SUMMARY))
                .and_then(|document| serde_json::from_str(document).ok())
                .unwrap_or_else(|| {
                    panic!(
                        "case ({case:?}, {execution:?}): expected a handler summary, got {texts:?}"
                    )
                });
            assert_eq!(
                (
                    handler["logType"].as_str(),
                    handler["channel"].as_str(),
                    handler["inEvents"].as_u64(),
                    handler["outEvents"].as_u64(),
                    handler["errors"].as_array().map(Vec::len),
                ),
                (
                    Some(PUBLISH_HANDLER_LOG_TYPE),
                    Some(channel),
                    Some(1),
                    Some(u64::from(expected_out_events)),
                    Some(1 - usize::from(expected_out_events)),
                ),
                "case ({case:?}, {execution:?}): expected the summary of the handler, got \
                 {handler}"
            );
        }
    }
}

/// Every line the API's own log group holds, as CloudWatch Logs' own reader reports them —
/// and nothing at all when the account holds no such group, which is what "nothing was
/// delivered and nothing was created" looks like.
async fn delivered(router: &MultiServiceRouter, api_id: &str) -> Vec<String> {
    let group = format!("/aws/appsync/apis/{api_id}");
    let (status, answered) = logs(
        router,
        "FilterLogEvents",
        json!({"logGroupName": group, "limit": 1_000}),
    )
    .await;
    if status != 200 {
        assert_eq!(
            answered["__type"]
                .as_str()
                .unwrap_or_default()
                .rsplit('#')
                .next(),
            Some("ResourceNotFoundException"),
            "reading the API's log group must either answer its events or report that \
             CloudWatch Logs holds no such group, got {status} and {answered}"
        );
        return Vec::new();
    }
    answered["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}
