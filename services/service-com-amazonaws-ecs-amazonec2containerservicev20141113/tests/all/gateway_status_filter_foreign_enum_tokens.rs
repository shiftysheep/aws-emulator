// SPDX-License-Identifier: CC0-1.0

//! WHICH tokens a gateway listing's `status` filter admits, spanned over every status enum this
//! API publishes.
//!
//! The rule under test, for the listings of this surface whose `status` filter is a list of that
//! listing's own status enum (`smithy_query(query="operation",operation="ListGateways,\
//! ListGatewayRoutes,ListGatewayClusterAssociations")`):
//!
//! > **A `status` filter admits exactly the tokens the listing's OWN enum publishes.** A token
//! > that is a real status of another resource of this API — a task's desired status, a container
//! > instance's, a task definition's, a service deployment's, a capacity provider's, or a status
//! > of a sibling gateway listing — names no status the filtered resource is ever in, so the
//! > request is refused with `ClientException` (HTTP 400) and `Invalid status filter value: <the
//! > token>`, while every token its own enum publishes is served.
//!
//! The two sibling suites span the other halves of the same rule: [`crate::list_status_filter_sets`]
//! that the filter names a SET (so repetition and length do not decide what it selects), and
//! [`crate::gateway_status_filter_entry_positions`] that the POSITION of the judged entry does not
//! matter. This suite holds the filter to ONE entry and varies the TOKEN instead, over the whole
//! catalog of statuses this API publishes — so a listing that admitted a token because some other
//! resource of the service is in it, or refused one its own enum publishes, fails here.
//!
//! The second test pins the other variable of the refusal: the token is reported VERBATIM as the
//! request spelled it, whatever form it took.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct.

use crate::ecs_wire::refusal;
use crate::list_status_filter_sets::{
    filter, gateway_environment, selected, ASSOCIATION_STATUSES, GATEWAY_ROUTE_STATUSES,
    GATEWAY_STATUSES,
};

/// The modelled error this surface answers a `status` filter it will not filter by with
/// (`smithy_query(query="operation",operation="ListGateways")`: `ClientException`, `errorKind`
/// client, `httpError` 400).
const CLIENT_EXCEPTION: &str = "ClientException";

/// One listing of this surface: the operation, the member its page is reported under, the statuses
/// its own enum publishes, the status the one resource the environment holds for it is in, and how
/// many resources it holds in that status (no gateway route is created, so the route listing
/// reports none whatever the filter says — its rows pin that the filter is SERVED).
struct Listing {
    operation: &'static str,
    member: &'static str,
    published: &'static [&'static str],
    held: &'static str,
    held_count: usize,
}

const LISTINGS: [Listing; 3] = [
    Listing {
        operation: "ListGateways",
        member: "gateways",
        published: &GATEWAY_STATUSES,
        held: "ACTIVE",
        held_count: 1,
    },
    Listing {
        operation: "ListGatewayRoutes",
        member: "gatewayRoutes",
        published: &GATEWAY_ROUTE_STATUSES,
        held: "ACTIVE",
        held_count: 0,
    },
    Listing {
        operation: "ListGatewayClusterAssociations",
        member: "gatewayClusterAssociations",
        published: &ASSOCIATION_STATUSES,
        held: "ACTIVE",
        held_count: 1,
    },
];

/// Every status enum this API publishes, each with the values the model states for it — the three
/// of the gateway surface first, then the statuses of the service's OTHER resources
/// (`smithy_query(query="shape",shape="GatewayStatus,GatewayRouteStatus,\
/// GatewayClusterAssociationStatus,DesiredStatus,ContainerInstanceStatus,TaskDefinitionStatus,\
/// TaskDefinitionFamilyStatus,ServiceDeploymentStatus,CapacityProviderStatus")`).
///
/// Several of these sets overlap — `ACTIVE` belongs to most of them and `DELETE_IN_PROGRESS` to a
/// task definition as well as to a gateway route — which is the point: what a listing admits is
/// decided by its OWN enum and by nothing else this API publishes.
const STATUS_ENUMS: [(&str, &[&str]); 9] = [
    ("GatewayStatus", &GATEWAY_STATUSES),
    ("GatewayRouteStatus", &GATEWAY_ROUTE_STATUSES),
    ("GatewayClusterAssociationStatus", &ASSOCIATION_STATUSES),
    ("DesiredStatus", &["RUNNING", "PENDING", "STOPPED"]),
    (
        "ContainerInstanceStatus",
        &[
            "ACTIVE",
            "DRAINING",
            "REGISTERING",
            "DEREGISTERING",
            "REGISTRATION_FAILED",
        ],
    ),
    (
        "TaskDefinitionStatus",
        &["ACTIVE", "INACTIVE", "DELETE_IN_PROGRESS"],
    ),
    ("TaskDefinitionFamilyStatus", &["ACTIVE", "INACTIVE", "ALL"]),
    (
        "ServiceDeploymentStatus",
        &[
            "PENDING",
            "SUCCESSFUL",
            "STOPPED",
            "STOP_REQUESTED",
            "IN_PROGRESS",
            "ROLLBACK_REQUESTED",
            "ROLLBACK_IN_PROGRESS",
            "ROLLBACK_SUCCESSFUL",
            "ROLLBACK_FAILED",
        ],
    ),
    (
        "CapacityProviderStatus",
        &["PROVISIONING", "ACTIVE", "DEPROVISIONING", "INACTIVE"],
    ),
];

