// SPDX-License-Identifier: CC0-1.0

//! A spent `clientToken` is spent on the PARAMETERS it was sent with.
//!
//! Every `@idempotencyToken` of this service is documented "If you retry a request with the
//! same client token and the same parameters, the service returns the result of the
//! original successful request", so the replay is conditioned on the parameters: a call
//! reusing a token already spent, with ANY member of the request changed, is not that retry
//! and is refused with the modelled `ValidationException` (HTTP 400), leaving the resource
//! the token minted exactly as it stood.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a restJson1
//! request — so what is asserted is what a client sees, not what a handler returns.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The sentence a reused `clientToken` carrying a different request is refused with: fixed
/// text for this error class, interpolating neither the token nor any member of the
/// request, so it is asserted as the literal it is.
const REUSED_TOKEN_MESSAGE: &str = "The clientToken was already used for a different \
     request. Use a new clientToken for a new request, or resend the original request \
     unchanged.";

/// What a caller sees: the HTTP facts it branches on plus the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The restJson1 error code (`x-amzn-errortype`), absent on success.
    error_code: Option<String>,
    json: serde_json::Value,
}

impl Reply {
    fn string_at(&self, member: &str) -> String {
        self.json[member]
            .as_str()
            .unwrap_or_else(|| panic!("{member} is required, got {:?}", self.json))
            .to_string()
    }

    /// Assert this reply is the modelled refusal of a reused token, under `case`.
    fn assert_reused_token_refusal(&self, case: &str) {
        assert_eq!(
            self.status, 400,
            "case {case}: expected HTTP 400, got {} {:?}",
            self.status, self.json
        );
        assert_eq!(
            self.error_code.as_deref().map(error_code),
            Some("ValidationException"),
            "case {case}: expected the ValidationException error code, got {:?}",
            self.error_code
        );
        assert_eq!(
            self.json["message"].as_str(),
            Some(REUSED_TOKEN_MESSAGE),
            "case {case}: expected the fixed refusal sentence, got {:?}",
            self.json["message"]
        );
    }
}

/// The error code out of an `x-amzn-errortype` header, which may carry a shape ID or a URL
/// beside the code.
fn error_code(header: &str) -> &str {
    header
        .split(':')
        .next()
        .unwrap_or(header)
        .rsplit('/')
        .next()
        .unwrap_or(header)
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// How many rules the store holds, read off the shared engine.
    fn rules_len(&self) -> usize {
        service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::state::service_state(
            &*self.engine,
        )
        .expect("the service state is reachable from the shared engine")
        .lock()
        .rules
        .len()
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            // The credential scope is what routes the request to this service and names
            // the region its ARNs carry.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply {
            status,
            error_code,
            json,
        }
    }

    async fn create_rule(&self, body: serde_json::Value) -> Reply {
        self.call("POST", "/rules", Some(body)).await
    }

    /// Read one rule back by the ARN the model documents its identifier to be.
    async fn get_rule(&self, rule_arn: &str) -> Reply {
        // `ruleIdentifier` is a NON-greedy `@httpLabel`, so an ARN reaches the server
        // percent-encoded, exactly as an AWS SDK sends it.
        self.call("GET", &format!("/rules/{}", label(rule_arn)), None)
            .await
    }
}

/// An identifier as a non-greedy `@httpLabel` carries it.
fn label(identifier: &str) -> String {
    identifier.replace('/', "%2F")
}

/// One `CreateRule` request, in the members a token is spent on.
#[derive(Debug, Clone)]
struct RuleBody {
    rule_name: &'static str,
    /// `RuleType` — `CONFIGURATION` or `INSPECTION`.
    rule_type: &'static str,
    description: Option<&'static str>,
    is_published: bool,
    /// The `DefaultAction` the `configuration` document carries.
    default_action: &'static str,
    tags: &'static [(&'static str, &'static str)],
}

impl RuleBody {
    /// The request every row below varies ONE member of.
    fn baseline() -> Self {
        Self {
            rule_name: "token-reuse-rule",
            rule_type: "CONFIGURATION",
            description: Some("the original request"),
            is_published: true,
            default_action: "Allow",
            tags: &[("owner", "net"), ("tier", "gold")],
        }
    }

    fn json(&self, token: &str) -> serde_json::Value {
        let mut body = serde_json::json!({
            "ruleName": self.rule_name,
            // `RuleFirewallType` models exactly one value, WAF.
            "firewallType": "WAF",
            "ruleType": self.rule_type,
            "isPublished": self.is_published,
            "configuration": {"DefaultAction": {self.default_action: {}}},
            "clientToken": token,
        });
        if let Some(description) = self.description {
            body["ruleDescription"] = serde_json::json!(description);
        }
        if !self.tags.is_empty() {
            body["tags"] = serde_json::json!(
                self.tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), serde_json::json!(value)))
                    .collect::<serde_json::Map<String, serde_json::Value>>()
            );
        }
        body
    }
}

