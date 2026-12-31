// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule: a well-formed `gateway/<id>` ARN of this endpoint that
//! names no gateway the store holds is refused with the answer AWS is recorded giving THAT
//! OPERATION, and this service has exactly two.
//!
//! * Where the operation's recordings report the resource the call acts on as missing, the
//!   answer is the modelled `ResourceNotFoundException` at HTTP 400 with `ErrorCode`
//!   `GatewayNotFound` and the fixed sentence for that kind — the same answer for every
//!   operation of that group, the tagging operations that take any of this service's
//!   resources in one member included.
//! * Where they refuse the REQUEST instead — the read of a gateway, the trigger of its
//!   appliance software update, and the configuration test whose whole request is the
//!   configuration under test — the answer is the common `ValidationException` at HTTP 400
//!   with `ErrorCode` `InvalidParameter` and the fixed sentence for that condition. The model
//!   declares `ResourceNotFoundException` on the first two and this service's common
//!   `ValidationException` on all three, and says which of the two an absent gateway takes
//!   nowhere, so which group an operation belongs to is a recorded fact per operation rather
//!   than a property of the member ([`REFUSING_THE_REQUEST`]).
//!
//! So the two answers are never swapped: no operation of either group answers the other
//! group's refusal, whatever the ARN names. That is the half a reader of `crate::state` could
//! get wrong, because the missing-resource refusal is what most of this service's operations
//! answer.
//!
//! Neither answer is one an operation gives whatever the store holds: the same connection
//! test answers the service's missing-hypervisor refusal for the end of the configuration it
//! resolves as a resource, and both refusals are facts of the STORE, so the very same calls
//! succeed once the records they needed exist.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour.
//!
//! The tables below span the class: every operation of this service that takes a gateway
//! ARN in a member of its own, crossed with ARNs that differ in how they came to name
//! nothing (never created, created and deleted), in their id's spelling and in their
//! length — including the published maximum of the modelled `GatewayArn`
//! (`@length(min: 50, max: 180)`, `smithy_query(query="shape",shape="GatewayArn")`; the
//! 50-character minimum cannot spell a `gateway/` segment at all, so an ARN that short
//! names no gateway resource and is refused as the invalid resource identifier it is, which
//! `missing_resource_refusal_is_one_answer` covers).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, gateway_count, never_created_arn, Reply,
};
use crate::gateway_server_association::{arn_of, import, message_of};
use crate::hypervisor_configuration_test::store_snapshot;

/// A `Host` the modelled `@length(min: 3, max: 128)` accepts.
const HOST: &str = "198.51.100.90";

/// The three parts of a refusal a client branches on, written out here rather than read off
/// the crate, so what is asserted does not depend on the code under test.
pub(crate) const GATEWAY_NOT_FOUND: &str = "GatewayNotFound";
pub(crate) const GATEWAY_NOT_FOUND_MESSAGE: &str = "The specified gateway was not found.";
pub(crate) const INVALID_PARAMETER: &str = "InvalidParameter";
pub(crate) const INVALID_PARAMETER_MESSAGE: &str =
    "The specified request contains invalid parameters.";
pub(crate) const HYPERVISOR_NOT_FOUND: &str = "HypervisorNotFound";
pub(crate) const HYPERVISOR_NOT_FOUND_MESSAGE: &str = "The hypervisor is not found.";

/// One refusal, reduced to the four parts this rule is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Refusal {
    pub(crate) status: u16,
    /// The awsJson error discriminator, namespace stripped.
    pub(crate) shape: Option<String>,
    /// The `ErrorCode` member of the modelled error shape.
    pub(crate) error_code: Option<String>,
    pub(crate) message: String,
}

pub(crate) fn refusal_of(reply: &Reply) -> Refusal {
    Refusal {
        status: reply.status,
        shape: reply.code.clone(),
        error_code: reply.str_at("/ErrorCode").map(str::to_string),
        message: message_of(reply),
    }
}

/// The refusal for a resource this service looked for and missed.
pub(crate) fn not_found(error_code: &str, message: &str) -> Refusal {
    Refusal {
        status: 400,
        shape: Some("ResourceNotFoundException".to_string()),
        error_code: Some(error_code.to_string()),
        message: message.to_string(),
    }
}

/// The refusal for a request whose parameters this service will not act on.
pub(crate) fn invalid_parameters() -> Refusal {
    Refusal {
        status: 400,
        shape: Some("ValidationException".to_string()),
        error_code: Some(INVALID_PARAMETER.to_string()),
        message: INVALID_PARAMETER_MESSAGE.to_string(),
    }
}

