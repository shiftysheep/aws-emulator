// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for which members `UpdateResolverRule` may change on a rule
//! of each `RuleType`.
//!
//! The rule these span: an update is judged member by member against what the
//! rule's TYPE lets an update change. A rule Resolver answers itself may not be
//! pointed at a Resolver endpoint — that member is fixed for such a rule, so the
//! request is refused under the service's update-immutability code, which is not
//! the create-time code for naming the same member on a create — while the
//! members such a rule simply does not hold (the addresses a forwarding rule
//! routes queries to) ask for no change it can carry, and the member it does let
//! an update change (its `Name`) is written.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`] and the endpoint fixture is the one in
//! [`super::resolver_rule_deletion`].

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, emulator, error_type, ok, string_member};
use super::resolver_rule_deletion::outbound_endpoint;

/// The WHOLE message Route 53 Resolver answers when an update asks to change a
/// member of a rule of a type Resolver answers itself that the rule's type fixed
/// at creation, as recorded on AWS: the bracketed service error code and a
/// sentence of entirely fixed text, with no trailing period and with nothing of
/// the request echoed into it — not even which of the members the request named.
const UPDATE_IMMUTABLE_MESSAGE: &str = "[RSLVR-00714] Cannot update ResolverEndpointId, \
                                        TargetIps, or NsName field of a SYSTEM type Resolver Rule";

/// The sentence a Resolver rule's `StatusMessage` states for the step an update
/// leaves it in, as [`super::resolver_rule_status_messages`] records it for the
/// whole rule lifecycle; it follows the trace clause of the call that reached
/// the step.
const UPDATED_SENTENCE: &str = "Successfully updated Resolver Rule.";

/// The service error code of the DIFFERENT, create-time fault: those members may
/// not be named at all when such a rule is created. A caller keyed on one code
/// must never see the other, so both appear here.
const CREATE_TIME_CODE: &str = "RSLVR-00707";

/// Create one Resolver rule and return the `ResolverRule` the create answered.
async fn create_rule(router: &MultiServiceRouter, body: Value) -> Value {
    ok(router, "CreateResolverRule", body)
        .await
        .get("ResolverRule")
        .expect("the create answers a ResolverRule")
        .clone()
}

/// Read one Resolver rule back and return the `ResolverRule`.
async fn read_rule(router: &MultiServiceRouter, id: &str) -> Value {
    ok(router, "GetResolverRule", json!({ "ResolverRuleId": id }))
        .await
        .get("ResolverRule")
        .expect("the read answers a ResolverRule")
        .clone()
}

/// Create one rule of a type Resolver answers itself and return its `Id`.
async fn system_rule(router: &MultiServiceRouter, creator: &str) -> String {
    let created = create_rule(
        router,
        json!({
            "CreatorRequestId": creator,
            "Name": creator,
            "RuleType": "SYSTEM",
            "DomainName": format!("{creator}.example.com"),
        }),
    )
    .await;
    string_member(&created, "Id")
}

