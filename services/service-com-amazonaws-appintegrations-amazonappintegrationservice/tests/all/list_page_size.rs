// SPDX-License-Identifier: CC0-1.0

//! The page size every listing of this service derives from the modelled `MaxResults`.
//!
//! All six List operations share one conversion of `MaxResults` into the number of
//! records a page holds (`state::page_size`), so this suite drives each of them in turn
//! over the same table of page sizes: whatever the resource, a page holds the number of
//! records the request asked for, or every record left when fewer remain, and reports a
//! `NextToken` exactly while records are left over.
//!
//! Every assertion goes over the wire, through the same router the emulator mounts. The
//! one exception is the two association kinds AppIntegrations publishes no create for,
//! which the harness seeds into the store the router serves from.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, SeededEventIntegrationAssociation, REGION};

/// `MaxResults` is `range 1..50` on every List operation of this service (model:
/// `smithy_query(query="operation", operation="ListApplications,ListEventIntegrations,
/// ListDataIntegrations,ListApplicationAssociations,ListEventIntegrationAssociations,
/// ListDataIntegrationAssociations")`).
const MAX_RESULTS_MIN: usize = 1;
const MAX_RESULTS_MAX: usize = 50;

/// The page a request carrying no `MaxResults` gets: the largest page the model allows,
/// which is what this service's listings fall back to.
const DEFAULT_PAGE_SIZE: usize = MAX_RESULTS_MAX;

/// How many records each listing of a resource this API creates holds for the table
/// below: more than the small page sizes it asks for, so a page that is not the last one
/// leaves a cursor behind.
const STORED: usize = 3;

/// One listing under test: the operation it answers for, the path it is bound to, the
/// output member carrying the page, and how many records it reports in all.
struct Listing {
    operation: &'static str,
    path: String,
    member: &'static str,
    stored: usize,
}