/// A `gateway/<id>` ARN of this endpoint of exactly `len` characters, so a length case still
/// names the KIND the member names. The id segment absorbs the length, keeping every
/// character inside the modelled pattern's `[a-zA-Z-0-9]+`.
fn gateway_arn_of_length(len: usize) -> String {
    let prefix = arn_of("gateway", "");
    assert!(
        len > prefix.len(),
        "a {len}-character ARN cannot hold the {}-character prefix",
        prefix.len()
    );
    format!("{prefix}{}", "x".repeat(len - prefix.len()))
}

/// Every operation of this service that takes a gateway ARN in a member of its OWN, with a
/// request body that satisfies every other modelled constraint — so the only thing left for
/// the handler to refuse is that the ARN names no gateway.
///
/// `server` is the ARN of a hypervisor that really exists, so the association's other end
/// resolves and the gateway end is the only one left to refuse. The tagging operations take
/// ANY of this service's resources in one member, spelled `ResourceARN` by `TagResource` and
/// `UntagResource` and `ResourceArn` by `ListTagsForResource`, as this service's model does.
fn requests_carrying_a_gateway_arn(arn: &str, server: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("GetGateway", json!({ "GatewayArn": arn })),
        ("DeleteGateway", json!({ "GatewayArn": arn })),
        (
            "UpdateGatewayInformation",
            json!({ "GatewayArn": arn, "GatewayDisplayName": "renamed" }),
        ),
        ("UpdateGatewaySoftwareNow", json!({ "GatewayArn": arn })),
        (
            "PutMaintenanceStartTime",
            json!({ "GatewayArn": arn, "HourOfDay": 3, "MinuteOfHour": 30 }),
        ),
        (
            "PutBandwidthRateLimitSchedule",
            json!({ "GatewayArn": arn, "BandwidthRateLimitIntervals": [] }),
        ),
        ("GetBandwidthRateLimitSchedule", json!({ "GatewayArn": arn })),
        (
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": arn }),
        ),
        (
            "AssociateGatewayToServer",
            json!({ "GatewayArn": arn, "ServerArn": server }),
        ),
        (
            "TagResource",
            json!({ "ResourceARN": arn, "Tags": [{ "Key": "env", "Value": "test" }] }),
        ),
        ("ListTagsForResource", json!({ "ResourceArn": arn })),
        (
            "UntagResource",
            json!({ "ResourceARN": arn, "TagKeys": ["env"] }),
        ),
        (
            "TestHypervisorConfiguration",
            json!({ "GatewayArn": arn, "Host": HOST }),
        ),
    ]
}

/// The operations of this service that refuse the whole REQUEST for a gateway ARN naming no
/// gateway, rather than reporting the resource missing — the recorded fact per operation the
/// module doc states, shared with the sibling suites that hold the same split.
///
/// `TestHypervisorConfiguration`'s whole request is the configuration under test; `GetGateway`
/// and `UpdateGatewaySoftwareNow` are the two the recordings show AWS refusing the request
/// for.
pub(crate) const REFUSING_THE_REQUEST: [&str; 3] = [
    "GetGateway",
    "TestHypervisorConfiguration",
    "UpdateGatewaySoftwareNow",
];

/// Whether `operation` answers the request refusal rather than the missing-resource one.
pub(crate) fn refuses_the_request(operation: &str) -> bool {
    REFUSING_THE_REQUEST.contains(&operation)
}

/// The ONE operation whose gateway ARN is a parameter of the configuration it was asked to
/// test rather than the resource the call is about.
const CONFIGURATION_UNDER_TEST: &str = "TestHypervisorConfiguration";

/// The answer each operation above must give for an ARN that names no gateway.
fn expected_for(operation: &str) -> Refusal {
    if refuses_the_request(operation) {
        invalid_parameters()
    } else {
        not_found(GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE)
    }
}

/// The ARNs that name no gateway, each well formed enough to reach a handler rather than the
/// boundary validator, and each differing in how it came to name nothing.
async fn gateway_arns_naming_nothing(router: &MultiServiceRouter) -> Vec<(String, String)> {
    // A gateway that really existed and was deleted: its ARN was minted and served by this
    // service, so no refusal of it can be about the ARN's shape.
    let deleted = create(router, "gw-deleted").await;
    let removed = call(
        router,
        "DeleteGateway",
        &json!({ "GatewayArn": deleted.clone() }),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "DeleteGateway must answer 200 before its ARN is reused as a missing one, got {} {:?}",
        removed.status, removed.body
    );

    vec![
        (
            "a gateway that was never created".to_string(),
            never_created_arn(),
        ),
        ("a gateway that was deleted".to_string(), deleted),
        (
            "an id this service never minted".to_string(),
            arn_of("gateway", "bgw-notaMintedGatewayId"),
        ),
        (
            "another gateway id".to_string(),
            arn_of("gateway", "bgw-2222222222222222"),
        ),
        (
            "the 180-character maximum".to_string(),
            gateway_arn_of_length(180),
        ),
    ]
}

