// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a REFUSED firewall change does to the optimistic lock the
//! caller is holding while it walks a firewall's subnet mappings.
//!
//! RULE under test: **a firewall's `UpdateToken` moves only when a call actually moved the
//! firewall's state** — the model documents the token as marking "the state of the firewall
//! resource at the time of the request", used "to ensure that the firewall hasn't changed
//! since you last retrieved it"
//! (`smithy_query(query="doc",shape="DisassociateSubnetsRequest",member="UpdateToken")`), so a
//! call this service REFUSES, and a call it serves that changes nothing, both leave the token
//! the caller already read as the firewall's current lock: the caller's next conditional call
//! carrying that same token is accepted WITHOUT re-reading the firewall, and only that accepted
//! call moves the token, which is what makes the one the caller held stale.
//!
//! What is new here is the SECOND half of that rule. That a refused change leaves the token as
//! it was is pinned already (`refused_mapping_changes_are_inert`,
//! `last_mapping_refusal_scope`); what nothing pins is that the token the caller is STILL
//! HOLDING is then accepted as the firewall's lock by the caller's next conditional call, with
//! no read in between, and that only that accepted call makes the held token stale. That is the
//! walk a client takes: it reads once, is refused, and changes the firewall on the token it
//! already has — a lock that moved on the refusal would answer it `InvalidTokenException` for a
//! change it never made, and a client that retries on that answer would loop instead of
//! converging.
//!
//! Every test drives the service the way a client does, through the shared [`Harness`]: an
//! awsJson1_0 `POST /` with `X-Amz-Target: NetworkFirewall_20201112.<OperationName>`, so what
//! is asserted is the WIRE behaviour and not a handler's return value.
//!
//! Every subnet id below satisfies the member pattern the model puts on the ids these
//! operations take (`smithy_query(query="shape",shape="AzSubnets")`: `^subnet-[0-9a-f]+$`), and
//! every firewall name the one it puts on the names they take
//! (`smithy_query(query="shape",shape="ResourceName")`: `^[a-zA-Z0-9-]+$`), so a row exercises
//! the rule rather than those constraints.
//!
//! The tests are tables: each row is one input in the class the rule covers, and every
//! assertion names its row and the actual value.

use serde_json::{json, Value};

use crate::harness::{
    change_protected_message, error_code, error_message, is_uuid_form, last_mapping_message,
    string_at, Harness,
};

/// The text a refused optimistic lock carries, as recorded off the service: it names neither
/// the firewall nor the token.
const STALE_TOKEN_MESSAGE: &str = "Update token isn't valid.";

/// The first call a row makes while holding the token it read, and so which rule answers it.
#[derive(Clone, Copy, Debug)]
enum First {
    /// `DisassociateSubnets` naming every mapping the firewall has, which would leave it with
    /// none: refused `InvalidRequestException`.
    LastMapping,
    /// `DisassociateSubnets` naming one subnet twice: refused `InvalidRequestException`.
    RepeatedSubnet,
    /// `DisassociateSubnets` naming no subnet at all: refused `InvalidRequestException`.
    NoSubnetNamed,
    /// `DisassociateSubnets` on a firewall protected against subnet changes: refused
    /// `InvalidOperationException`.
    ProtectedDisassociate,
    /// `AssociateSubnets` on a firewall protected against subnet changes: refused
    /// `InvalidOperationException`.
    ProtectedAssociate,
    /// `AssociateSubnets` naming a subnet the firewall already carries. "Associates the
    /// specified subnets in the Amazon VPC to the firewall" (`AssociateSubnets`): a subnet
    /// that is associated already is in the state the request asks for, so the call is SERVED
    /// and associates nothing — the other side of the same rule, where the lock must not move
    /// either.
    AlreadyMapped,
}

/// One row: the mappings the firewall carries, the subnet the row's later conditional change
/// adds, whether the firewall is protected against subnet changes, and the first call.
#[derive(Debug)]
struct Case {
    /// The row's label, which is also the firewall's name.
    label: &'static str,
    initial: &'static [&'static str],
    /// A subnet the firewall does NOT carry, for the change that must be accepted on the
    /// token the row is holding.
    added: &'static str,
    protected: bool,
    first: First,
}

