// SPDX-License-Identifier: CC0-1.0

//! What an `UpdatePortal` writes to the DOMAIN CONFIGURATION of a portal, driven through
//! the same router the emulator serves with.
//!
//! The rule under test, stated by this service's own model: `UpdatePortal` changes "only
//! the fields supplied in the request" (`smithy_query(query="doc", shape="UpdatePortal")`),
//! and `endpointConfiguration` is a union where "exactly one of the members is set: `none`
//! for no custom domain, or `acmManaged` to bring a domain + ACM certificate"
//! (`smithy_query(query="shape", shape="EndpointConfigurationRequest")`) — so a supplied
//! alternative REPLACES the stored one whole, `domainName` and `certificateArn` being
//! "absent if the portal has no custom domain"
//! (`smithy_query(query="shape", shape="EndpointConfigurationResponse")`), while the two
//! values the SERVICE assigns — `portalDefaultDomainName` and `portalDomainHostedZoneId`,
//! both `@required` — are never the request's and stand for the life of the portal.
//!
//! The table spans the transitions the union admits rather than one request: the default
//! domain taking on a custom one, one custom domain replaced by another, a custom domain
//! given up, the default domain reaffirmed, and an update that names no endpoint
//! configuration at all.

use serde_json::{json, Value};

use crate::product_harness::{
    no_custom_domain, portal_create_request, Answer, Emulator, ACCOUNT_ID, REGION,
};

/// The `acmManaged` alternative over `domain_name`, with a certificate ARN of this
/// account in the form `CertificateArn`'s pattern admits
/// (`smithy_query(query="shape", shape="EndpointConfigurationResponse")`).
fn acm_managed(domain_name: &str, certificate_id: &str) -> Value {
    json!({"acmManaged": {
        "domainName": domain_name,
        "certificateArn": certificate_arn(certificate_id),
    }})
}

fn certificate_arn(certificate_id: &str) -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT_ID}:certificate/{certificate_id}")
}

/// One row of the table: the configuration the portal is created on, the `UpdatePortal`
/// request, and the custom domain the portal must report afterwards (`Value::Null` for a
/// portal with no custom domain).
struct EndpointCase {
    case: &'static str,
    created_on: fn() -> Value,
    request: fn() -> Value,
    expected_domain_name: fn() -> Value,
    expected_certificate_arn: fn() -> Value,
}

/// The custom domain members of one `endpointConfiguration`.
fn custom_domain_of(configuration: &Value) -> (Value, Value) {
    (
        configuration
            .get("domainName")
            .cloned()
            .unwrap_or(Value::Null),
        configuration
            .get("certificateArn")
            .cloned()
            .unwrap_or(Value::Null),
    )
}

/// The `endpointConfiguration` of `portal_id` as `ListPortals` reports it.
async fn listed_endpoint_configuration(emulator: &Emulator, portal_id: &str) -> Value {
    let listed = emulator.list_portals("").await;
    assert_eq!(
        listed.status, 200,
        "ListPortals must answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed
        .items()
        .iter()
        .find(|item| item["portalId"].as_str() == Some(portal_id))
        .map(|item| item["endpointConfiguration"].clone())
        .unwrap_or(Value::Null)
}

/// Create the portal of `row` and answer the create's answer and the `portalId`.
async fn portal_from(emulator: &Emulator, case: &str, request: &Value) -> (Answer, String) {
    let created = emulator.create_portal(request).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePortal must answer 201, got {} with {:?}",
        created.status, created.body
    );
    let portal_id = created.string("portalId").to_string();
    (created, portal_id)
}

