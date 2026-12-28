// SPDX-License-Identifier: CC0-1.0

//! Which of a gateway's targets a rule's route may carry a MODEL or a FALLBACK for.
//!
//! RULE: `model` and `fallback` on a route are "Supported only for inference targets", and
//! a fallback chain's own `targetName` "must be an inference target"
//! (`smithy_query(query="shape",shape="StaticRoute,TargetTrafficSplitEntry,FallbackTarget")`),
//! so a rule whose route carries either of them for a target of any other protocol type is
//! refused with the modelled `ValidationException` (HTTP 400) and nothing is stored. A
//! plain route — one carrying neither member — reaches a target of any protocol, which is
//! what a gateway routes.
//!
//! The table spans what the rule generalises over: the protocol type of the target routed
//! to (inference, HTTP, MCP, and a name the gateway holds no target for at all), which of
//! the two members the route carries, whether the offending target is the route's own or
//! one of its fallback chain, and which route shape carries it — a static route and a
//! weighted route's leg, one level deeper. Both operations that write a rule's actions
//! are driven, so neither can store a route the other refuses.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// The role a gateway names. `roleArn` is `@required` and is not what this rule reads.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The endpoint an HTTP passthrough target forwards to, satisfying
/// `PassthroughTargetConfiguration$endpoint`'s own pattern.
const PASSTHROUGH_ENDPOINT: &str = "https://passthrough.example.com/probe";

/// The endpoint an MCP server target serves its tools at.
const MCP_ENDPOINT: &str = "https://tools.example.com/mcp";

/// The `connectorId` of the built-in connector an inference target routes through, the one
/// `InferenceConnectorTargetConfiguration` documents as an example
/// (`smithy_query(query="shape",shape="InferenceConnectorTargetConfiguration")`).
const BEDROCK_CONNECTOR: &str = "bedrock-mantle";

/// A model id a route may ask the gateway to send, satisfying `ConcreteModelId`'s pattern.
const MODEL_ID: &str = "amazon.nova-micro-v1:0";

