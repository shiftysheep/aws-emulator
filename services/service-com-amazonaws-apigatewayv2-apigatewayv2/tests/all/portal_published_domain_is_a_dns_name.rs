// SPDX-License-Identifier: CC0-1.0

//! The published default domain is a DNS NAME — and a name is an address only because something
//! resolves it: this emulator records the name a portal publishes as an address it answers at,
//! and withdraws that record when the portal is deleted.
//!
//! The rule, one level above the recorded cases that filed the issue (a `CreatePortal`, a
//! `GetPortal` and an `UpdatePortal` whose `endpointConfiguration.portalDefaultDomainName` was
//! asserted by shape, and whose actual value was the `host:port` of the socket the site is served
//! on):
//!
//! > A member that publishes a service-GENERATED DOMAIN NAME for a resource's own endpoint
//! > carries a NAME — dot-separated labels, no port — and a name is only an address because
//! > something resolves it, so the service that publishes one RECORDS it as an address this
//! > emulator answers at (`service_common::published_data_planes`, where a resolver of this
//! > emulator reads what an alias or a `CNAME` pointed at the value resolves to). The record's
//! > life is the RESOURCE's: it is written when the resource is created and withdrawn when the
//! > resource is deleted, so a name nothing of this account holds any more resolves to nothing
//! > and the site it stood for is served no longer. Here the member is
//! > `EndpointConfigurationResponse$PortalDefaultDomainName`, "the portal default domain name.
//! > This domain name is generated and managed by API Gateway", `@required` and typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`).
//!
//! What the sibling suites span: that every reader reports that one name, that it is a name and
//! never an authority, and that this service answers a request stating it are
//! `portal_domain_name_is_not_an_authority`'s; the site a consumer fetches there is
//! `portal_default_domain_is_dialable`'s. Asserted HERE is only what those cannot see: the
//! engine-wide record behind the name, and the DELETE that releases it.
//!
//! The rows span what the rule generalises over: how many portals the account holds when one of
//! them is deleted (two, three), which of them is deleted (the first created, the last), and the
//! `EndpointConfigurationRequest` alternative each portal is created with (API Gateway's own
//! default domain, and a domain the account brought with the certificate covering it).
//!
//! Nothing here is timed and nothing reads the clock: a delete takes a portal's publication down
//! from the instant it is ACCEPTED, so no build has to come due for these assertions to hold.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator_with_engine};
use crate::portal_lifecycle::{assert_announced_default_domain, portal_content};

/// The service recorded as answering at an address this emulator published: this service's own
/// signing name, the key this emulator's front door routes a request to such an address by —
/// the crate's own constant, so the expectation reads the spelling the handlers record.
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::ARN_SERVICE;

/// One row: how many portals the account holds, which of them the delete takes away, and the
/// endpoint configuration each portal is created with.
struct Row {
    case: &'static str,
    portals: usize,
    deleted: usize,
    endpoint_configuration: fn() -> Value,
}

/// API Gateway's own generated domain: the alternative that brings nothing of the account's.
fn default_domain() -> Value {
    json!({ "none": {} })
}

/// A domain the account brought with the certificate that covers it: the other alternative,
/// whose two `AcmManaged` members are both required. The generated default domain is published
/// beside it, so a portal that brought a domain records one too.
fn brought_domain() -> Value {
    json!({
        "acmManaged": {
            "domainName": "developers.example.com",
            "certificateArn": "arn:aws:acm:us-west-2:000000000000:certificate/\
                               11111111-2222-3333-4444-555555555555"
        }
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two portals on the default domain, the first created deleted",
            portals: 2,
            deleted: 0,
            endpoint_configuration: default_domain,
        },
        Row {
            case: "three portals on the default domain, the last created deleted",
            portals: 3,
            deleted: 2,
            endpoint_configuration: default_domain,
        },
        Row {
            case: "two portals that brought a domain of the account's own, the second deleted",
            portals: 2,
            deleted: 1,
            endpoint_configuration: brought_domain,
        },
    ]
}

/// The service this emulator records as answering at `address`, or `None` for an address it has
/// published nothing at — the register a resolver of this emulator reads.
fn answering_service(engine: &Arc<engine::InMemoryEngine>, address: &str) -> Option<String> {
    ::service_common::published_data_planes::PublishedPlanes::of(&**engine)
        .expect("the engine vends the register of announced addresses")
        .answering_service(address)
}

/// Create one portal of `row` and answer `(its id, the default domain it published)`.
async fn portal_of_row(
    emulator: &MultiServiceRouter,
    row: &Row,
    index: usize,
) -> (String, String) {
    let case = row.case;
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": (row.endpoint_configuration)(),
            "portalContent": portal_content(&format!("Announced Portal {index}"))
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
    );
    let portal_id = as_str(&created, "portalId");
    let published = as_str(
        created
            .get("endpointConfiguration")
            .unwrap_or(&Value::Null),
        "portalDefaultDomainName",
    );
    assert_announced_default_domain(&format!("{case}: CreatePortal"), &published, &portal_id);
    (portal_id, published)
}

/// RULE: the name a portal publishes is recorded as an address this emulator answers at for as
/// long as the account holds that portal — and `DeletePortal` withdraws that record, leaving the
/// names of the portals it still holds exactly as they were.
#[tokio::test]
async fn the_published_name_is_recorded_while_the_portal_is_held_and_withdrawn_by_the_delete() {
    for row in rows() {
        let case = row.case;
        let (emulator, engine) = emulator_with_engine();

        let mut portals: Vec<(String, String)> = Vec::new();
        for index in 0..row.portals {
            portals.push(portal_of_row(&emulator, &row, index).await);
        }

        // Every portal the account holds has its own name recorded as an address this emulator
        // answers at, which is what a resolver reads to send a record pointed at it here.
        for (portal_id, published) in &portals {
            let answering = answering_service(&engine, published);
            assert_eq!(
                answering.as_deref(),
                Some(SERVED_BY),
                "case {case:?}: expected the name portal {portal_id} publishes to be recorded \
                 as an address this emulator answers at, got {answering:?} for {published:?}"
            );
        }

        let (gone_id, gone_name) = portals
            .get(row.deleted)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the row names a portal it created"));
        let (status, body) = call(
            &emulator,
            "DELETE",
            &format!("/v2/portals/{gone_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 from DeletePortal, got {status} {body}"
        );

        // The deleted portal's name answers for nothing: the record is released with the portal,
        // so a resolver asked about it is told about no plane of this emulator at all.
        let answering = answering_service(&engine, &gone_name);
        assert_eq!(
            answering, None,
            "case {case:?}: expected the name of the deleted portal {gone_id} to be withdrawn, \
             got {answering:?} for {gone_name:?}"
        );

        // And every portal the account still holds keeps its own record: the withdrawal is the
        // deleted portal's, not the account's.
        for (portal_id, published) in portals.iter().filter(|(id, _)| id != &gone_id) {
            let answering = answering_service(&engine, published);
            assert_eq!(
                answering.as_deref(),
                Some(SERVED_BY),
                "case {case:?}: expected portal {portal_id} to keep the record behind \
                 {published:?}, got {answering:?}"
            );
        }
    }
}
