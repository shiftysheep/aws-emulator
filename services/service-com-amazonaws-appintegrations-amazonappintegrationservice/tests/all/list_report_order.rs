// SPDX-License-Identifier: CC0-1.0

//! The order a paginated listing of this service reports its page in.
//!
//! Every listing walks its store ascending by the key each record is held under — the id
//! this service minted for the resource, or the name an event integration is addressed
//! and stored by — so the sequence is the same on every call and continues across pages.
//! That key carries no creation instant, so the reported order is NOT an order over when
//! the records were created: records created in an order that is neither the ascending
//! key order nor its reverse still read back ascending.
//!
//! Every assertion goes over the wire, through the same router the emulator mounts. The
//! one exception is the two association kinds AppIntegrations publishes no create for,
//! which a case puts into the store the router serves from.

use serde_json::{json, Value};
use service_com_amazonaws_appintegrations_amazonappintegrationservice::state::{
    application_association_arn, ApplicationAssociationRecord,
};

use super::harness::{encode_label, Emulator, SeededEventIntegrationAssociation, REGION};

/// One listing under test: the operation it answers for, the path it is bound to, the
/// output member carrying the page, the member of a reported entry that names the record,
/// whether that member is an ARN whose last segment is the store key, and the store keys
/// of its records in the order the case brought them into being.
struct Listing {
    label: String,
    path: String,
    member: &'static str,
    key_member: &'static str,
    key_is_arn_suffix: bool,
    created_order: Vec<String>,
}

impl Listing {
    /// The store keys in ascending order — the sequence the walk reports.
    fn ascending(&self) -> Vec<String> {
        let mut keys = self.created_order.clone();
        keys.sort();
        keys
    }
}

/// The store keys `listing` reports, in the order it reports them, following its own
/// cursors to the end. `max_results` of `None` asks for no `MaxResults` at all.
async fn reported_keys(
    emulator: &Emulator,
    listing: &Listing,
    max_results: Option<i64>,
) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut query = Vec::new();
        if let Some(max) = max_results {
            query.push(format!("maxResults={max}"));
        }
        if let Some(cursor) = &token {
            query.push(format!("nextToken={cursor}"));
        }
        let uri = if query.is_empty() {
            listing.path.clone()
        } else {
            format!("{}?{}", listing.path, query.join("&"))
        };
        let reply = emulator.send("GET", &uri, REGION, None).await;
        assert_eq!(
            reply.status,
            200,
            "case {} / maxResults={max_results:?}: expected HTTP 200, got {} / {}",
            listing.label,
            reply.status,
            reply.body
        );
        for entry in reply
            .field(listing.member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let value = entry
                .get(listing.key_member)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {}: expected every entry to report {}, got {entry}",
                        listing.label, listing.key_member
                    )
                })
                .to_string();
            reported.push(if listing.key_is_arn_suffix {
                value
                    .split('/')
                    .next_back()
                    .unwrap_or(value.as_str())
                    .to_string()
            } else {
                value
            });
        }
        pages += 1;
        assert!(
            pages <= listing.created_order.len() + 1,
            "case {} / maxResults={max_results:?}: expected the cursors to run out after at \
             most {} pages, still reporting {reported:?}",
            listing.label,
            listing.created_order.len() + 1
        );
        match reply.string("NextToken") {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    reported
}