/// The rows: which rule refuses (or serves without changing anything) the first call, over one,
/// two and three mappings, across both subnet-mapping operations and both client error classes
/// the walk can meet, with the subnet ids themselves differing per row.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "lock-last-mapping",
            initial: &["subnet-f00"],
            added: "subnet-f01",
            protected: false,
            first: First::LastMapping,
        },
        Case {
            label: "lock-last-mapping-of-three",
            initial: &["subnet-f10", "subnet-f11", "subnet-f12"],
            added: "subnet-f13",
            protected: false,
            first: First::LastMapping,
        },
        Case {
            label: "lock-repeated-subnet",
            initial: &["subnet-f20", "subnet-f21"],
            added: "subnet-f22",
            protected: false,
            first: First::RepeatedSubnet,
        },
        Case {
            label: "lock-no-subnet-named",
            initial: &["subnet-f30"],
            added: "subnet-f31",
            protected: false,
            first: First::NoSubnetNamed,
        },
        Case {
            label: "lock-protected-disassociate",
            initial: &["subnet-f40", "subnet-f41"],
            added: "subnet-f42",
            protected: true,
            first: First::ProtectedDisassociate,
        },
        Case {
            label: "lock-protected-associate",
            initial: &["subnet-f50"],
            added: "subnet-f51",
            protected: true,
            first: First::ProtectedAssociate,
        },
        Case {
            label: "lock-already-mapped",
            initial: &["subnet-f60", "subnet-f61"],
            added: "subnet-f62",
            protected: false,
            first: First::AlreadyMapped,
        },
    ]
}

/// The row's first call: its operation, its request carrying the token the caller read, and the
/// error class AND text it must be refused with — `None` when the call is to be SERVED.
fn first_call(case: &Case, token: &str) -> (&'static str, Value, Option<(&'static str, String)>) {
    let name = case.label;
    match case.first {
        First::LastMapping => (
            "DisassociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetIds": case.initial,
                "UpdateToken": token,
            }),
            Some((
                "InvalidRequestException",
                last_mapping_message(case.initial),
            )),
        ),
        First::RepeatedSubnet => (
            "DisassociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetIds": [case.initial[0], case.initial[0]],
                "UpdateToken": token,
            }),
            Some((
                "InvalidRequestException",
                format!(
                    "Subnet is specified more than once, parameter: [{subnet_id}]",
                    subnet_id = case.initial[0],
                ),
            )),
        ),
        First::NoSubnetNamed => (
            "DisassociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetIds": [],
                "UpdateToken": token,
            }),
            Some((
                "InvalidRequestException",
                "Specify at least one subnet.".to_string(),
            )),
        ),
        First::ProtectedDisassociate => (
            "DisassociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetIds": [case.initial[0]],
                "UpdateToken": token,
            }),
            Some((
                "InvalidOperationException",
                change_protected_message("DisassociateSubnets"),
            )),
        ),
        First::ProtectedAssociate => (
            "AssociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetMappings": [{ "SubnetId": case.added }],
                "UpdateToken": token,
            }),
            Some((
                "InvalidOperationException",
                change_protected_message("AssociateSubnets"),
            )),
        ),
        First::AlreadyMapped => (
            "AssociateSubnets",
            json!({
                "FirewallName": name,
                "SubnetMappings": [{ "SubnetId": case.initial[0] }],
                "UpdateToken": token,
            }),
            None,
        ),
    }
}

/// The conditional change the caller makes NEXT, on the token it was already holding: the
/// change that must be accepted, and so the one that moves the lock.
///
/// A protected firewall takes no subnet change at all, so the change a client holding its token
/// makes next is the one that clears that protection; every other row adds the subnet the
/// firewall does not carry.
fn next_conditional_call(case: &Case, token: &str) -> (&'static str, Value) {
    if case.protected {
        (
            "UpdateSubnetChangeProtection",
            json!({
                "FirewallName": case.label,
                "SubnetChangeProtection": false,
                "UpdateToken": token,
            }),
        )
    } else {
        (
            "AssociateSubnets",
            json!({
                "FirewallName": case.label,
                "SubnetMappings": [{ "SubnetId": case.added }],
                "UpdateToken": token,
            }),
        )
    }
}