/// RULE: a `CreateRule` reusing a `clientToken` already spent, with any member of the
/// request changed, is refused with the modelled `ValidationException` and mints nothing —
/// the rule the token did mint keeps the configuration and the version it was created at.
#[tokio::test]
async fn a_reused_client_token_with_a_changed_member_is_refused() {
    // The rows differ along which member of the request changed: the document, a string,
    // an enum value, a boolean, an optional member dropped, and the tag map in each of the
    // ways it can differ. Each is ONE member away from the baseline.
    let rows: Vec<(&str, RuleBody)> = vec![
        (
            "a changed configuration, the recorded case",
            RuleBody {
                default_action: "Block",
                ..RuleBody::baseline()
            },
        ),
        (
            "a changed ruleName",
            RuleBody {
                rule_name: "token-reuse-rule-2",
                ..RuleBody::baseline()
            },
        ),
        (
            "a changed ruleType",
            RuleBody {
                rule_type: "INSPECTION",
                ..RuleBody::baseline()
            },
        ),
        (
            "a changed ruleDescription",
            RuleBody {
                description: Some("the second request"),
                ..RuleBody::baseline()
            },
        ),
        (
            "a dropped ruleDescription",
            RuleBody {
                description: None,
                ..RuleBody::baseline()
            },
        ),
        (
            "a changed isPublished",
            RuleBody {
                is_published: false,
                ..RuleBody::baseline()
            },
        ),
        (
            "a changed tag value",
            RuleBody {
                tags: &[("owner", "net"), ("tier", "silver")],
                ..RuleBody::baseline()
            },
        ),
        (
            "an added tag",
            RuleBody {
                tags: &[("owner", "net"), ("tier", "gold"), ("team", "payments")],
                ..RuleBody::baseline()
            },
        ),
        (
            "a dropped tag",
            RuleBody {
                tags: &[("owner", "net")],
                ..RuleBody::baseline()
            },
        ),
        (
            "no tags at all",
            RuleBody {
                tags: &[],
                ..RuleBody::baseline()
            },
        ),
    ];

    for (case, changed) in rows {
        let emulator = Emulator::new();
        let token = "one-token";
        let created = emulator.create_rule(RuleBody::baseline().json(token)).await;
        assert_eq!(
            created.status, 201,
            "case {case}: the first create must be accepted, got {} {:?}",
            created.status, created.json
        );
        let rule_arn = created.string_at("ruleArn");

        let refused = emulator.create_rule(changed.json(token)).await;
        refused.assert_reused_token_refusal(case);

        // Nothing was minted, and the rule the token DID mint is untouched.
        assert_eq!(
            emulator.rules_len(),
            1,
            "case {case}: a refused create must mint nothing, the store holds {} rules",
            emulator.rules_len()
        );
        let read = emulator.get_rule(&rule_arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: the original rule must still read back, got {} {:?}",
            read.status, read.json
        );
        for member in ["configuration", "ruleName", "ruleType", "status", "version"] {
            assert_eq!(
                read.json[member], created.json[member],
                "case {case}: {member} must be what the first create left, got {:?}",
                read.json[member]
            );
        }
    }
}

/// RULE: the replay itself is unchanged — a retry carrying the same token AND the same
/// parameters answers with the original call's result and mints nothing, while a FRESH
/// token carrying the changed request is accepted as a distinct rule.
#[tokio::test]
async fn an_unchanged_retry_replays_and_a_fresh_token_mints() {
    let emulator = Emulator::new();
    let baseline = RuleBody::baseline();
    let changed = RuleBody {
        default_action: "Block",
        ..RuleBody::baseline()
    };

    let created = emulator.create_rule(baseline.json("one-token")).await;
    assert_eq!(
        created.status, 201,
        "the first create must be accepted, got {} {:?}",
        created.status, created.json
    );

    // The rows differ along what the retry carries: the same request twice more, the
    // changed request under the same token, and the changed request under a fresh one.
    let replayed = emulator.create_rule(baseline.json("one-token")).await;
    assert_eq!(
        replayed.status, 201,
        "case an unchanged retry: expected 201, got {} {:?}",
        replayed.status, replayed.json
    );
    assert_eq!(
        replayed.json, created.json,
        "case an unchanged retry: expected the original rule replayed, got {:?}",
        replayed.json
    );

    let refused = emulator.create_rule(changed.json("one-token")).await;
    refused.assert_reused_token_refusal("the changed request under the spent token");

    let minted = emulator.create_rule(changed.json("another-token")).await;
    assert_eq!(
        minted.status, 201,
        "case a fresh token: expected 201, got {} {:?}",
        minted.status, minted.json
    );
    assert_ne!(
        minted.string_at("ruleId"),
        created.string_at("ruleId"),
        "case a fresh token: expected a distinct rule, got the first one again"
    );
    assert_eq!(
        minted.json["configuration"], changed.json("another-token")["configuration"],
        "case a fresh token: expected the submitted configuration, got {:?}",
        minted.json["configuration"]
    );
    assert_eq!(
        emulator.rules_len(),
        2,
        "the account must hold exactly the two ACCEPTED creates, it holds {}",
        emulator.rules_len()
    );
}