/// How long a row waits for a condition the clock owes, and how long it pauses between two
/// looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(25);

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create a gateway and read it until it reports `READY`: a rule write and a target write
/// are both refused until the gateway is routable, so the suite waits for that condition.
async fn ready_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    let id = text(&created, "gatewayId");
    let started = Instant::now();
    loop {
        let (_, read) = send(router, "GET", &format!("/gateways/{id}/"), None).await;
        if text(&read, "status") == "READY" {
            return id;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "setup {name:?}: expected the gateway's clock-owed transition to READY, last read \
             {read}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Create one target of `configuration` on the gateway, named `name`.
async fn given_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    configuration: Value,
) {
    let (status, created) = send(
        router,
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        Some(&json!({"name": name, "targetConfiguration": configuration})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {status} ({created})"
    );
}

/// The name each target of the gateway is created under, one per protocol type.
const INFERENCE_TARGET: &str = "modelroute";
const HTTP_TARGET: &str = "routedest";
const MCP_TARGET: &str = "toolserver";

/// A name the gateway holds no target for at all.
const UNKNOWN_TARGET: &str = "nosuchtarget";

/// One gateway with a target of every protocol type on it.
async fn gateway_with_targets(router: &MultiServiceRouter, name: &str) -> String {
    let gateway_id = ready_gateway(router, name).await;
    given_target(
        router,
        &gateway_id,
        INFERENCE_TARGET,
        json!({"inference": {"connector": {"source": {"connectorId": BEDROCK_CONNECTOR}}}}),
    )
    .await;
    given_target(
        router,
        &gateway_id,
        HTTP_TARGET,
        json!({"http": {"passthrough": {
            "endpoint": PASSTHROUGH_ENDPOINT,
            "protocolType": "CUSTOM",
        }}}),
    )
    .await;
    given_target(
        router,
        &gateway_id,
        MCP_TARGET,
        json!({"mcp": {"mcpServer": {"endpoint": MCP_ENDPOINT}}}),
    )
    .await;
    gateway_id
}

/// The sentence a route carrying a model or a fallback for a target of `protocol_type`
/// earns. The text around the two values is fixed.
fn inference_only(target_name: &str, protocol_type: &str) -> String {
    format!(
        "routeToTarget model and fallback are only supported for inference targets, but \
         target '{target_name}' has protocol type '{protocol_type}'"
    )
}

/// A fallback chain of one target, by name.
fn fallback_to(target_name: &str) -> Value {
    json!({"targetFallback": [{"targetName": target_name}]})
}

/// One row of the table: a route to `target_name` carrying `model` and `fallback`, and the
/// refusal it earns (`None` where the rule is admitted).
struct Row {
    case: &'static str,
    target_name: &'static str,
    model: bool,
    fallback: Option<Value>,
    refusal: Option<String>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain route to an HTTP target, carrying neither member",
            target_name: HTTP_TARGET,
            model: false,
            fallback: None,
            refusal: None,
        },
        Row {
            case: "a plain route to an MCP target",
            target_name: MCP_TARGET,
            model: false,
            fallback: None,
            refusal: None,
        },
        Row {
            case: "a model sent to an inference target",
            target_name: INFERENCE_TARGET,
            model: true,
            fallback: None,
            refusal: None,
        },
        Row {
            case: "a fallback on a route to an inference target",
            target_name: INFERENCE_TARGET,
            model: false,
            fallback: Some(fallback_to(INFERENCE_TARGET)),
            refusal: None,
        },
        Row {
            case: "both members on a route to an inference target",
            target_name: INFERENCE_TARGET,
            model: true,
            fallback: Some(fallback_to(INFERENCE_TARGET)),
            refusal: None,
        },
        Row {
            case: "a model sent to an HTTP target",
            target_name: HTTP_TARGET,
            model: true,
            fallback: None,
            refusal: Some(inference_only(HTTP_TARGET, "HTTP")),
        },
        Row {
            case: "a fallback on a route to an HTTP target",
            target_name: HTTP_TARGET,
            model: false,
            fallback: Some(fallback_to(INFERENCE_TARGET)),
            refusal: Some(inference_only(HTTP_TARGET, "HTTP")),
        },
        Row {
            case: "a model sent to an MCP target",
            target_name: MCP_TARGET,
            model: true,
            fallback: None,
            refusal: Some(inference_only(MCP_TARGET, "MCP")),
        },
        Row {
            case: "a fallback whose chain falls back to an HTTP target",
            target_name: INFERENCE_TARGET,
            model: false,
            fallback: Some(fallback_to(HTTP_TARGET)),
            refusal: Some(inference_only(HTTP_TARGET, "HTTP")),
        },
        Row {
            case: "a fallback whose chain falls back to an MCP target",
            target_name: INFERENCE_TARGET,
            model: true,
            fallback: Some(fallback_to(MCP_TARGET)),
            refusal: Some(inference_only(MCP_TARGET, "MCP")),
        },
        Row {
            case: "a model sent to a name the gateway holds no target for",
            target_name: UNKNOWN_TARGET,
            model: true,
            fallback: Some(fallback_to(UNKNOWN_TARGET)),
            refusal: None,
        },
    ]
}

impl Row {
    /// This row as a STATIC route's action.
    fn static_route(&self) -> Value {
        let mut route = json!({"targetName": self.target_name});
        if self.model {
            route["model"] = json!(MODEL_ID);
        }
        if let Some(fallback) = &self.fallback {
            route["fallback"] = fallback.clone();
        }
        json!({"routeToTarget": {"staticRoute": route}})
    }

    /// This row as one leg of a WEIGHTED route — the same two members one level deeper.
    /// `TargetTrafficSplitEntries` is `@length(2, 2)`, so the other leg is a plain route to
    /// an inference target, which carries neither member and is admitted on its own.
    fn weighted_route(&self) -> Value {
        let mut leg = json!({
            "name": "primary",
            "weight": 50,
            "targetName": self.target_name,
        });
        if self.model {
            leg["model"] = json!(MODEL_ID);
        }
        if let Some(fallback) = &self.fallback {
            leg["fallback"] = fallback.clone();
        }
        json!({"routeToTarget": {"weightedRoute": {"trafficSplit": [
            leg,
            {"name": "secondary", "weight": 50, "targetName": INFERENCE_TARGET},
        ]}}})
    }
}