/// RULE: the refusal for a gateway ARN that names nothing is the one AWS is recorded giving
/// that operation — the resource reported missing, or the request refused — so it is the same
/// for every operation of the first group and the request refusal for every operation of the
/// second.
#[tokio::test]
async fn a_gateway_arn_naming_nothing_is_refused_for_what_its_member_is() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway and a hypervisor that really exist, so every refusal below is about the ARN
    // the request carried and not about an empty store.
    let live = create(&router, "gw-live").await;
    let server = import(&router, "hv-live", HOST).await;

    // The scene is complete — including the gateway one row names by its ARN after having
    // deleted it — so what the store holds from here on is what no refusal may touch.
    let arns = gateway_arns_naming_nothing(&router).await;
    let held = gateway_count(&engine);
    let before = store_snapshot(&engine);

    for (case, arn) in arns {
        let mut answers: Vec<(&str, Refusal)> = Vec::new();
        for (operation, body) in requests_carrying_a_gateway_arn(&arn, &server) {
            let reply = call(&router, operation, &body).await;
            let answer = refusal_of(&reply);
            assert_eq!(
                answer,
                expected_for(operation),
                "case {case:?}: {operation} must answer the refusal its own recordings \
                 state, got {answer:?}"
            );
            // The sentence is AWS's fixed text for the condition, so the ARN the caller
            // sent — a request value — may not appear in it.
            assert!(
                !answer.message.contains(arn.as_str()),
                "case {case:?}: {operation} must not echo the ARN the request carried, got \
                 {answer:?}"
            );
            answers.push((operation, answer));
        }

        // Stated as the invariant too, so a wording or shape change that drifts in only
        // SOME of the operations fails here even if the rows above were updated with it: one
        // answer for the operations whose recordings report the resource missing, and the
        // request refusal for exactly the operations whose recordings show that one.
        let acting: BTreeSet<&Refusal> = answers
            .iter()
            .filter(|(operation, _)| !refuses_the_request(operation))
            .map(|(_, answer)| answer)
            .collect();
        assert_eq!(
            acting.len(),
            1,
            "case {case:?}: every operation that reports the resource missing must answer \
             one condition one way, got {acting:?}"
        );
        let refusing_the_request: BTreeSet<&str> = answers
            .iter()
            .filter(|(_, answer)| answer.error_code.as_deref() == Some(INVALID_PARAMETER))
            .map(|(operation, _)| *operation)
            .collect();
        assert_eq!(
            refusing_the_request,
            BTreeSet::from(REFUSING_THE_REQUEST),
            "case {case:?}: only the operations whose recordings refuse the request may \
             answer it that way, got {refusing_the_request:?}"
        );
    }

    // Nothing above wrote: the gateway that exists still reads back, and the store holds
    // exactly the records it held before the refusals.
    let fetched = call(&router, "GetGateway", &json!({ "GatewayArn": live })).await;
    assert_eq!(
        (fetched.status, fetched.str_at("/Gateway/GatewayDisplayName")),
        (200, Some("gw-live")),
        "the gateway that exists must be unchanged after the refusals, got {} {:?}",
        fetched.status,
        fetched.body
    );
    assert_eq!(
        gateway_count(&engine),
        held,
        "no refusal may add or remove a stored gateway"
    );
    assert_eq!(
        store_snapshot(&engine),
        before,
        "no refusal may write anything to the store"
    );
}