/// The first page `path` reports for `max_results`: how many records it carries and
/// whether it left a cursor behind.
async fn first_page(
    emulator: &Emulator,
    listing: &Listing,
    max_results: Option<usize>,
) -> (usize, bool) {
    let uri = match max_results {
        None => listing.path.clone(),
        Some(max) => format!("{}?maxResults={max}", listing.path),
    };
    let reply = emulator.send("GET", &uri, REGION, None).await;
    assert_eq!(
        reply.status,
        200,
        "case {} maxResults={max_results:?}: expected HTTP 200, got {} / {}",
        listing.operation,
        reply.status,
        reply.body
    );
    let page = reply
        .field(listing.member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    (page.len(), reply.string("NextToken").is_some())
}

/// Create one application and answer its `(Id, Arn)`.
async fn create_application(emulator: &Emulator, name: &str) -> (String, String) {
    let reply = emulator
        .send(
            "POST",
            "/applications",
            REGION,
            Some(json!({
                "Name": name,
                "Namespace": format!("{name}-namespace"),
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": format!("https://example.com/{name}") }
                },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateApplication {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
    (
        reply.string("Id").expect("the create reported an Id"),
        reply.string("Arn").expect("the create reported an ARN"),
    )
}

/// Create one event integration under `name`.
async fn create_event_integration(emulator: &Emulator, name: &str) {
    let reply = emulator
        .send(
            "POST",
            "/eventIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "EventBridgeBus": "default",
                "EventFilter": { "Source": format!("aws.partner/demo/{name}") },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateEventIntegration {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
}

/// Create one data integration and answer its `Id`.
async fn create_data_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "KmsKey": kms_key,
                "SourceURI": "s3://feed-bucket",
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// RULE: the page size a listing uses is the `MaxResults` the request carried, and the
/// service's one default when it carried none — so a page holds that many records, or
/// every record left where fewer remain, and a `NextToken` comes back exactly while
/// records are left over. The table's rows are the six listings of this service and,
/// per listing, the page sizes it is asked for: none at all, both published bounds of
/// `MaxResults` and a size between them that splits the stored records into pages.
#[tokio::test]
async fn every_listing_takes_its_page_size_from_the_same_max_results_conversion() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    let mut applications = Vec::new();
    let mut data_integrations = Vec::new();
    for index in 0..STORED {
        applications.push(create_application(&emulator, &format!("paged-app-{index}")).await);
        create_event_integration(&emulator, &format!("paged-integration-{index}")).await;
        let feed_name = format!("paged-feed-{index}");
        data_integrations.push(create_data_integration(&emulator, &kms_key, &feed_name).await);
    }
    let (application_id, application_arn) = applications[0].clone();

    // The two association kinds this API publishes no create for come into being on the
    // client's side, so the harness puts them in the store the router serves from.
    let client_ids: Vec<String> = (0..STORED).map(|index| format!("client-{index}")).collect();
    emulator.seed_application_associations(&application_id, &application_arn, &client_ids);
    let event_associations: Vec<SeededEventIntegrationAssociation> = client_ids
        .iter()
        .map(|client_id| {
            (
                Some(client_id.clone()),
                Some(format!("rule-{client_id}")),
                BTreeMap::new(),
            )
        })
        .collect();
    emulator.seed_event_integration_associations("paged-integration-0", &event_associations);

    // A data integration takes ONE association, so that listing reports a single record;
    // the rule still holds there, with every page size reporting the one record and no
    // cursor.
    let associated = emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            REGION,
            Some(json!({ "ClientId": "paged-client" })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "CreateDataIntegrationAssociation must succeed so that listing has a record, got {} / {}",
        associated.status, associated.body
    );

    let listings = [
        Listing {
            operation: "ListApplications",
            path: "/applications".to_string(),
            member: "Applications",
            stored: STORED,
        },
        Listing {
            operation: "ListEventIntegrations",
            path: "/eventIntegrations".to_string(),
            member: "EventIntegrations",
            stored: STORED,
        },
        Listing {
            operation: "ListDataIntegrations",
            path: "/dataIntegrations".to_string(),
            member: "DataIntegrations",
            stored: STORED,
        },
        Listing {
            operation: "ListApplicationAssociations",
            path: format!("/applications/{}/associations", encode_label(&application_id)),
            member: "ApplicationAssociations",
            stored: STORED,
        },
        Listing {
            operation: "ListEventIntegrationAssociations",
            path: "/eventIntegrations/paged-integration-0/associations".to_string(),
            member: "EventIntegrationAssociations",
            stored: STORED,
        },
        Listing {
            operation: "ListDataIntegrationAssociations",
            path: format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            member: "DataIntegrationAssociations",
            stored: 1,
        },
    ];

    for listing in &listings {
        for max_results in [None, Some(MAX_RESULTS_MIN), Some(2), Some(MAX_RESULTS_MAX)] {
            let asked = max_results.unwrap_or(DEFAULT_PAGE_SIZE);
            let expected = asked.min(listing.stored);
            let (reported, carried_token) = first_page(&emulator, listing, max_results).await;
            assert_eq!(
                reported, expected,
                "case {} maxResults={max_results:?}: expected a page of {expected} of the {} \
                 stored, got {reported}",
                listing.operation, listing.stored
            );
            assert_eq!(
                carried_token,
                listing.stored > expected,
                "case {} maxResults={max_results:?}: expected a NextToken only while records \
                 are left over ({} stored, {expected} reported), got {carried_token}",
                listing.operation,
                listing.stored
            );
        }
    }
}

/// RULE: the default the shared conversion falls back to is ONE page size — the maximum
/// the modelled `MaxResults` range allows — for every listing of this service, so a
/// request carrying no `MaxResults` gets that many records whatever the resource, every
/// record where the listing holds fewer, and a cursor exactly while records are left
/// over. The table's rows are all six listings: the five whose store this case fills one
/// record past the default, and the data integration association listing, which this
/// service lets hold a single record at most ("You cannot create a DataIntegration
/// association for a DataIntegration that has been previously associated").
#[tokio::test]
async fn every_listing_with_no_max_results_stops_at_the_shared_default_page_size() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;
    let stored = DEFAULT_PAGE_SIZE + 1;

    let mut applications = Vec::new();
    let mut data_integrations = Vec::new();
    for index in 0..stored {
        applications.push(create_application(&emulator, &format!("default-app-{index:03}")).await);
        create_event_integration(&emulator, &format!("default-integration-{index:03}")).await;
        let feed_name = format!("default-feed-{index:03}");
        data_integrations.push(create_data_integration(&emulator, &kms_key, &feed_name).await);
    }
    let (application_id, application_arn) = applications[0].clone();

    // The two association kinds this API publishes no create for come into being on the
    // client's side, so the harness puts them in the store the router serves from.
    let client_ids: Vec<String> = (0..stored).map(|index| format!("client-{index:03}")).collect();
    emulator.seed_application_associations(&application_id, &application_arn, &client_ids);
    let event_associations: Vec<SeededEventIntegrationAssociation> = client_ids
        .iter()
        .map(|client_id| {
            (
                Some(client_id.clone()),
                Some(format!("rule-{client_id}")),
                BTreeMap::new(),
            )
        })
        .collect();
    emulator.seed_event_integration_associations("default-integration-000", &event_associations);

    let associated = emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            REGION,
            Some(json!({ "ClientId": "default-client" })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "CreateDataIntegrationAssociation must succeed so that listing has a record, got {} / {}",
        associated.status, associated.body
    );

    for listing in [
        Listing {
            operation: "ListApplications",
            path: "/applications".to_string(),
            member: "Applications",
            stored,
        },
        Listing {
            operation: "ListEventIntegrations",
            path: "/eventIntegrations".to_string(),
            member: "EventIntegrations",
            stored,
        },
        Listing {
            operation: "ListDataIntegrations",
            path: "/dataIntegrations".to_string(),
            member: "DataIntegrations",
            stored,
        },
        Listing {
            operation: "ListApplicationAssociations",
            path: format!("/applications/{}/associations", encode_label(&application_id)),
            member: "ApplicationAssociations",
            stored,
        },
        Listing {
            operation: "ListEventIntegrationAssociations",
            path: "/eventIntegrations/default-integration-000/associations".to_string(),
            member: "EventIntegrationAssociations",
            stored,
        },
        Listing {
            operation: "ListDataIntegrationAssociations",
            path: format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            member: "DataIntegrationAssociations",
            stored: 1,
        },
    ] {
        let expected = DEFAULT_PAGE_SIZE.min(listing.stored);
        let (reported, carried_token) = first_page(&emulator, &listing, None).await;
        assert_eq!(
            reported, expected,
            "case {}: expected a page of {expected} of the {} stored with no maxResults asked \
             for, got {reported}",
            listing.operation, listing.stored
        );
        assert_eq!(
            carried_token,
            listing.stored > expected,
            "case {}: expected a NextToken only while records are left over ({} stored, \
             {expected} reported), got {carried_token}",
            listing.operation,
            listing.stored
        );
    }
}