/// Those values as a catalog of distinct tokens, each paired with the first enum above that
/// publishes it (which is what a row is named after; a token several enums publish is still one
/// token to send).
fn status_token_catalog() -> Vec<(&'static str, &'static str)> {
    let mut catalog: Vec<(&'static str, &'static str)> = Vec::new();
    for (enum_name, tokens) in STATUS_ENUMS {
        for &token in tokens {
            if !catalog.iter().any(|(seen, _)| *seen == token) {
                catalog.push((token, enum_name));
            }
        }
    }
    catalog
}

#[tokio::test]
async fn a_gateway_listing_admits_exactly_the_status_tokens_its_own_enum_publishes() {
    let case = "status tokens drawn from every enum of this API";
    let router = gateway_environment(case).await;

    let catalog = status_token_catalog();
    assert!(
        catalog.iter().any(|(token, _)| *token == "RUNNING"),
        "case {case:?}: expected the catalog to carry a status of another resource of this API, \
         got {catalog:?}"
    );

    for listing in &LISTINGS {
        for &(token, origin) in &catalog {
            let row = format!("{}: {origin}'s {token:?}", listing.operation);
            if listing.published.contains(&token) {
                // A token its own enum publishes is SERVED: the resource the environment holds is
                // in exactly one status, so the filter selects it when it names that status and
                // selects nothing when it names another — either way the listing answers.
                let expected = if token == listing.held {
                    listing.held_count
                } else {
                    0
                };
                assert_eq!(
                    selected(
                        &router,
                        listing.operation,
                        listing.member,
                        filter(&[token]),
                        &row,
                    )
                    .await,
                    expected,
                    "case {row:?}: expected the published status {token:?} to be served and to \
                     select {expected} resource(s)"
                );
            } else {
                // A token its own enum does NOT publish names no status this resource is ever in,
                // however real a status it is elsewhere in this API.
                let (code, message) =
                    refusal(&router, listing.operation, filter(&[token]), &row).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (
                        CLIENT_EXCEPTION,
                        format!("Invalid status filter value: {token}").as_str()
                    ),
                    "case {row:?}: expected {token:?} to be refused by {}, got {code} with \
                     {message:?}",
                    listing.operation
                );
            }
        }
    }
}

#[tokio::test]
async fn the_refusal_reports_the_rejected_token_as_the_request_spelled_it() {
    let case = "the token the refusal reports";
    let router = gateway_environment(case).await;

    // The fixed sentence carries ONE variable part — the token the request sent — so every form a
    // client can put in the member comes back unchanged: padding, case, punctuation a caller used
    // to join several statuses into one entry, a token of unusual length, and one that spells
    // nothing at all.
    let long_token = "A".repeat(256);
    let joined = GATEWAY_STATUSES.join(",");
    let forms: [(&str, &str); 11] = [
        ("a published status with a leading space", " ACTIVE"),
        ("a published status with a trailing space", "ACTIVE "),
        ("a published status lower-cased", "active"),
        ("a published status in mixed case", "Active"),
        ("several statuses joined into one entry", joined.as_str()),
        ("a token carrying punctuation", "ACTIVE-1"),
        ("a token of 256 characters", long_token.as_str()),
        ("a token that spells nothing", ""),
        // A token carrying a serializer metacharacter: the refusal is a structured document, so
        // the token travels as DATA in it and comes back as it was sent rather than breaking the
        // envelope the harness parses.
        ("a token carrying a double quote", "AC\"TIVE"),
        ("a token carrying a backslash and a newline", "ACTIVE\\\n"),
        ("a token carrying markup metacharacters", "<ACTIVE & MORE>"),
    ];

    for listing in &LISTINGS {
        for (shape, token) in forms {
            let row = format!("{}: {shape}", listing.operation);
            let (code, message) = refusal(&router, listing.operation, filter(&[token]), &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    CLIENT_EXCEPTION,
                    format!("Invalid status filter value: {token}").as_str()
                ),
                "case {row:?}: expected the refusal to report {token:?} verbatim, got {code} with \
                 {message:?}"
            );
        }
    }
}