/// An `UpdatePortal` replaces the domain configuration with the union alternative the
/// request supplied, leaves it standing when the request supplies none, and never moves
/// the default domain and hosted zone the service assigned — and every reader of the
/// portal reports the one record the update wrote.
#[tokio::test]
async fn an_update_replaces_the_endpoint_configuration_it_supplies_and_keeps_the_assigned_domain() {
    let rows = [
        EndpointCase {
            case: "the default domain takes on a custom one",
            created_on: no_custom_domain,
            request: || json!({"endpointConfiguration": acm_managed("docs.example.test", "0c1b2a3d-4e5f-6071-8293-a4b5c6d7e8f9")}),
            expected_domain_name: || json!("docs.example.test"),
            expected_certificate_arn: || json!(certificate_arn("0c1b2a3d-4e5f-6071-8293-a4b5c6d7e8f9")),
        },
        EndpointCase {
            case: "one custom domain is replaced by another",
            created_on: || acm_managed("first.example.test", "11112222-3333-4444-5555-666677778888"),
            request: || json!({"endpointConfiguration": acm_managed("second.example.test", "99990000-1111-2222-3333-444455556666")}),
            expected_domain_name: || json!("second.example.test"),
            expected_certificate_arn: || json!(certificate_arn("99990000-1111-2222-3333-444455556666")),
        },
        EndpointCase {
            case: "a custom domain is given up",
            created_on: || acm_managed("leaving.example.test", "aaaabbbb-cccc-dddd-eeee-ffff00001111"),
            request: || json!({"endpointConfiguration": no_custom_domain()}),
            expected_domain_name: || Value::Null,
            expected_certificate_arn: || Value::Null,
        },
        EndpointCase {
            case: "the default domain is reaffirmed",
            created_on: no_custom_domain,
            request: || json!({"endpointConfiguration": no_custom_domain()}),
            expected_domain_name: || Value::Null,
            expected_certificate_arn: || Value::Null,
        },
        EndpointCase {
            case: "an update naming no endpoint configuration leaves the custom domain",
            created_on: || acm_managed("standing.example.test", "12340000-5678-9abc-def0-123456789abc"),
            request: || json!({"rumAppMonitorName": "portal-monitor"}),
            expected_domain_name: || json!("standing.example.test"),
            expected_certificate_arn: || json!(certificate_arn("12340000-5678-9abc-def0-123456789abc")),
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let (created, portal_id) = portal_from(
            &emulator,
            row.case,
            &portal_create_request("endpoint portal", None, (row.created_on)()),
        )
        .await;

        let updated = emulator.update_portal(&portal_id, &(row.request)()).await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePortal must answer 200, got {} with {:?}",
            row.case, updated.status, updated.body
        );

        let expected = ((row.expected_domain_name)(), (row.expected_certificate_arn)());
        let read = emulator.get_portal(&portal_id).await;
        let listed = listed_endpoint_configuration(&emulator, &portal_id).await;
        for (reader, answered) in [
            (
                "UpdatePortal",
                custom_domain_of(&updated.body["endpointConfiguration"]),
            ),
            (
                "GetPortal",
                custom_domain_of(&read.body["endpointConfiguration"]),
            ),
            ("ListPortals", custom_domain_of(&listed)),
        ] {
            assert_eq!(
                answered, expected,
                "case {:?}: {reader} must report the custom domain the update settled, \
                 expected {expected:?}, got {answered:?}",
                row.case
            );
        }

        // The two values the service assigns are the create's, whatever the update brought,
        // and both are reported because the model makes them required.
        for member in ["portalDefaultDomainName", "portalDomainHostedZoneId"] {
            let assigned = created.body["endpointConfiguration"][member].clone();
            assert!(
                assigned.as_str().is_some_and(|value| !value.is_empty()),
                "case {:?}: the create must assign a {member}, got {assigned:?}",
                row.case
            );
            for (reader, answered) in [
                (
                    "UpdatePortal",
                    updated.body["endpointConfiguration"][member].clone(),
                ),
                ("GetPortal", read.body["endpointConfiguration"][member].clone()),
                ("ListPortals", listed[member].clone()),
            ] {
                assert_eq!(
                    answered, assigned,
                    "case {:?}: {reader} must keep the {member} the create assigned, \
                     expected {assigned:?}, got {answered:?}",
                    row.case
                );
            }
        }
    }
}
