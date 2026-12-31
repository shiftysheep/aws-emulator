// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for where the record-less-ARN rule STOPS: the members of this service
//! whose ARN is one PARAMETER of something the operation settles first, and which therefore
//! answer their OWN outcome for an ARN that names no record.
//!
//! The rule under test: for a well-formed, in-region ARN of this endpoint that names no
//! record, the answer is decided by what the MEMBER that carried it is for. Where the record
//! is the SUBJECT of the call — the operations that resolve the ARN in order to read, write
//! or act on the record — the answer is the service's missing-resource refusal (the modelled
//! `ResourceNotFoundException` at HTTP 400, carrying the `ErrorCode` of the kind of resource
//! and that kind's fixed sentence), which is the rule the `gateway_lifecycle` table states.
//! Where the ARN is only a parameter of something the operation settles BEFORE any existence
//! lookup, the store is never asked whether it holds a record, and the operation's own
//! answer stands whether it does or not:
//!
//! * `ListVirtualMachines`'s `HypervisorArn` only NARROWS the page, so an in-scope ARN
//!   naming no record selects no machine and the listing is a served, empty page.
//! * `StartVirtualMachinesMetadataSync`'s `HypervisorArn` is resolved only to ask the sync's
//!   own PRECONDITION — the property mappings the record would have to carry — so an ARN
//!   naming no record takes that permission refusal.
//! * `TestHypervisorConfiguration`'s `GatewayArn` is one PARAMETER of the configuration the
//!   caller asked this service to judge, and the `GatewayArn`s of `GetGateway` and
//!   `UpdateGatewaySoftwareNow` are the two whose recordings show the request refused as a
//!   whole (`gateway_arn_refusal_depends_on_what_it_names`), so for all three an ARN naming
//!   no gateway makes the whole request one this service will not act on.
//!
//! So the two halves are never swapped: no operation the record is the subject of re-tells a
//! missing record as one of those answers, and none of the carve-outs re-tells its own
//! condition as a missing record. `crate::state`'s missing-resource arms are where the
//! division is written out; this suite is what holds the handlers to it from the wire, beside
//! the `gateway_lifecycle` rule whose class it bounds.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour.
//!
//! The table spans the class the rule generalises over: both kinds of ARN a carve-out takes
//! (a `gateway/<id>` and a `hypervisor/<id>`), each crossed with ARNs differing in how they
//! came to name nothing (never created, created and deleted, an id this service never
//! minted) and, for the hypervisor end, in the partition the modelled `ServerArn` pattern
//! accepts — and each kind is driven through an operation the record IS the subject of at
//! the very same instant, so the division is shown to be about the member and not about an
//! empty store. That the carve-outs are exactly these is derived from the model by the
//! sibling `missing_resource_refusal_has_one_constructor`; here each is checked to be a
//! member this service's model really declares, so a renamed or dropped member fails rather
//! than silently leaving the rule unbounded.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_arn_refusal_depends_on_what_it_names::{
    invalid_parameters, not_found, refusal_of, Refusal, GATEWAY_NOT_FOUND,
    GATEWAY_NOT_FOUND_MESSAGE, HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE,
};
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, gateway_count, hypervisor_count, never_created_arn,
    Reply,
};
use crate::gateway_server_association::arn_of;
use crate::hypervisor_property_mappings::{hypervisor_arn_in, import};
use crate::regional_single_resource_scope::arn_members_of_the_model;

/// A `Host` the modelled `@length(min: 3, max: 128)` accepts, so a configuration test below
/// is judged on the gateway end its ARN names and not on its own members.
const HOST: &str = "198.51.100.140";

/// The refusal a metadata sync states for a `HypervisorArn` this service holds no property
/// mappings under — the sync's own precondition, which is why it says nothing about whether
/// the ARN names a record. Written out here rather than read off the crate, so what is
/// asserted does not depend on the code under test.
fn mappings_not_configured() -> Refusal {
    Refusal {
        status: 400,
        shape: Some("AccessDeniedException".to_string()),
        error_code: Some("MappingsNotConfigured".to_string()),
        message: "HypervisorPropertyMappings is not configured for the Hypervisor".to_string(),
    }
}

/// What the member that carried the ARN is FOR, and so what the operation answers for an ARN
/// that names no record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// The record is the SUBJECT of the call, so an ARN naming none is the missing resource.
    Subject,
    /// The ARN only narrows a listing, so it selects no record and the page is empty.
    ListingFilter,
    /// The ARN is resolved only to ask the sync's own precondition.
    SyncPrecondition,
    /// The operation refuses the whole REQUEST for an ARN naming no record: the ARN is one
    /// parameter of the configuration the caller asked to be judged, or the operation's own
    /// recordings show that answer.
    RefusedRequest,
}

/// One request carrying an ARN that names no record, and what that ARN is carried FOR.
struct Route {
    operation: &'static str,
    /// The input member the ARN travelled in, as this service's model spells it.
    member: &'static str,
    role: Role,
    body: Value,
}

