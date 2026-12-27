// SPDX-License-Identifier: CC0-1.0

//! What a `CreateStage` carrying an access-log destination this service delivers nothing to
//! LEAVES BEHIND: nothing at all, so the api's stages are the ones its accepted creates minted.
//!
//! The rule under test, one level above the recorded case:
//!
//! > A stage of this service writes its access logs into a CloudWatch Logs LOG GROUP — "The ARN
//! > of the CloudWatch Logs log group to receive access logs"
//! > (`smithy_query(query="doc", shape="AccessLogSettings", member="DestinationArn")`) — so a
//! > `DestinationArn` whose ARN names any other resource names no destination a record could be
//! > written into: `CreateStage` answers HTTP 400 `BadRequestException` stating what a
//! > destination may be written as and naming the resource the ARN named, and MINTS NO STAGE.
//! > The refusal is therefore visible on the read side as well: the refused name resolves to no
//! > stage, and the api's stage collection holds exactly the stages its accepted creates minted,
//! > in their own order, with the settings those creates carried.
//!
//! The rows differ along what the rule generalises over: the KIND of resource the destination
//! names (a Kinesis Data Firehose delivery stream — the destination kind the REST plane's own
//! member documents — a resource of a service that holds no log groups, and another resource of
//! the service that owns log groups), the account and Region fields of the ARN, and the form of
//! the resource the ARN names (a `type/name` one, a bare name, a `type:name` one).
//!
//! One service: whether a destination is a log group ARN at all is read off the REQUEST, so the
//! refusal lands before anything else is resolved. The suite about a destination whose group
//! CloudWatch Logs does not hold — the question only that service can answer — is
//! [`crate::stage_access_log_destination_admission`], which is also where the sentence these
//! rows assert is stated ([`no_log_group`]).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{call, emulator, error_code};
use crate::stage_access_log_destination_admission::no_log_group;

/// The error code `CreateStage` declares for a request it will not serve
/// (`smithy_query(query="operation", operation="CreateStage")`).
const BAD_REQUEST: &str = "BadRequestException";

/// A format that identifies the request, so every row below is about the DESTINATION alone.
const FORMAT: &str = r#"{"rid":"$context.requestId"}"#;

/// The stage the api's one accepted create mints, which every refused create leaves in place.
const ACCEPTED_STAGE: &str = "live";

/// The route the accepted stage carries settings for, so the stage the reads below find is one
/// carrying a route's own settings rather than a bare record.
const ROUTE_KEY: &str = "GET /items";

/// The throttles the accepted stage carries for that route.
const BURST_LIMIT: i64 = 10;
const RATE_LIMIT: f64 = 5.0;

/// The message a refusal carries.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `stageName` of every stage the api holds, in the order the collection reports them.
async fn listed_stages(emulator: &MultiServiceRouter, api_id: &str, case: &str) -> Vec<String> {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetStages must answer 200, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|stage| {
                    stage
                        .get("stageName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One row: the case, the destination the create carries and the resource its refusal names.
struct Row {
    case: &'static str,
    destination: String,
    named: &'static str,
}

fn rows() -> Vec<Row> {
    let account = engine::emulator_account_id();
    vec![
        Row {
            case: "a delivery stream, the destination kind the REST plane's member documents",
            destination: format!(
                "arn:aws:firehose:us-west-2:{account}:deliverystream/amazon-apigateway-access"
            ),
            named: "deliverystream/amazon-apigateway-access",
        },
        Row {
            case: "a bucket of a service that holds no log groups at all",
            destination: "arn:aws:s3:::apigwv2-access-logs".to_string(),
            named: "apigwv2-access-logs",
        },
        Row {
            case: "another resource of the service that owns log groups",
            destination: format!("arn:aws:logs:eu-west-1:{account}:destination:central"),
            named: "destination:central",
        },
    ]
}

/// A refused destination mints no stage, so the api keeps exactly the stages its accepted
/// creates minted — the refused name resolves to nothing and the collection grows by nothing.
#[tokio::test]
async fn a_refused_access_log_destination_mints_no_stage() {
    let router = emulator();
    let (status, api) = call(
        &router,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "access-log-destination", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(status, 201, "CreateApi must answer 201, got {status} {api}");
    let api_id = api
        .get("apiId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    // The route the accepted stage carries settings for: settings are keyed by a route key of
    // THIS api, so the api has to hold the route before a stage can be throttled on it.
    let (status, route) = call(
        &router,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({ "routeKey": ROUTE_KEY })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateRoute must answer 201, got {status} {route}"
    );

    // The stage an ACCEPTED create mints, which every refusal below has to leave as the api's
    // one stage: it carries the settings of the route the api serves, so a read that resolved
    // some other stage would report different ones.
    let accepted_settings = json!({
        "stageName": ACCEPTED_STAGE,
        "routeSettings": {
            ROUTE_KEY: {
                "throttlingBurstLimit": BURST_LIMIT,
                "throttlingRateLimit": RATE_LIMIT,
            },
        },
    });
    let (status, created) = call(
        &router,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(accepted_settings),
    )
    .await;
    assert_eq!(
        status, 201,
        "the accepted stage must be created, got {status} {created}"
    );

    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            destination,
            named,
        } = row;
        let refused_stage = format!("refused-{index}");
        let (status, body) = call(
            &router,
            "POST",
            &format!("/v2/apis/{api_id}/stages"),
            Some(json!({
                "stageName": refused_stage,
                "accessLogSettings": { "destinationArn": destination, "format": FORMAT },
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            BAD_REQUEST,
            "case {case:?}: expected {BAD_REQUEST}, got {body}"
        );
        let expected = no_log_group(named);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body}"
        );

        // Nothing was minted: the refused name resolves to no stage at all …
        let (status, read) = call(
            &router,
            "GET",
            &format!("/v2/apis/{api_id}/stages/{refused_stage}"),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create mints no stage to read, got {status} {read}"
        );
        // … and the collection still holds the accepted stage, and only it.
        let listed = listed_stages(&router, &api_id, case).await;
        assert_eq!(
            listed,
            vec![ACCEPTED_STAGE.to_string()],
            "case {case:?}: expected the api to hold the accepted stage alone, got {listed:?}"
        );
    }

    // The stage the reads resolve is the accepted one, with the route settings its create
    // carried: an extra stage ahead of it would answer with different ones.
    let (status, stage) = call(
        &router,
        "GET",
        &format!("/v2/apis/{api_id}/stages/{ACCEPTED_STAGE}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the accepted stage must still be readable, got {status} {stage}"
    );
    let carried = stage
        .get("routeSettings")
        .and_then(|settings| settings.get(ROUTE_KEY))
        .cloned()
        .unwrap_or(Value::Null);
    let burst = carried.get("throttlingBurstLimit").and_then(Value::as_i64);
    let rate = carried.get("throttlingRateLimit").and_then(Value::as_f64);
    assert_eq!(
        (burst, rate),
        (Some(BURST_LIMIT), Some(RATE_LIMIT)),
        "expected the accepted stage to carry the route settings it was created with, got {stage}"
    );
}
