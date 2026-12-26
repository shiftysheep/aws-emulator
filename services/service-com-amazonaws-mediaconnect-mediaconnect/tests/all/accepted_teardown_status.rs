// SPDX-License-Identifier: CC0-1.0

//! The HTTP status this service answers an asynchronous teardown with, end to end over HTTP.
//!
//! The rule the cases below pin: a removal MediaConnect only ACKNOWLEDGES — the resource the
//! request addresses stays in the store in its transient `DEREGISTERING`/`DELETING` state and
//! the record stops existing only once the teardown comes due — answers HTTP **202 Accepted**,
//! so a caller can tell "accepted, still tearing down" from "done" and poll until the record
//! is gone. The four such removals are DeregisterSourceEndpoint, DeregisterDestinationEndpoint,
//! DeleteRouterInput and DeleteRouterOutput; the registration and state enums are what make
//! them asynchronous, because none of them carries a terminal value a removed resource could be
//! reported in (`smithy_query(query="shape",shape="SourceEndpointRegistrationState")` and
//! `DestinationEndpointRegistrationState`: REGISTERED | REGISTERING | DEREGISTERING |
//! REGISTRATION_FAILED; `RouterInputState` and `RouterOutputState`: CREATING | STANDBY |
//! STARTING | ACTIVE | STOPPING | DELETING | UPDATING | ERROR | RECOVERING | MIGRATING).
//!
//! The on-disk model's `@http` trait reads `code: 200` on all four
//! (`smithy_query(query="operation",operation="DeleteRouterInput")`); 202 is the status the
//! service answers on the wire, and that is the status served here.
//!
//! The rows span the class the rule generalises over: all four acknowledged teardowns, the
//! configuration each addressed resource carries, how many resources the store holds beside the
//! one addressed, and how often the `@idempotent` call is repeated. The contrast cases keep the
//! rule from being read as "every DELETE of this service answers 202": DeleteRouterNetworkInterface
//! has the same request shape and the same transient `DELETING` state yet is answered 200, and a
//! refused teardown keeps the status its own modelled error declares.
//!
//! Nothing here waits on the wall clock: the cases assert what the response carries and what the
//! store holds straight afterwards, inside the transition span every teardown opens.

use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::state as mc;

use crate::flow_lifecycle::{Emulator, REGION};
use crate::global_resource_tags::{create_subject, GlobalKind};
use crate::router_input_restart::union;

/// The four removals this service only acknowledges — the subject of the rule.
const ACKNOWLEDGED_TEARDOWNS: [Teardown; 4] = [
    Teardown::SourceEndpoint,
    Teardown::DestinationEndpoint,
    Teardown::RouterInput,
    Teardown::RouterOutput,
];

/// The status an acknowledged teardown answers with: 202 Accepted.
const ACCEPTED: u16 = 202;

/// One removal under test.
#[derive(Clone, Copy, Debug)]
enum Teardown {
    SourceEndpoint,
    DestinationEndpoint,
    RouterInput,
    RouterOutput,
}

impl Teardown {
    /// The resource path the removal addresses its subject through, `{Arn}` appended as the
    /// operation's `@httpLabel`.
    fn path(self) -> &'static str {
        match self {
            Teardown::SourceEndpoint => "/v1/sourceEndpoint",
            Teardown::DestinationEndpoint => "/v1/destinationEndpoint",
            Teardown::RouterInput => "/v1/routerInput",
            Teardown::RouterOutput => "/v1/routerOutput",
        }
    }

    /// The member the read side reports the resource under, and the member of it that carries
    /// the transient state the teardown leaves the record in, with the value that state must
    /// have.
    fn transient(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Teardown::SourceEndpoint => (
                "sourceEndpoint",
                "registrationState",
                mc::ENDPOINT_REGISTRATION_STATE_DEREGISTERING,
            ),
            Teardown::DestinationEndpoint => (
                "destinationEndpoint",
                "registrationState",
                mc::ENDPOINT_REGISTRATION_STATE_DEREGISTERING,
            ),
            Teardown::RouterInput => (
                "routerInput",
                "state",
                mc::ROUTER_INPUT_STATE_DELETING,
            ),
            Teardown::RouterOutput => (
                "routerOutput",
                "state",
                mc::ROUTER_OUTPUT_STATE_DELETING,
            ),
        }
    }

    /// An ARN of this resource's own modelled form that no create or register minted, so the
    /// store holds nothing for it.
    fn unknown_arn(self) -> String {
        let resource = match self {
            Teardown::SourceEndpoint => "sourceEndpoint",
            Teardown::DestinationEndpoint => "destinationEndpoint",
            Teardown::RouterInput => "routerInput",
            Teardown::RouterOutput => "routerOutput",
        };
        format!("arn:aws:mediaconnect:{REGION}:000000000000:{resource}:ffffffffffff")
    }
}