/// An update that asks to point a rule of a type Resolver answers itself at a
/// Resolver endpoint is refused under the service's update-immutability code,
/// and the rule is left exactly as it was.
///
/// The rows span what the rule generalises over: the endpoint named on its own,
/// named beside the addresses a forwarding rule would route to, and named beside
/// the one member such a rule DOES let an update change — which a refused call
/// must not write either.
#[tokio::test]
async fn an_update_pointing_a_system_rule_at_an_endpoint_is_refused_under_the_update_code() {
    let router = emulator();
    let endpoint = outbound_endpoint(&router, "ep-immutable-system").await;

    let rows = [
        (
            "the endpoint to forward through, alone",
            json!({ "ResolverEndpointId": endpoint.clone() }),
        ),
        (
            "the endpoint beside the addresses to forward to",
            json!({
                "ResolverEndpointId": endpoint.clone(),
                "TargetIps": [{ "Ip": "192.0.2.11", "Port": 53 }],
            }),
        ),
        (
            "the endpoint beside a new name",
            json!({
                "Name": "renamed by a refused call",
                "ResolverEndpointId": endpoint.clone(),
            }),
        ),
        (
            "the endpoint beside a new name and several addresses",
            json!({
                "Name": "renamed by another refused call",
                "ResolverEndpointId": endpoint.clone(),
                "TargetIps": [{ "Ipv6": "2001:db8::10" }, { "Ipv6": "2001:db8::11" }],
            }),
        ),
    ];

    for (index, (case, config)) in rows.iter().enumerate() {
        // A fresh rule per row, so no row depends on the one before it.
        let id = system_rule(&router, &format!("immutable-{index}")).await;
        let before = read_rule(&router, &id).await;

        let (status, parsed) = call(
            &router,
            "UpdateResolverRule",
            json!({ "ResolverRuleId": id, "Config": config.clone() }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must answer HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException, got {parsed}"
        );
        let message = string_member(&parsed, "Message");
        assert_eq!(
            message, UPDATE_IMMUTABLE_MESSAGE,
            "case {case:?}: expected Message {UPDATE_IMMUTABLE_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(CREATE_TIME_CODE),
            "case {case:?}: the update fault must not carry the create-time code \
             {CREATE_TIME_CODE:?}, got {message:?}"
        );

        let after = read_rule(&router, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must write nothing, got {after} after {before}"
        );
    }
}

/// The addresses a forwarding rule routes queries to are a member a rule
/// Resolver answers itself does not hold, so an update naming them for such a
/// rule asks for no change it can carry: the call is SERVED, the rule keeps no
/// address list, and a later read reports it with none.
///
/// The rows span the address lists a request can name: one address, several, the
/// other address family, and a list carried beside the member such a rule does
/// let an update change — which is written while the addresses are not.
#[tokio::test]
async fn target_addresses_a_system_rule_cannot_hold_are_served_and_not_written() {
    let router = emulator();

    let rows = [
        (
            "one address",
            json!({ "TargetIps": [{ "Ip": "192.0.2.10", "Port": 53 }] }),
            None,
        ),
        (
            "three addresses of the other family",
            json!({
                "TargetIps": [
                    { "Ipv6": "2001:db8::20" },
                    { "Ipv6": "2001:db8::21", "Port": 5353 },
                    { "Ipv6": "2001:db8::22" },
                ],
            }),
            None,
        ),
        (
            "addresses beside a new name",
            json!({
                "Name": "renamed past the addresses",
                "TargetIps": [{ "Ip": "192.0.2.12" }],
            }),
            Some("renamed past the addresses"),
        ),
    ];

    for (index, (case, config, renamed)) in rows.iter().enumerate() {
        let id = system_rule(&router, &format!("served-targets-{index}")).await;
        let before = read_rule(&router, &id).await;

        let (status, parsed) = call(
            &router,
            "UpdateResolverRule",
            json!({ "ResolverRuleId": id, "Config": config.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must answer HTTP 200, got {status}: {parsed}"
        );
        let answered = parsed
            .get("ResolverRule")
            .unwrap_or_else(|| panic!("case {case:?}: expected a ResolverRule, got {parsed}"))
            .clone();
        for member in ["TargetIps", "ResolverEndpointId"] {
            assert!(
                answered.get(member).is_none_or(Value::is_null),
                "case {case:?}: {member} must stay absent on a SYSTEM rule, got {answered}"
            );
        }
        assert_eq!(
            string_member(&answered, "Name"),
            renamed.unwrap_or(&string_member(&before, "Name")).to_string(),
            "case {case:?}: expected the name the request named, got {answered}"
        );
        assert_eq!(
            string_member(&answered, "RuleType"),
            "SYSTEM",
            "case {case:?}: RuleType must keep its value, got {answered}"
        );
        // The new settings this call carried are in effect when it answers, as
        // far as the rule's type carries them at all, so the rule describes its
        // step by THIS update and no longer by its creation.
        let stated = string_member(&answered, "StatusMessage");
        assert!(
            stated.ends_with(UPDATED_SENTENCE),
            "case {case:?}: expected the updated step's sentence {UPDATED_SENTENCE:?}, got \
             {stated:?}"
        );
        assert!(
            !string_member(&before, "StatusMessage").ends_with(UPDATED_SENTENCE),
            "case {case:?}: the rule described its creation before the update, got {before}"
        );
        assert_eq!(
            read_rule(&router, &id).await,
            answered,
            "case {case:?}: the update must answer the rule a later read reports, got {answered}"
        );
    }
}

/// An update that names only a member the rule's type lets it change is SERVED,
/// whatever that type is: the rule is renamed, the answer is the rule a later
/// read reports, and the members the type fixes stay as they were.
///
/// The rows span the rule types a caller creates — one Resolver answers itself,
/// one that forwards queries on, one that delegates them — so the refusal above
/// is keyed on the member named and not on "a rule of this type was updated".
#[tokio::test]
async fn a_name_only_update_is_served_for_every_rule_type() {
    let router = emulator();
    let endpoint = outbound_endpoint(&router, "ep-name-only").await;

    let rows = vec![
        (
            "a rule Resolver answers itself",
            json!({
                "CreatorRequestId": "req-name-only-system",
                "Name": "name-only-system",
                "RuleType": "SYSTEM",
                "DomainName": "name-only-system.example.com",
            }),
        ),
        (
            "a rule that forwards queries on",
            json!({
                "CreatorRequestId": "req-name-only-forward",
                "Name": "name-only-forward",
                "RuleType": "FORWARD",
                "DomainName": "name-only-forward.example.com",
                "ResolverEndpointId": endpoint.clone(),
                "TargetIps": [{ "Ip": "192.0.2.20" }],
            }),
        ),
        (
            "a rule that delegates them",
            json!({
                "CreatorRequestId": "req-name-only-delegate",
                "Name": "name-only-delegate",
                "RuleType": "DELEGATE",
                "DomainName": "name-only-delegate.example.com",
                "DelegationRecord": "ns.name-only.example.com",
            }),
        ),
    ];

    for (case, body) in rows {
        let before = create_rule(&router, body).await;
        let id = string_member(&before, "Id");
        let renamed = format!("{} renamed", string_member(&before, "Name"));

        let (status, parsed) = call(
            &router,
            "UpdateResolverRule",
            json!({ "ResolverRuleId": id, "Config": { "Name": renamed } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a name-only update must answer HTTP 200, got {status}: {parsed}"
        );
        let answered = parsed
            .get("ResolverRule")
            .unwrap_or_else(|| panic!("case {case:?}: expected a ResolverRule, got {parsed}"))
            .clone();
        assert_eq!(
            string_member(&answered, "Name"),
            renamed,
            "case {case:?}: expected Name {renamed:?}, got {answered}"
        );
        assert_eq!(
            string_member(&answered, "RuleType"),
            string_member(&before, "RuleType"),
            "case {case:?}: RuleType must keep its value, got {answered}"
        );
        // The new name is in effect when the call answers, so the rule stands in
        // the settled step and is shared with nobody.
        assert_eq!(
            string_member(&answered, "Status"),
            "COMPLETE",
            "case {case:?}: an updated rule must report the settled status, got {answered}"
        );
        assert_eq!(
            string_member(&answered, "ShareStatus"),
            "NOT_SHARED",
            "case {case:?}: expected ShareStatus NOT_SHARED, got {answered}"
        );
        for member in [
            "Id",
            "Arn",
            "CreatorRequestId",
            "DomainName",
            "OwnerId",
            "ResolverEndpointId",
            "TargetIps",
        ] {
            assert_eq!(
                answered.get(member),
                before.get(member),
                "case {case:?}: {member} must keep its value, got {answered}"
            );
        }
        assert_eq!(
            read_rule(&router, &id).await,
            answered,
            "case {case:?}: the update must answer the rule a later read reports, got {answered}"
        );
    }
}

/// A rule Resolver answers itself reports the forwarding members as ABSENT,
/// before and after a rename: it forwards nothing, so there is no endpoint and
/// no address list to report.
#[tokio::test]
async fn a_renamed_system_rule_reports_no_forwarding_members() {
    let router = emulator();
    let created = create_rule(
        &router,
        json!({
            "CreatorRequestId": "req-system-absent-members",
            "Name": "system-absent-members",
            "RuleType": "SYSTEM",
            "DomainName": "absent.example.com",
        }),
    )
    .await;
    let id = string_member(&created, "Id");

    for (case, rule) in [
        ("as created", created.clone()),
        (
            "after a rename",
            ok(
                &router,
                "UpdateResolverRule",
                json!({ "ResolverRuleId": id, "Config": { "Name": "system renamed" } }),
            )
            .await
            .get("ResolverRule")
            .expect("the update answers a ResolverRule")
            .clone(),
        ),
    ] {
        for member in ["ResolverEndpointId", "TargetIps"] {
            assert!(
                rule.get(member).is_none_or(Value::is_null),
                "case {case:?}: {member} must be absent on a SYSTEM rule, got {rule}"
            );
        }
        assert_eq!(
            string_member(&rule, "RuleType"),
            "SYSTEM",
            "case {case:?}: expected RuleType SYSTEM, got {rule}"
        );
    }
}

/// The create-time fault keeps its OWN code: naming the forwarding members when
/// such a rule is CREATED is refused under the create-time code and never under
/// the update-immutability one, so the two faults stay distinguishable inside a
/// body they share the HTTP status and the exception shape name with.
#[tokio::test]
async fn the_create_time_fault_keeps_its_own_code() {
    let router = emulator();
    let endpoint = outbound_endpoint(&router, "ep-create-time-code").await;

    for (index, (case, extra)) in [
        (
            "the addresses to forward to",
            json!({ "TargetIps": [{ "Ip": "192.0.2.30" }] }),
        ),
        (
            "the endpoint to forward through",
            json!({ "ResolverEndpointId": endpoint.clone() }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = json!({
            "CreatorRequestId": format!("req-create-time-{index}"),
            "Name": format!("create-time-{index}"),
            "RuleType": "SYSTEM",
            "DomainName": format!("create-time-{index}.example.com"),
        });
        for (member, value) in extra.as_object().expect("the row names members") {
            body[member] = value.clone();
        }

        let (status, parsed) = call(&router, "CreateResolverRule", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create must answer HTTP 400, got {status}: {parsed}"
        );
        let message = string_member(&parsed, "Message");
        assert!(
            message.contains(CREATE_TIME_CODE),
            "case {case:?}: expected the create-time code {CREATE_TIME_CODE:?}, got {message:?}"
        );
        assert_ne!(
            message, UPDATE_IMMUTABLE_MESSAGE,
            "case {case:?}: the create must not answer the update-immutability body, \
             got {message:?}"
        );
    }
}