/// The subnet ids and the `UpdateToken` the firewall `name` reports.
async fn reported(harness: &Harness, name: &str) -> (Vec<String>, String) {
    let described = harness
        .ok("DescribeFirewall", &json!({ "FirewallName": name }))
        .await;
    let subnet_ids = described["Firewall"]["SubnetMappings"]
        .as_array()
        .unwrap_or_else(|| panic!("expected Firewall.SubnetMappings in {described:?}"))
        .iter()
        .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
        .collect();
    (
        subnet_ids,
        string_at(&described, &["UpdateToken"]).to_string(),
    )
}

/// RULE: the `UpdateToken` is re-minted only by a call that moved the firewall — a refused
/// change, and a served change that changes nothing, both leave the token the caller is holding
/// as the firewall's current lock, so the caller's next conditional call is accepted on it
/// without re-reading the firewall; that accepted call is what moves the token, and the one the
/// caller held is stale from then on.
#[tokio::test]
async fn a_refused_change_leaves_the_callers_update_token_usable() {
    let harness = Harness::new();
    let policy_arn = harness.shared_policy("optimistic-lock-policy").await;

    for case in cases() {
        let label = case.label;
        harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": label,
                    "FirewallPolicyArn": policy_arn,
                    "VpcId": "vpc-0123abcd",
                    "SubnetMappings": case.initial
                        .iter()
                        .map(|subnet_id| json!({ "SubnetId": subnet_id }))
                        .collect::<Vec<Value>>(),
                }),
            )
            .await;
        if case.protected {
            harness
                .ok(
                    "UpdateSubnetChangeProtection",
                    &json!({ "FirewallName": label, "SubnetChangeProtection": true }),
                )
                .await;
        }

        // What the caller read, and holds from here on: it never reads the firewall again
        // until the change it makes on this token has been answered.
        let (mapped_before, held_token) = reported(&harness, label).await;
        assert!(
            is_uuid_form(&held_token),
            "case {label:?}: expected the firewall's UpdateToken in the modelled form, got \
             {held_token:?}"
        );

        let (target, request, refused_with) = first_call(&case, &held_token);
        let (status, body) = harness.call(target, &request).await;
        match refused_with {
            Some((code, message)) => {
                assert_eq!(
                    status, 400,
                    "case {label:?}: {target} must be refused with HTTP 400, got {status} with \
                     {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    code,
                    "case {label:?}: {target} must be refused {code}, got {body:?}"
                );
                assert_eq!(
                    error_message(&body),
                    message,
                    "case {label:?}: {target} carries the wrong refusal text"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {label:?}: {target} must be served, got {status} with {body:?}"
            ),
        }

        // The call moved nothing, so it minted no new lock either: the firewall still reports
        // the mappings it had and the very token the caller is holding.
        let (mapped_after, reported_token) = reported(&harness, label).await;
        assert_eq!(
            mapped_after, mapped_before,
            "case {label:?}: {target} must leave the mapping set {mapped_before:?} as it was, \
             got {mapped_after:?}"
        );
        assert_eq!(
            reported_token, held_token,
            "case {label:?}: {target} must leave the UpdateToken {held_token:?} as it was, got \
             {reported_token:?}"
        );

        // So the caller's next conditional call is accepted on that same token, with no read in
        // between — and THAT call is the one that moves the lock.
        let (next_target, next_request) = next_conditional_call(&case, &held_token);
        let served = harness.ok(next_target, &next_request).await;
        let minted = string_at(&served, &["UpdateToken"]).to_string();
        assert_ne!(
            minted, held_token,
            "case {label:?}: {next_target} changed the firewall, so it must mint a new \
             UpdateToken, it answered {minted:?}"
        );
        assert!(
            is_uuid_form(&minted),
            "case {label:?}: {next_target} must mint an UpdateToken in the modelled form, got \
             {minted:?}"
        );
        let (_, reported_token) = reported(&harness, label).await;
        assert_eq!(
            reported_token, minted,
            "case {label:?}: the firewall must report the token {next_target} minted, got \
             {reported_token:?}"
        );

        // And only now is the token the caller held stale: repeating that same conditional call
        // on it is refused for the lock, not for the change.
        let (status, body) = harness.call(next_target, &next_request).await;
        assert_eq!(
            status, 400,
            "case {label:?}: {next_target} on the superseded token must be refused with HTTP \
             400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidTokenException",
            "case {label:?}: {next_target} on the superseded token must be refused \
             InvalidTokenException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            STALE_TOKEN_MESSAGE,
            "case {label:?}: {next_target} on the superseded token carries the wrong refusal \
             text"
        );
    }
}