/// Every operation this suite drives with a `gateway/<id>` ARN: the read the record is the
/// SUBJECT of, and the three members whose operations refuse the whole request for an ARN
/// naming no gateway.
fn gateway_routes(arn: &str) -> Vec<Route> {
    vec![
        Route {
            operation: "GetBandwidthRateLimitSchedule",
            member: "GatewayArn",
            role: Role::Subject,
            body: json!({ "GatewayArn": arn }),
        },
        Route {
            operation: "TestHypervisorConfiguration",
            member: "GatewayArn",
            role: Role::RefusedRequest,
            body: json!({ "GatewayArn": arn, "Host": HOST }),
        },
        Route {
            operation: "GetGateway",
            member: "GatewayArn",
            role: Role::RefusedRequest,
            body: json!({ "GatewayArn": arn }),
        },
        Route {
            operation: "UpdateGatewaySoftwareNow",
            member: "GatewayArn",
            role: Role::RefusedRequest,
            body: json!({ "GatewayArn": arn }),
        },
    ]
}

/// Every operation this suite drives with a `hypervisor/<id>` ARN: the read the record is the
/// SUBJECT of, and the two members whose hypervisor ARN is resolved for something else.
fn hypervisor_routes(arn: &str) -> Vec<Route> {
    vec![
        Route {
            operation: "GetHypervisor",
            member: "HypervisorArn",
            role: Role::Subject,
            body: json!({ "HypervisorArn": arn }),
        },
        Route {
            operation: "StartVirtualMachinesMetadataSync",
            member: "HypervisorArn",
            role: Role::SyncPrecondition,
            body: json!({ "HypervisorArn": arn }),
        },
        Route {
            operation: "ListVirtualMachines",
            member: "HypervisorArn",
            role: Role::ListingFilter,
            body: json!({ "HypervisorArn": arn }),
        },
    ]
}

/// The answer `role` must give for an ARN naming no record, where the missing resource the
/// subject of that kind of ARN would state is `missing`.
fn expected_for(role: Role, missing: &Refusal) -> Refusal {
    match role {
        Role::Subject => missing.clone(),
        Role::SyncPrecondition => mappings_not_configured(),
        Role::RefusedRequest => invalid_parameters(),
        // The listing is not a refusal at all; it is asserted on the page it serves.
        Role::ListingFilter => panic!("a served listing has no refusal"),
    }
}

/// The `VirtualMachines` list a reply carried, and whether it carried a `NextToken`.
fn page_of(reply: &Reply) -> (usize, bool) {
    let machines = reply
        .body
        .get("VirtualMachines")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    (machines, reply.next_token().is_some())
}

/// A gateway this service really minted and then deleted, so its ARN was served by this
/// endpoint and no answer about it can be about the shape of what the request carried.
async fn created_and_deleted_gateway(router: &MultiServiceRouter) -> String {
    let arn = create(router, "gw-outside-the-class").await;
    let removed = call(router, "DeleteGateway", &json!({ "GatewayArn": arn.clone() })).await;
    assert_eq!(
        removed.status, 200,
        "DeleteGateway must answer 200 before its ARN is reused as a missing one, got {} {:?}",
        removed.status, removed.body
    );
    arn
}

/// A hypervisor this service really minted and then deleted, for the same reason.
async fn imported_and_deleted_hypervisor(router: &MultiServiceRouter) -> String {
    let arn = import(router, "hv-outside-the-class", "198.51.100.141").await;
    let removed = call(
        router,
        "DeleteHypervisor",
        &json!({ "HypervisorArn": arn.clone() }),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "DeleteHypervisor must answer 200 before its ARN is reused as a missing one, got {} {:?}",
        removed.status, removed.body
    );
    arn
}