/// What one operation taking a `clientToken` is driven with: the request the token is spent
/// on and the same request with one member changed.
struct OperationCase {
    case: &'static str,
    method: &'static str,
    /// `{identifier}` stands for the rule the fixture created, as an `@httpLabel`.
    path: &'static str,
    success: u16,
    first: fn(&Fixture) -> serde_json::Value,
    changed: fn(&Fixture) -> serde_json::Value,
}

/// The rule every row below is driven against, and the token its create handed out.
struct Fixture {
    rule_arn: String,
    update_token: String,
    client_token: &'static str,
}

/// RULE: the comparison is the `@idempotencyToken`'s, not one operation's — EVERY operation
/// of this service that takes a `clientToken` replays only the request the token was spent
/// on and refuses a changed one.
#[tokio::test]
async fn every_operation_taking_a_client_token_compares_the_request() {
    // The rows span the operation classes that spend a token: a create whose parameters are
    // a list of references, a create whose parameters are a map, a snapshot whose only
    // parameters are the resource and its tags, and an update.
    let rows: Vec<OperationCase> = vec![
        OperationCase {
            case: "CreateTemplate with a changed templateDescription",
            method: "POST",
            path: "/templates",
            success: 201,
            first: |fixture| {
                serde_json::json!({
                    "templateName": "token-reuse-template",
                    "firewallType": "WAF",
                    "associatedRuleList": [{"ruleIdentifier": fixture.rule_arn}],
                    "clientToken": fixture.client_token,
                })
            },
            changed: |fixture| {
                serde_json::json!({
                    "templateName": "token-reuse-template",
                    "templateDescription": "changed after the token was spent",
                    "firewallType": "WAF",
                    "associatedRuleList": [{"ruleIdentifier": fixture.rule_arn}],
                    "clientToken": fixture.client_token,
                })
            },
        },
        OperationCase {
            case: "CreateScope with a changed scopeConfiguration",
            method: "POST",
            path: "/scopes",
            success: 201,
            first: |fixture| {
                serde_json::json!({
                    "scopeName": "token-reuse-scope",
                    "scopeConfiguration": {
                        "resourceScopes": {"AWS::EC2::EIP": {"includeAll": true}},
                    },
                    "clientToken": fixture.client_token,
                })
            },
            changed: |fixture| {
                serde_json::json!({
                    "scopeName": "token-reuse-scope",
                    "scopeConfiguration": {
                        "resourceScopes": {"AWS::EC2::EIP": {"includeAll": false}},
                    },
                    "clientToken": fixture.client_token,
                })
            },
        },
        OperationCase {
            case: "CreateRuleSnapshot with a changed tag map",
            method: "POST",
            path: "/rules/{identifier}/snapshots",
            success: 201,
            first: |fixture| {
                serde_json::json!({
                    "tags": {"owner": "net"},
                    "clientToken": fixture.client_token,
                })
            },
            changed: |fixture| {
                serde_json::json!({
                    "tags": {"owner": "security"},
                    "clientToken": fixture.client_token,
                })
            },
        },
        OperationCase {
            case: "UpdateRule with a changed configuration",
            method: "PATCH",
            path: "/rules/{identifier}",
            success: 200,
            first: |fixture| {
                serde_json::json!({
                    "updateToken": fixture.update_token,
                    "isPublished": true,
                    "configuration": {"DefaultAction": {"Allow": {}}},
                    "clientToken": fixture.client_token,
                })
            },
            changed: |fixture| {
                serde_json::json!({
                    "updateToken": fixture.update_token,
                    "isPublished": true,
                    "configuration": {"DefaultAction": {"Block": {}}},
                    "clientToken": fixture.client_token,
                })
            },
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let created = emulator
            .create_rule(RuleBody::baseline().json("the-rules-own-token"))
            .await;
        assert_eq!(
            created.status, 201,
            "case {}: the fixture rule must be created, got {} {:?}",
            row.case, created.status, created.json
        );
        let fixture = Fixture {
            rule_arn: created.string_at("ruleArn"),
            update_token: created.string_at("updateToken"),
            client_token: "one-token",
        };
        let path = row
            .path
            .replace("{identifier}", &label(&fixture.rule_arn));

        let first = emulator
            .call(row.method, &path, Some((row.first)(&fixture)))
            .await;
        assert_eq!(
            first.status, row.success,
            "case {}: the first call must be accepted, got {} {:?}",
            row.case, first.status, first.json
        );

        let refused = emulator
            .call(row.method, &path, Some((row.changed)(&fixture)))
            .await;
        refused.assert_reused_token_refusal(row.case);

        // The spent token still replays the request it WAS spent on, unchanged by the
        // refusal between the two.
        let replayed = emulator
            .call(row.method, &path, Some((row.first)(&fixture)))
            .await;
        assert_eq!(
            replayed.status, row.success,
            "case {}: the unchanged retry must be replayed, got {} {:?}",
            row.case, replayed.status, replayed.json
        );
        assert_eq!(
            replayed.json, first.json,
            "case {}: the replay must answer the first call's result, got {:?}",
            row.case, replayed.json
        );
    }
}
