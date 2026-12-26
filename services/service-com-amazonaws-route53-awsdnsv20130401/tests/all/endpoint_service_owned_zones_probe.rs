// SPDX-License-Identifier: CC0-1.0

//! What a caller may READ of the private hosted zones an Amazon Web Services SERVICE owns in its
//! VPC — the zones an interface VPC endpoint with private DNS gives it — probed from the caller's
//! own side, beside a private hosted zone of its own in the same VPC.
//!
//! The rule under test: a zone the account does not own is not its to read. `GetHostedZone` and
//! `ListResourceRecordSets` addressed at a service-owned zone are refused `AccessDenied`
//! (HTTP 403) naming the zone the request addressed, while the caller's OWN private hosted zone
//! in the same VPC is listed with its owning account and reads back through both operations —
//! "regardless of which Amazon Web Services account or Amazon Web Services service owns the hosted
//! zones … If there is a value for OwningAccount, there is no value for OwningService, and vice
//! versa" (`ListHostedZonesByVPC`). The probe spans BOTH reads over BOTH kinds of zone in one VPC,
//! so a refusal that caught the caller's own zone, or a read that served a service's, fails here.
//!
//! The VPC, its endpoint and the listing come from the sibling suite's harness
//! ([`crate::endpoint_service_owned_zones`]), which drives Amazon EC2 over the `ec2Query` wire and
//! Route 53 over the restXml wire its clients speak.

use crate::endpoint_service_owned_zones::{
    interface_endpoint, mounted, network, service_owned, zones_once, REGION,
};
use crate::hosted_zone_records::{call, create_zone_body};

/// RULE: a hosted zone a service owns is refused to this account's reads with `AccessDenied`,
/// while the account's own private zone in the same VPC is listed with its owning account and
/// reads back.
#[tokio::test]
async fn a_service_owned_zone_is_refused_while_the_callers_own_zone_reads_back() {
    let case = "an endpoint's service-owned zone beside the caller's own";
    let router = mounted();
    let built = network(case, &router, "10.40").await;
    let _ = interface_endpoint(
        case,
        &router,
        &built,
        "com.amazonaws.us-west-2.sqs",
        true,
        true,
    )
    .await;
    let listed = zones_once(case, &router, &built.vpc_id, |listed| {
        !service_owned(listed).is_empty()
    })
    .await;

    // The caller's own private hosted zone in the SAME VPC.
    let own = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            "service-owned-zone-neighbour.internal",
            "service-owned-zone-neighbour",
            &format!(
                "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                 <VPC><VPCRegion>{REGION}</VPCRegion><VPCId>{}</VPCId></VPC>",
                built.vpc_id
            ),
        ),
    )
    .await;
    assert_eq!(
        own.status, 201,
        "case {case:?}: creating the caller's own private zone: expected 201, got {} with body {}",
        own.status, own.body
    );
    let own_id = own
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("case {case:?}: no HostedZone/Id in {}", own.body))
        .trim_start_matches("/hostedzone/")
        .to_string();

    // Both kinds are listed for the VPC, each with the owner it has.
    let listed = zones_once(case, &router, &built.vpc_id, |now| {
        now.len() == listed.len() + 1
    })
    .await;
    let own_summary = listed
        .iter()
        .find(|zone| zone.id == own_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the caller's own zone must be listed: {listed:?}")
        });
    assert!(
        own_summary.owning_account.is_some() && own_summary.owning_service.is_none(),
        "case {case:?}: expected the caller's own zone to carry its owning account alone, got \
         {own_summary:?}"
    );

    // Every read of a zone the service owns is refused; every read of the caller's own is served.
    for zone in &listed {
        let service_owned = zone.owning_service.is_some();
        for (operation, uri) in [
            (
                "GetHostedZone",
                format!("/2013-04-01/hostedzone/{}", zone.id),
            ),
            (
                "ListResourceRecordSets",
                format!("/2013-04-01/hostedzone/{}/rrset", zone.id),
            ),
        ] {
            let reply = call(&router, "GET", &uri, "").await;
            if service_owned {
                assert_eq!(
                    reply.status, 403,
                    "case {case:?}: {operation} on the service-owned zone {}: expected HTTP 403, \
                     got {} with body {}",
                    zone.name, reply.status, reply.body
                );
                assert_eq!(
                    reply.error_code(),
                    "AccessDenied",
                    "case {case:?}: {operation} on the service-owned zone {}: expected \
                     AccessDenied, got body {}",
                    zone.name,
                    reply.body
                );
                assert!(
                    reply.body.contains(&zone.id),
                    "case {case:?}: {operation}: expected the refusal to name the zone {}, got \
                     body {}",
                    zone.id,
                    reply.body
                );
            } else {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: {operation} on the caller's own zone {}: expected HTTP 200, \
                     got {} with body {}",
                    zone.name, reply.status, reply.body
                );
            }
        }
    }
}