/// RULE: an ARN of this endpoint that names no record is answered by what the member that
/// carried it is for — the missing-resource refusal where the record is the SUBJECT of the
/// call, and the operation's own outcome where the ARN is one parameter of something settled
/// before any existence lookup — so neither answer is ever given in the other's place, and no
/// such call writes anything.
#[tokio::test]
async fn a_record_less_arn_is_answered_by_what_its_member_is_for() {
    let engine = build_engine();
    let router = build_router(&engine);

    // Records this store really holds, so every answer below is about the ARN the request
    // carried and not about an empty store.
    let live_gateway = create(&router, "gw-live-outside-the-class").await;
    let live_hypervisor = import(&router, "hv-live-outside-the-class", "198.51.100.142").await;

    let missing_gateway = not_found(GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE);
    let missing_hypervisor = not_found(HYPERVISOR_NOT_FOUND, HYPERVISOR_NOT_FOUND_MESSAGE);

    // (case, the routes that carry the ARN, the missing resource its kind states)
    let deleted_gateway = created_and_deleted_gateway(&router).await;
    let deleted_hypervisor = imported_and_deleted_hypervisor(&router).await;
    let rows: Vec<(String, Vec<Route>, &Refusal)> = vec![
        (
            "a gateway that was never created".to_string(),
            gateway_routes(&never_created_arn()),
            &missing_gateway,
        ),
        (
            "a gateway that was created and deleted".to_string(),
            gateway_routes(&deleted_gateway),
            &missing_gateway,
        ),
        (
            "a gateway id this service never minted".to_string(),
            gateway_routes(&arn_of("gateway", "bgw-notaMintedGatewayId")),
            &missing_gateway,
        ),
        (
            "a hypervisor that was never imported".to_string(),
            hypervisor_routes(&hypervisor_arn_in("aws", "hv-ffffffffffffff60")),
            &missing_hypervisor,
        ),
        (
            "a hypervisor that was imported and deleted".to_string(),
            hypervisor_routes(&deleted_hypervisor),
            &missing_hypervisor,
        ),
        (
            "a never-imported hypervisor in the aws-cn partition".to_string(),
            hypervisor_routes(&hypervisor_arn_in("aws-cn", "hv-ffffffffffffff61")),
            &missing_hypervisor,
        ),
        (
            "a never-imported hypervisor in the aws-us-gov partition".to_string(),
            hypervisor_routes(&hypervisor_arn_in("aws-us-gov", "hv-ffffffffffffff62")),
            &missing_hypervisor,
        ),
    ];

    let held_gateways = gateway_count(&engine);
    let held_hypervisors = hypervisor_count(&engine);
    let mut subjects: BTreeSet<&'static str> = BTreeSet::new();
    let mut outside: BTreeSet<(&'static str, &'static str)> = BTreeSet::new();

    for (case, routes, missing) in &rows {
        for route in routes {
            let case = format!("{case}, carried by {}/{}", route.operation, route.member);
            if route.role == Role::ListingFilter {
                // The filter resolves the ARN only to narrow the page, so an ARN naming no
                // record selects no machine: a served listing, and a last page at that.
                let reply = call(&router, route.operation, &route.body).await;
                assert_eq!(
                    (reply.status, page_of(&reply)),
                    (200, (0, false)),
                    "case {case:?}: a filter naming no record must serve an empty last page, \
                     got {} {:?}",
                    reply.status,
                    reply.body
                );
                outside.insert((route.operation, route.member));
                continue;
            }

            let expected = expected_for(route.role, missing);
            let reply = call(&router, route.operation, &route.body).await;
            let answer = refusal_of(&reply);
            assert_eq!(
                answer, expected,
                "case {case:?}: the answer must be the one its member's role decides, got \
                 {answer:?}"
            );
            if route.role == Role::Subject {
                subjects.insert(route.operation);
            } else {
                // The carve-outs state their own condition and never the missing record,
                // which is the half the rule over the subject class must not be read to
                // cover.
                assert_ne!(
                    &answer, *missing,
                    "case {case:?}: an ARN carried as a parameter must not be answered as a \
                     missing resource"
                );
                outside.insert((route.operation, route.member));
            }
        }
    }

    // The members outside the class are the ones driven here, and each is a member
    // this service's MODEL really declares to carry one of its ARNs — so a renamed or dropped
    // member fails here rather than leaving the rule over the subject class unbounded.
    assert_eq!(
        outside,
        BTreeSet::from([
            ("GetGateway", "GatewayArn"),
            ("ListVirtualMachines", "HypervisorArn"),
            ("StartVirtualMachinesMetadataSync", "HypervisorArn"),
            ("TestHypervisorConfiguration", "GatewayArn"),
            ("UpdateGatewaySoftwareNow", "GatewayArn"),
        ]),
        "every member whose ARN is one parameter of something else must be driven, got \
         {outside:?}"
    );
    let declared = arn_members_of_the_model();
    for (operation, member) in &outside {
        assert!(
            declared.contains(&((*operation).to_string(), (*member).to_string())),
            "case {operation}/{member}: the carve-out must be a member the model declares to \
             carry one of this service's ARNs, got {declared:?}"
        );
    }
    assert_eq!(
        subjects,
        BTreeSet::from(["GetBandwidthRateLimitSchedule", "GetHypervisor"]),
        "both kinds of ARN must also be driven through an operation the record is the subject \
         of, got {subjects:?}"
    );

    // Nothing above wrote: the records that exist still read back, and the store holds
    // exactly the records it held while the table was driven.
    let fetched_gateway = call(&router, "GetGateway", &json!({ "GatewayArn": live_gateway })).await;
    assert_eq!(
        (
            fetched_gateway.status,
            fetched_gateway.str_at("/Gateway/GatewayDisplayName")
        ),
        (200, Some("gw-live-outside-the-class")),
        "the gateway that exists must be unchanged, got {} {:?}",
        fetched_gateway.status,
        fetched_gateway.body
    );
    let fetched_hypervisor = call(
        &router,
        "GetHypervisor",
        &json!({ "HypervisorArn": live_hypervisor }),
    )
    .await;
    assert_eq!(
        (
            fetched_hypervisor.status,
            fetched_hypervisor.str_at("/Hypervisor/HypervisorArn")
        ),
        (200, Some(live_hypervisor.as_str())),
        "the hypervisor that exists must be unchanged, got {} {:?}",
        fetched_hypervisor.status,
        fetched_hypervisor.body
    );
    assert_eq!(
        (gateway_count(&engine), hypervisor_count(&engine)),
        (held_gateways, held_hypervisors),
        "no answer to an ARN naming no record may add or remove a stored record"
    );
}