/// RULE, on the CREATE path: a rule whose route carries a model or a fallback is stored
/// only when every target that route sends the request to is an inference target.
#[tokio::test]
async fn a_created_rules_model_and_fallback_reach_inference_targets_only() {
    let router = router();
    let gateway_id = gateway_with_targets(&router, "inferenceroutegw").await;

    for (index, row) in rows().into_iter().enumerate() {
        for (shape, action) in [
            ("a static route", row.static_route()),
            ("a weighted route", row.weighted_route()),
        ] {
            let priority = (index + 1) * 10 + usize::from(shape == "a weighted route");
            let body = json!({"priority": priority, "actions": [action]});
            let (status, answered) = send(
                &router,
                "POST",
                &format!("/gateways/{gateway_id}/rules"),
                Some(&body),
            )
            .await;
            match &row.refusal {
                None => assert_eq!(
                    status, 202,
                    "case {:?} ({shape}): expected the rule to be created, got {status} \
                     ({answered})",
                    row.case
                ),
                Some(sentence) => assert_eq!(
                    (status, error_code(&answered).as_str(), text(&answered, "message")),
                    (400, "ValidationException", sentence.clone()),
                    "case {:?} ({shape}): expected the modelled 400 naming the target and its \
                     protocol type, got {status} ({answered})",
                    row.case
                ),
            }
        }
    }
}

/// RULE again, on the UPDATE path: the same actions are judged the same way, so an update
/// cannot leave a rule carrying a route a create of those actions would have been refused.
#[tokio::test]
async fn an_updated_rules_model_and_fallback_reach_inference_targets_only() {
    let router = router();
    let gateway_id = gateway_with_targets(&router, "inferencerouteupdgw").await;

    // One rule per row, created as a PLAIN route to the inference target — admitted by the
    // rule under test — and then reconfigured with the row's own actions. Every rule is
    // created FIRST and settled afterwards: the transitions are the clock's and run
    // together, so the suite waits for the one condition rather than for each rule in turn.
    let table = rows();
    let mut rules: Vec<String> = Vec::with_capacity(table.len());
    for (index, row) in table.iter().enumerate() {
        let created_body = json!({
            "priority": (index + 1) * 10,
            "actions": [{"routeToTarget": {"staticRoute": {"targetName": INFERENCE_TARGET}}}],
        });
        let (status, created) = send(
            &router,
            "POST",
            &format!("/gateways/{gateway_id}/rules"),
            Some(&created_body),
        )
        .await;
        assert_eq!(
            status, 202,
            "setup {:?}: expected HTTP 202 from CreateGatewayRule, got {status} ({created})",
            row.case
        );
        rules.push(text(&created, "ruleId"));
    }

    for (row, rule_id) in table.iter().zip(&rules) {
        // A rule takes its next write only once the clock has settled the last one.
        let started = Instant::now();
        loop {
            let (_, read) = send(
                &router,
                "GET",
                &format!("/gateways/{gateway_id}/rules/{rule_id}"),
                None,
            )
            .await;
            if text(&read, "status") == "ACTIVE" {
                break;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup {:?}: expected the rule's clock-owed transition to ACTIVE, last read \
                 {read}",
                row.case
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }

        let update = json!({"actions": [row.static_route()]});
        let (status, answered) = send(
            &router,
            "PATCH",
            &format!("/gateways/{gateway_id}/rules/{rule_id}"),
            Some(&update),
        )
        .await;
        match &row.refusal {
            None => assert_eq!(
                status, 202,
                "case {:?} (the update path): expected the change to be served, got {status} \
                 ({answered})",
                row.case
            ),
            Some(sentence) => assert_eq!(
                (status, error_code(&answered).as_str(), text(&answered, "message")),
                (400, "ValidationException", sentence.clone()),
                "case {:?} (the update path): expected the modelled 400 naming the target and \
                 its protocol type, got {status} ({answered})",
                row.case
            ),
        }
    }
}
