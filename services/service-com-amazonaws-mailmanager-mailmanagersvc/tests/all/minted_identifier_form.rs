// SPDX-License-Identifier: CC0-1.0

//! The FORM of the identifiers this service mints, end to end over the wire.
//!
//! RULE: an identifier Mail Manager mints for a resource carries that resource KIND's own type
//! prefix — fixed text decided by the kind — followed by a freshly generated body of lower-case
//! alphanumerics, and the value the create hands back is the value that kind's own read resolves.
//! A client that routes, logs or validates these ids by their prefix can then tell a rule set from
//! a traffic policy from an ingress endpoint, and an id minted here is one every reader takes back.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it pins
//! is the emulator's HTTP behaviour, not an internal helper.
//!
//! The table spans the three kinds the rule covers and several resources of each, so the id of the
//! first resource of a kind and of a later one are both read, and no two ids collide.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for; the ARNs the service returns must carry it.
const REGION: &str = "us-west-2";

/// The type prefix each resource kind's identifier carries, written here as the recorded form
/// rather than read off the service: `rs-` for a rule set, `tp-` for a traffic policy and `inp-`
/// for an ingress endpoint (behavioral corpus `simparity-behavioral-aws-v1`, whose Mail Manager
/// checks take the ids back as `rs-[a-z0-9]+`, `tp-[a-z0-9]{1,97}` and `inp-[0-9a-z]+`).
const RULE_SET_PREFIX: &str = "rs-";
/// See [`RULE_SET_PREFIX`].
const TRAFFIC_POLICY_PREFIX: &str = "tp-";
/// See [`RULE_SET_PREFIX`].
const INGRESS_POINT_PREFIX: &str = "inp-";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is not
        // this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer its parsed body; the call must be served.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let out: Value = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must answer 200, got {status} {out:?}"
        );
        out
    }

    /// The string member `member` of the body `operation` answered.
    async fn minted(&self, case: &str, operation: &str, body: Value, member: &str) -> String {
        let out = self.served(case, operation, body).await;
        out.get(member)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: {operation} answered no {member}: {out:?}"))
            .to_string()
    }
}

/// Whether `id` is `prefix` followed by a non-empty body of lower-case alphanumerics, inside the
/// 1..100 length every one of these identifier shapes is modelled with
/// (`smithy_query(query="shape",shape="RuleSetId,TrafficPolicyId,IngressPointId")`).
fn is_prefixed_id(id: &str, prefix: &str) -> bool {
    let Some(body) = id.strip_prefix(prefix) else {
        return false;
    };
    !body.is_empty()
        && body
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        && (1..=100).contains(&id.len())
}

/// RULE: each of the three kinds mints its own prefixed id, no two resources share one, and the id
/// handed back is the one that kind's own read resolves.
#[tokio::test]
async fn a_minted_identifier_carries_its_kinds_prefix_and_resolves() {
    let harness = Harness::new();
    let mut minted: BTreeSet<String> = BTreeSet::new();

    // Several resources of each kind, so the rule is read on the first resource of a kind and on
    // later ones: every kind counts its own sequence, and the prefix is the kind's whatever the
    // sequence is.
    for round in 1..=3 {
        let case = format!("round {round}");

        let rule_set = harness
            .minted(
                &case,
                "CreateRuleSet",
                json!({ "RuleSetName": format!("rules-{round}"), "Rules": [] }),
                "RuleSetId",
            )
            .await;
        let traffic_policy = harness
            .minted(
                &case,
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": format!("policy-{round}"),
                    "PolicyStatements": [],
                    "DefaultAction": "DENY",
                }),
                "TrafficPolicyId",
            )
            .await;
        let ingress_point = harness
            .minted(
                &case,
                "CreateIngressPoint",
                json!({
                    "IngressPointName": format!("endpoint-{round}"),
                    "Type": "OPEN",
                    "RuleSetId": rule_set,
                    "TrafficPolicyId": traffic_policy,
                }),
                "IngressPointId",
            )
            .await;

        let rows: [(&str, &str, &str, &str); 3] = [
            ("rule set", RULE_SET_PREFIX, &rule_set, "RuleSetId"),
            (
                "traffic policy",
                TRAFFIC_POLICY_PREFIX,
                &traffic_policy,
                "TrafficPolicyId",
            ),
            (
                "ingress endpoint",
                INGRESS_POINT_PREFIX,
                &ingress_point,
                "IngressPointId",
            ),
        ];
        for (kind, prefix, id, member) in rows {
            let row = format!("{case}: {kind}");
            assert!(
                is_prefixed_id(id, prefix),
                "case {row:?}: expected {prefix}<lower-case alphanumerics>, got {id:?}"
            );
            assert!(
                minted.insert(id.to_string()),
                "case {row:?}: {id:?} was already minted for another resource"
            );
            // The id is the one that kind's own read resolves: a value no reader takes back would
            // be no identifier at all.
            let read = harness
                .served(
                    &row,
                    &format!("Get{}", member.trim_end_matches("Id")),
                    json!({ member: id }),
                )
                .await;
            assert_eq!(
                read.get(member).and_then(Value::as_str),
                Some(id),
                "case {row:?}: the read must report the id it was asked for, got {read:?}"
            );
        }
    }
}

/// RULE: the prefix tells the kinds APART — an id minted for one kind names no resource of
/// another, so a read of the wrong kind resolves nothing.
#[tokio::test]
async fn an_identifier_of_one_kind_names_no_resource_of_another() {
    let harness = Harness::new();
    let rule_set = harness
        .minted(
            "cross-kind",
            "CreateRuleSet",
            json!({ "RuleSetName": "rules-cross-kind", "Rules": [] }),
            "RuleSetId",
        )
        .await;
    let traffic_policy = harness
        .minted(
            "cross-kind",
            "CreateTrafficPolicy",
            json!({
                "TrafficPolicyName": "policy-cross-kind",
                "PolicyStatements": [],
                "DefaultAction": "ALLOW",
            }),
            "TrafficPolicyId",
        )
        .await;

    // Rows: each kind's read, handed the OTHER kind's id.
    let rows: [(&str, &str, &str); 2] = [
        ("a rule set read handed a traffic policy id", "GetRuleSet", "RuleSetId"),
        (
            "a traffic policy read handed a rule set id",
            "GetTrafficPolicy",
            "TrafficPolicyId",
        ),
    ];
    let foreign = [traffic_policy.as_str(), rule_set.as_str()];
    for ((case, operation, member), id) in rows.into_iter().zip(foreign) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&json!({ member: id })).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");
        let response = harness.router.dispatch(request).await;
        let status = response.status().as_u16();
        assert_ne!(
            status, 200,
            "case {case:?}: {operation} must not resolve {id:?}"
        );
    }
}