/// One STANDARD source endpoint configuration over RTP, ingesting on `port`.
///
/// The endpoint suites build the same payload (`tests/all/endpoints/source_endpoints.rs` and
/// `tests/all/endpoints/destination_endpoints.rs`), but `automod` declares those suites as
/// PRIVATE modules of the `endpoints` group, so a sibling suite cannot reach into them: the
/// shared `union` helper is what both spellings have in common.
fn standard_source(name: &str, port: i64) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "sourceNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "sourceAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rtp",
                "rtp",
                json!({
                    "destinationIngestPort": port,
                    "forwardErrorCorrectionState": "DISABLED",
                }),
            ),
        }),
    )
}

/// One STANDARD destination endpoint configuration over RTP, delivering to `port` — private to
/// this suite for the same reason as [`standard_source`].
fn standard_destination(name: &str, port: i64) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "destinationNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "destinationAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rtp",
                "rtp",
                json!({
                    "destinationAddress": "198.51.100.33",
                    "destinationIngestPort": port,
                    "forwardErrorCorrectionState": "DISABLED",
                }),
            ),
        }),
    )
}

/// Put one resource of `kind` in the store through its OWN create or register, over the wire,
/// and answer the ARN the service minted for it.
async fn mint(emulator: &Emulator, kind: Teardown, name: &str, port: i64) -> String {
    let (uri, body, member) = match kind {
        Teardown::SourceEndpoint => (
            "/v1/sourceEndpoint",
            json!({ "configuration": standard_source(name, port) }),
            "sourceEndpoint",
        ),
        Teardown::DestinationEndpoint => (
            "/v1/destinationEndpoint",
            json!({ "configuration": standard_destination(name, port) }),
            "destinationEndpoint",
        ),
        // The router resources are created through the same helper the global tag suites
        // create their subjects with, so this binary has one spelling of each create.
        Teardown::RouterInput => {
            return create_subject(emulator, GlobalKind::Input, name, None).await
        }
        Teardown::RouterOutput => {
            return create_subject(emulator, GlobalKind::Output, name, None).await
        }
    };
    let (status, code, created) = emulator.send("POST", uri, Some(body)).await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case {kind:?} {name:?}: the fixture must be registered, got {status} {code:?}: {created}"
    );
    created[member]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {kind:?} {name:?}: the fixture carries its ARN: {created}"))
        .to_string()
}

/// Send the teardown of `arn`.
async fn tear_down(emulator: &Emulator, kind: Teardown, arn: &str) -> (u16, Option<String>, Value) {
    emulator
        .send("DELETE", &format!("{}/{arn}", kind.path()), None)
        .await
}

/// Read `arn` back through this resource's own single-resource reader.
async fn read_back(emulator: &Emulator, kind: Teardown, arn: &str) -> (u16, Value) {
    let (status, _, body) = emulator
        .send("GET", &format!("{}/{arn}", kind.path()), None)
        .await;
    let (member, _, _) = kind.transient();
    (status, body[member].clone())
}

/// Every acknowledged teardown answers 202 Accepted, with the addressed resource's own identity
/// in the body and the record still in the store, in its transient state — whatever resource the
/// request addresses and however many others the store holds beside it.
#[tokio::test]
async fn an_acknowledged_teardown_answers_202_accepted() {
    let emulator = Emulator::new();

    for (index, kind) in ACKNOWLEDGED_TEARDOWNS.iter().enumerate() {
        let kind = *kind;
        // The store holds siblings beside the subject, a different count per row, so a status
        // cannot come from an otherwise empty store.
        let mut arns: Vec<String> = Vec::new();
        for sibling in 0..=index {
            let name = format!("teardown-{index}-{sibling}");
            // A different port per resource, so no two fixtures contend for one.
            let port = 5_000 + (index as i64) * 10 + sibling as i64;
            arns.push(mint(&emulator, kind, &name, port).await);
        }
        // Address the LAST one, so rows with siblings assert the untouched ones too.
        let subject = arns.last().expect("one fixture per row at least").clone();
        let case = format!("{kind:?} with {} resource(s) in the store", arns.len());

        let (status, code, body) = tear_down(&emulator, kind, &subject).await;
        assert_eq!(
            (status, code.as_deref()),
            (ACCEPTED, None),
            "case {case:?}: an acknowledged teardown answers 202 Accepted, got {status} \
             {code:?}: {body}"
        );
        assert_eq!(
            body["arn"].as_str(),
            Some(subject.as_str()),
            "case {case:?}: the response names the resource the call acted on, got {body}"
        );
        assert!(
            body["name"].as_str().is_some_and(|name| !name.is_empty()),
            "case {case:?}: the response carries the resource's stored name, got {body}"
        );

        // 202 is not a report of completion: the record is still there, winding down.
        let (read_status, reported) = read_back(&emulator, kind, &subject).await;
        let (_, state_member, winding_down) = kind.transient();
        assert_eq!(
            (read_status, reported[state_member].as_str()),
            (200, Some(winding_down)),
            "case {case:?}: the accepted resource is still readable in {winding_down}, got \
             {read_status}: {reported}"
        );

        for sibling in arns.iter().take(arns.len() - 1) {
            let (read_status, reported) = read_back(&emulator, kind, sibling).await;
            assert_eq!(read_status, 200, "case {case:?}: {sibling:?} is untouched");
            assert_ne!(
                reported[state_member].as_str(),
                Some(winding_down),
                "case {case:?}: {sibling:?} is not being torn down, got {reported}"
            );
        }
    }
}