/// Create one application of `application_type` and answer its `(Id, Arn)`.
async fn create_application(
    emulator: &Emulator,
    name: &str,
    application_type: &str,
) -> (String, String) {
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
                "ApplicationType": application_type,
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

/// Associate the data integration `id` with one client and answer the association's id.
async fn create_data_integration_association(emulator: &Emulator, id: &str, client: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            &format!("/dataIntegrations/{}/associations", encode_label(id)),
            REGION,
            Some(json!({ "ClientId": client })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegrationAssociation for {id:?} must succeed so that listing has a record, \
         got {} / {}",
        reply.status, reply.body
    );
    reply
        .string("DataIntegrationAssociationId")
        .expect("the create reported the association id")
}

/// Store one application association per entry of `ids`, in the order given, so a case can
/// make the order the associations came into being in differ from their ascending key
/// order. Plumbing rather than an assertion: this API publishes no create for an
/// application association, so a case that needs one stored puts it in the store the
/// router serves from and reads every assertion off the wire.
fn seed_application_associations_with_ids(
    emulator: &Emulator,
    application_id: &str,
    application_arn: &str,
    ids: &[&str],
) {
    let state = emulator.appintegrations_state();
    let mut guard = state.lock();
    for (index, id) in ids.iter().enumerate() {
        let record = ApplicationAssociationRecord {
            arn: application_association_arn(REGION, application_id, id),
            id: (*id).to_string(),
            application_id: application_id.to_string(),
            application_arn: application_arn.to_string(),
            client_id: format!("order-client-{index}"),
        };
        guard
            .application_associations
            .insert((*id).to_string(), record);
    }
}

/// A store holding records for every paginated listing of this service, and the listings
/// themselves.
async fn seeded_listings(emulator: &Emulator) -> Vec<Listing> {
    let kms_key = emulator.create_kms_key(REGION).await;

    let mut applications = Vec::new();
    for index in 0..3 {
        applications
            .push(create_application(emulator, &format!("order-app-{index}"), "STANDARD").await);
    }

    let mut event_integrations = Vec::new();
    for index in 0..3 {
        let name = format!("order-integration-{index}");
        create_event_integration(emulator, &name).await;
        event_integrations.push(name);
    }

    let mut data_integrations = Vec::new();
    for index in 0..3 {
        data_integrations
            .push(create_data_integration(emulator, &kms_key, &format!("order-feed-{index}")).await);
    }
    // A DataIntegration takes a single association, which is why that listing's sequence
    // is one record long.
    let data_integration_association =
        create_data_integration_association(emulator, &data_integrations[0], "order-feed-client")
            .await;

    let (application_id, application_arn) = applications[0].clone();
    let application_association_ids: Vec<String> = emulator
        .seed_application_associations(
            &application_id,
            &application_arn,
            &["order-client-a", "order-client-b", "order-client-c"],
        )
        .into_iter()
        .map(|record| record.id)
        .collect();
    let event_integration_association_ids: Vec<String> = emulator
        .seed_event_integration_associations(
            &event_integrations[0],
            &(0..3)
                .map(|index| -> SeededEventIntegrationAssociation {
                    (
                        Some(format!("order-event-client-{index}")),
                        Some(format!("order-rule-{index}")),
                        std::collections::BTreeMap::new(),
                    )
                })
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .map(|record| record.id)
        .collect();

    vec![
        Listing {
            label: "ListApplications".to_string(),
            path: "/applications".to_string(),
            member: "Applications",
            key_member: "Id",
            key_is_arn_suffix: false,
            created_order: applications.iter().map(|(id, _)| id.clone()).collect(),
        },
        Listing {
            label: "ListEventIntegrations".to_string(),
            path: "/eventIntegrations".to_string(),
            member: "EventIntegrations",
            key_member: "Name",
            key_is_arn_suffix: false,
            created_order: event_integrations.clone(),
        },
        Listing {
            label: "ListDataIntegrations".to_string(),
            path: "/dataIntegrations".to_string(),
            member: "DataIntegrations",
            // `DataIntegrationSummary` carries no `Id`: the store key is the last segment
            // of the ARN the same create reported.
            key_member: "Arn",
            key_is_arn_suffix: true,
            created_order: data_integrations.clone(),
        },
        Listing {
            label: "ListApplicationAssociations".to_string(),
            path: format!("/applications/{}/associations", encode_label(&application_id)),
            member: "ApplicationAssociations",
            key_member: "ApplicationAssociationArn",
            key_is_arn_suffix: true,
            created_order: application_association_ids,
        },
        Listing {
            label: "ListEventIntegrationAssociations".to_string(),
            path: format!("/eventIntegrations/{}/associations", event_integrations[0]),
            member: "EventIntegrationAssociations",
            key_member: "EventIntegrationAssociationId",
            key_is_arn_suffix: false,
            created_order: event_integration_association_ids,
        },
        Listing {
            label: "ListDataIntegrationAssociations".to_string(),
            path: format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            member: "DataIntegrationAssociations",
            key_member: "DataIntegrationAssociationArn",
            key_is_arn_suffix: true,
            created_order: vec![data_integration_association],
        },
    ]
}

/// RULE: a paginated listing of this service reports its page in ascending order of the
/// key its store holds each record under — the id this service minted for the resource, or
/// the name an event integration is stored by — and the cursors it issues continue that
/// one sequence, so the whole walk is the stored keys in ascending order. The table's rows
/// are every paginated listing of this service and, per listing, the page sizes that
/// divide its store differently: one record a page, an uneven division, and no
/// `MaxResults` at all.
#[tokio::test]
async fn every_listing_reports_its_page_in_ascending_store_key_order() {
    let emulator = Emulator::new();
    let listings = seeded_listings(&emulator).await;

    for listing in &listings {
        for max_results in [Some(1), Some(2), None] {
            let reported = reported_keys(&emulator, listing, max_results).await;
            assert_eq!(
                reported,
                listing.ascending(),
                "case {} / maxResults={max_results:?}: expected the stored keys in ascending \
                 order {:?}, got {reported:?}",
                listing.label,
                listing.ascending()
            );
        }
    }
}

/// RULE: the key a listing walks by carries no creation instant, so the reported order
/// follows the keys and NOT the order the records came into being in — neither oldest
/// first nor newest first. Each row brings its records into being in an order that is
/// neither the ascending key order nor its reverse, so a walk over creation time in either
/// direction would report a different sequence: an event integration store keyed by the
/// name each create carried, and an application association store keyed by the id each
/// association was recorded under.
#[tokio::test]
async fn a_listing_reports_by_store_key_not_by_when_a_record_was_created() {
    let emulator = Emulator::new();

    // Created middle, last, first by name: ascending is [aa, mm, zz], oldest-first would
    // be [mm, zz, aa] and newest-first [aa, zz, mm].
    let names = ["order-by-key-mm", "order-by-key-zz", "order-by-key-aa"];
    for name in names {
        create_event_integration(&emulator, name).await;
    }

    let (application_id, application_arn) =
        create_application(&emulator, "order-by-key-app", "STANDARD").await;
    // Recorded middle, first, last by id, for the same reason.
    let association_ids = [
        "00000002-0000-4000-8000-00000000000f",
        "00000000-0000-4000-8000-00000000000f",
        "00000001-0000-4000-8000-00000000000f",
    ];
    seed_application_associations_with_ids(
        &emulator,
        &application_id,
        &application_arn,
        &association_ids,
    );

    let listings = [
        Listing {
            label: "ListEventIntegrations".to_string(),
            path: "/eventIntegrations".to_string(),
            member: "EventIntegrations",
            key_member: "Name",
            key_is_arn_suffix: false,
            created_order: names.iter().map(|name| (*name).to_string()).collect(),
        },
        Listing {
            label: "ListApplicationAssociations".to_string(),
            path: format!("/applications/{}/associations", encode_label(&application_id)),
            member: "ApplicationAssociations",
            key_member: "ApplicationAssociationArn",
            key_is_arn_suffix: true,
            created_order: association_ids.iter().map(|id| (*id).to_string()).collect(),
        },
    ];

    for listing in &listings {
        let reported = reported_keys(&emulator, listing, Some(1)).await;
        assert_eq!(
            reported,
            listing.ascending(),
            "case {}: expected the stored keys in ascending order {:?}, got {reported:?}",
            listing.label,
            listing.ascending()
        );
        assert_ne!(
            reported, listing.created_order,
            "case {}: expected the page NOT to follow the order the records came into being \
             in ({:?}), got {reported:?}",
            listing.label, listing.created_order
        );
        let newest_first: Vec<String> = listing.created_order.iter().rev().cloned().collect();
        assert_ne!(
            reported, newest_first,
            "case {}: expected the page NOT to be the reverse of the order the records came \
             into being in ({newest_first:?}), got {reported:?}",
            listing.label
        );
    }
}