/// The exception belongs to the MEMBER, not to the operation: the connection test resolves
/// its hypervisor end as a resource, so for that end it answers the service's one
/// missing-hypervisor refusal — and once both ends resolve, the very same call succeeds. So
/// neither answer is the operation's only one, and neither is a refusal the operation gives
/// whatever the store holds.
#[tokio::test]
async fn the_connection_test_still_states_a_missing_resource_for_the_end_it_resolves() {
    let engine = build_engine();
    let router = build_router(&engine);

    let gateway = create(&router, "gw-under-test").await;
    let hypervisor = import(&router, "hv-under-test", HOST).await;
    assert!(
        !hypervisor.is_empty(),
        "the imported hypervisor must carry an ARN, got {hypervisor:?}"
    );

    // (case, the host asked for, the answer the pair must take)
    let rows: Vec<(&str, String, Option<Refusal>)> = vec![
        (
            "a host no record of this service carries",
            "203.0.113.77".to_string(),
            Some(not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE)),
        ),
        (
            "another host no record carries",
            "vcenter.absent.example.com".to_string(),
            Some(not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE)),
        ),
        ("the host a record carries", HOST.to_string(), None),
    ];

    for (case, host, expected) in &rows {
        let reply = call(
            &router,
            CONFIGURATION_UNDER_TEST,
            &json!({ "GatewayArn": gateway.clone(), "Host": host }),
        )
        .await;
        match expected {
            Some(refusal) => {
                let answer = refusal_of(&reply);
                assert_eq!(
                    &answer, refusal,
                    "case {case:?}: the connection test must answer the service's refusal \
                     for the resource it resolved, got {answer:?}"
                );
            }
            None => assert_eq!(
                reply.status, 200,
                "case {case:?}: a configuration this service holds both ends of must pass, \
                 got {} {:?}",
                reply.status, reply.body
            ),
        }
    }

    // And the gateway end: refused as an invalid request while the ARN names nothing, served
    // once it does, so that refusal is a fact of the store too.
    let missing = call(
        &router,
        CONFIGURATION_UNDER_TEST,
        &json!({ "GatewayArn": never_created_arn(), "Host": HOST }),
    )
    .await;
    assert_eq!(
        refusal_of(&missing),
        invalid_parameters(),
        "a gateway ARN naming nothing must refuse the request, got {:?}",
        missing.body
    );
    let served = call(
        &router,
        CONFIGURATION_UNDER_TEST,
        &json!({ "GatewayArn": gateway, "Host": HOST }),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "the same call must pass once the gateway it named exists, got {} {:?}",
        served.status, served.body
    );
}

/// The request refusal of the two operations whose RECORDINGS state it — the read of a
/// gateway and the trigger of its appliance software update — is a fact of the STORE and not
/// an answer either gives whatever it holds: the very same call is served while the gateway
/// exists and refused as an invalid request once it does not.
///
/// The rows span what the rule generalises over on that axis: how a gateway ARN came to name
/// nothing — created and then deleted, which is the one form the store itself produces, and
/// never created at all — crossed with both operations, so neither is shown to refuse only
/// one way of naming nothing.
#[tokio::test]
async fn the_request_refusal_of_those_two_operations_is_a_fact_of_the_store() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The two operations' requests, which carry the gateway ARN and nothing else.
    type Body = fn(&str) -> Value;
    let requests: [(&str, Body); 2] = [
        ("GetGateway", |arn| json!({ "GatewayArn": arn })),
        ("UpdateGatewaySoftwareNow", |arn| {
            json!({ "GatewayArn": arn })
        }),
    ];

    for (operation, body) in requests {
        // While the gateway exists the very same call is served.
        let live = create(&router, "gw-fact-of-the-store").await;
        let served = call(&router, operation, &body(&live)).await;
        assert_eq!(
            served.status, 200,
            "case {operation}: a gateway this store holds must be served, got {} {:?}",
            served.status, served.body
        );

        let removed = call(&router, "DeleteGateway", &json!({ "GatewayArn": live.clone() })).await;
        assert_eq!(
            removed.status, 200,
            "case {operation}: DeleteGateway must answer 200 before its ARN names nothing, \
             got {} {:?}",
            removed.status, removed.body
        );

        for (case, arn) in [
            ("the gateway it was just served for, now deleted", live),
            ("a gateway that was never created", never_created_arn()),
        ] {
            let refused = call(&router, operation, &body(&arn)).await;
            let answer = refusal_of(&refused);
            assert_eq!(
                answer,
                invalid_parameters(),
                "case {operation} on {case:?}: the request must be refused as the recordings \
                 of this operation state, got {answer:?}"
            );
            assert!(
                !answer.message.contains(arn.as_str()),
                "case {operation} on {case:?}: the sentence is fixed text, so it must not \
                 echo the ARN the request carried, got {answer:?}"
            );
        }
    }

    // No refusal above wrote: every gateway created here was deleted by this test and
    // nothing else reached the store.
    assert_eq!(
        gateway_count(&engine),
        0,
        "neither a served call nor a refused one may leave a record behind"
    );
}