/// All four teardowns are `@idempotent`
/// (`smithy_query(query="operation",operation="DeregisterSourceEndpoint")`), so a repeat while
/// the teardown is still in flight answers the SAME 202 and the same body — however often it is
/// repeated.
#[tokio::test]
async fn a_repeated_acknowledged_teardown_answers_202_accepted_again() {
    let emulator = Emulator::new();

    for (index, kind) in ACKNOWLEDGED_TEARDOWNS.iter().enumerate() {
        let kind = *kind;
        for repeats in [1_usize, 2, 5] {
            let case = format!("{kind:?}, {repeats} repeat(s)");
            let name = format!("repeat-{index}-{repeats}");
            let port = 5_200 + (index as i64) * 10 + repeats as i64;
            let arn = mint(&emulator, kind, &name, port).await;

            let (status, code, first) = tear_down(&emulator, kind, &arn).await;
            assert_eq!(
                (status, code.as_deref()),
                (ACCEPTED, None),
                "case {case:?}: the first call answers 202 Accepted, got {status} {code:?}: \
                 {first}"
            );
            for repeat in 1..=repeats {
                let (status, code, again) = tear_down(&emulator, kind, &arn).await;
                assert_eq!(
                    (status, code.as_deref()),
                    (ACCEPTED, None),
                    "case {case:?}: repeat {repeat} answers 202 Accepted, got {status} \
                     {code:?}: {again}"
                );
                assert_eq!(
                    again, first,
                    "case {case:?}: repeat {repeat} answers the first response, got {again}"
                );
            }
        }
    }
}

/// 202 is the status of the ACCEPTED teardown, not of the request shape: a teardown the store
/// has nothing to act on is refused with the status its own modelled error declares
/// (`NotFoundException`, HTTP 404), for every one of the four operations.
#[tokio::test]
async fn a_refused_teardown_keeps_its_modelled_status() {
    let emulator = Emulator::new();

    for (index, kind) in ACKNOWLEDGED_TEARDOWNS.iter().enumerate() {
        let kind = *kind;
        // One live resource of this kind, so a refusal cannot be an empty store answering
        // everything the same way.
        let live = mint(
            &emulator,
            kind,
            &format!("refusal-{index}"),
            5_400 + index as i64,
        )
        .await;
        let unknown = kind.unknown_arn();

        let (status, code, body) = tear_down(&emulator, kind, &unknown).await;
        assert_eq!(
            (status, code.as_deref()),
            (404, Some("NotFoundException")),
            "case {kind:?}: an ARN the store holds nothing for is 404 NotFoundException, got \
             {status} {code:?}: {body}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(mc::not_found_message(&unknown).as_str()),
            "case {kind:?}: expected {:?}, got {body}",
            mc::not_found_message(&unknown)
        );

        let (status, code, served) = tear_down(&emulator, kind, &live).await;
        assert_eq!(
            (status, code.as_deref()),
            (ACCEPTED, None),
            "case {kind:?}: the resource the store does hold is accepted, got {status} \
             {code:?}: {served}"
        );
    }
}

/// The contrast: DeleteRouterNetworkInterface addresses its subject the same way, reports it in
/// the same kind of transient `DELETING` state and has the same `@http code: 200` in the model —
/// and the service answers it 200, not 202. So the rule is about the removals this service
/// acknowledges, not about every DELETE it serves.
#[tokio::test]
async fn the_router_network_interface_delete_is_reported_with_200() {
    let emulator = Emulator::new();

    let arn = create_subject(&emulator, GlobalKind::NetworkInterface, "nic-status", None).await;
    let (status, code, body) = emulator
        .send("DELETE", &format!("/v1/routerNetworkInterface/{arn}"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "DeleteRouterNetworkInterface answers 200, got {status} {code:?}: {body}"
    );
    assert_eq!(
        (body["arn"].as_str(), body["state"].as_str()),
        (
            Some(arn.as_str()),
            Some(mc::ROUTER_NETWORK_INTERFACE_STATE_DELETING)
        ),
        "the 200 still reports the interface's own ARN in DELETING, got {body}"
    );
}
