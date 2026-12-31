// SPDX-License-Identifier: CC0-1.0

//! The wording AppIntegrations gives a resource the request named and this account
//! does not hold.
//!
//! The rule under test: a `ResourceNotFoundException` from this service names the
//! resource TYPE, how the request addressed it and the value the request sent —
//! `"Could not find <ResourceType> with <name|identifier>: <value>."` — so the text is
//! derived from the request and is one template across the service's resources, rather
//! than a sentence each handler invents.
//!
//! The table spans every resource of this service a request addresses by ONE identifier
//! — Application, EventIntegration and DataIntegration — and, for each of them, every
//! operation of this crate that can answer 404 about it: the application get, update and
//! delete plus the association listing that resolves its application; the
//! data-integration get, update and delete plus the association create that resolves its
//! parent; and the event-integration get, update and delete. Each of those operations is
//! driven over several identifier forms, at both published bounds of the identifier's
//! `@length` wherever its pattern admits a value that short or that long. The names the
//! issue recorded are only two rows.
//!
//! Two other 404s of this service word a DIFFERENT sentence, so they are pinned by the
//! suites that cover them rather than by this table: a data integration association is
//! reported by naming BOTH identifiers the request carried
//! (`data_integration_associations.rs`), and the tag operations report the ARN they were
//! handed with no resource type at all (`resource_tags.rs`).

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// The canonical account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The template every not-found message of this service follows.
fn expected_message(resource_type: &str, addressed_by: &str, value: &str) -> String {
    format!("Could not find {resource_type} with {addressed_by}: {value}.")
}

/// A stored neighbour of each resource type, so a 404 is about the resource the request
/// named and not about an empty store. Answers the application id and the data
/// integration id this account really holds, so a case can address a LIVE id under a
/// region, account or resource type that holds nothing.
async fn with_neighbours(emulator: &Emulator) -> (String, String) {
    let created = emulator
        .send(
            "POST",
            "/eventIntegrations",
            REGION,
            Some(json!({
                "Name": "present-event-integration",
                "EventBridgeBus": "default",
                "EventFilter": { "Source": "aws.partner/demo" },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the neighbour event integration must be created, got {} / {}",
        created.status, created.body
    );

    let kms_key = emulator.create_kms_key(REGION).await;
    let created = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": "present-data-integration", "KmsKey": kms_key })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the neighbour data integration must be created, got {} / {}",
        created.status, created.body
    );
    let data_integration_id = created
        .string("Id")
        .expect("CreateDataIntegration reports the minted Id");

    let created = emulator
        .send(
            "POST",
            "/applications",
            REGION,
            Some(json!({
                "Name": "present application",
                "Namespace": "present-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/present" }
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the neighbour application must be created, got {} / {}",
        created.status, created.body
    );
    let application_id = created
        .string("Id")
        .expect("CreateApplication reports the minted Id");

    (application_id, data_integration_id)
}

/// Every operation of this crate that can answer the not-found template about the EVENT
/// INTEGRATION `name`, each with the reply it gave.
async fn event_integration_replies(emulator: &Emulator, name: &str) -> Vec<(&'static str, Reply)> {
    let label = encode_label(name);
    vec![
        (
            "GetEventIntegration",
            emulator
                .send("GET", &format!("/eventIntegrations/{label}"), REGION, None)
                .await,
        ),
        (
            "UpdateEventIntegration",
            emulator
                .send(
                    "PATCH",
                    &format!("/eventIntegrations/{label}"),
                    REGION,
                    Some(json!({ "Description": "x" })),
                )
                .await,
        ),
        (
            "DeleteEventIntegration",
            emulator
                .send(
                    "DELETE",
                    &format!("/eventIntegrations/{label}"),
                    REGION,
                    None,
                )
                .await,
        ),
    ]
}

/// Every operation of this crate that can answer the not-found template about the DATA
/// INTEGRATION `identifier`, each with the reply it gave — the association create
/// included, since it resolves the integration its association would belong to and
/// reports a parent that resolves to nothing with the same sentence.
async fn data_integration_replies(
    emulator: &Emulator,
    identifier: &str,
) -> Vec<(&'static str, Reply)> {
    let label = encode_label(identifier);
    vec![
        (
            "GetDataIntegration",
            emulator
                .send("GET", &format!("/dataIntegrations/{label}"), REGION, None)
                .await,
        ),
        (
            "UpdateDataIntegration",
            emulator
                .send(
                    "PATCH",
                    &format!("/dataIntegrations/{label}"),
                    REGION,
                    Some(json!({ "Description": "x" })),
                )
                .await,
        ),
        (
            "CreateDataIntegrationAssociation",
            emulator
                .send(
                    "POST",
                    &format!("/dataIntegrations/{label}/associations"),
                    REGION,
                    // A configuration this service accepts, so the only thing wrong with
                    // the request is the integration it names.
                    Some(json!({
                        "ExecutionConfiguration": {
                            "ExecutionMode": "ON_DEMAND",
                            "OnDemandConfiguration": { "StartTime": "1685400000000" },
                        }
                    })),
                )
                .await,
        ),
        (
            "DeleteDataIntegration",
            emulator
                .send("DELETE", &format!("/dataIntegrations/{label}"), REGION, None)
                .await,
        ),
    ]
}

/// Every operation of this crate that can answer the not-found template about the
/// APPLICATION `identifier`, each with the reply it gave — the association listing
/// included, since it resolves the application whose associations it would report.
async fn application_replies(emulator: &Emulator, identifier: &str) -> Vec<(&'static str, Reply)> {
    let label = encode_label(identifier);
    vec![
        (
            "GetApplication",
            emulator
                .send("GET", &format!("/applications/{label}"), REGION, None)
                .await,
        ),
        (
            "UpdateApplication",
            emulator
                .send(
                    "PATCH",
                    &format!("/applications/{label}"),
                    REGION,
                    Some(json!({ "Description": "x" })),
                )
                .await,
        ),
        (
            "ListApplicationAssociations",
            emulator
                .send(
                    "GET",
                    &format!("/applications/{label}/associations"),
                    REGION,
                    None,
                )
                .await,
        ),
        (
            "DeleteApplication",
            emulator
                .send("DELETE", &format!("/applications/{label}"), REGION, None)
                .await,
        ),
    ]
}

#[tokio::test]
async fn a_resource_this_account_does_not_hold_is_reported_with_the_not_found_template() {
    let emulator = Emulator::new();
    let (application_id, data_integration_id) = with_neighbours(&emulator).await;

    // `Name` on the event-integration operations is len 1..255, pattern
    // ^[a-zA-Z0-9\/\._\-]+$; `Identifier` on the data-integration ones is len 1..255,
    // pattern \S; `Arn` / `ApplicationId` on the application ones is `ArnOrUUID`,
    // len 1..2048, pattern ^(arn:aws:…|[a-f0-9]{8}-…)(:[\w\$]+)?$ (model:
    // `smithy_query(query="operation", operation="GetEventIntegration,GetDataIntegration,
    // DeleteDataIntegration,GetApplication,ListApplicationAssociations")`). Rows per
    // resource differ in the identifier's form and length, at both published bounds of
    // that length wherever the identifier's pattern admits a value that short: the
    // application identifier's pattern admits nothing below the 13-character ARN below,
    // so that is its floor, and its 2048-character row is padded out with the trailing
    // `:<qualifier>` the same pattern allows.
    let absent_uuid = "00000000-0000-0000-0000-000000000000";
    let absent_application_arn =
        format!("arn:aws:app-integrations:{REGION}:{ACCOUNT}:application/{absent_uuid}");
    let longest_application_identifier = format!(
        "{absent_application_arn}:{}",
        "q".repeat(2048 - absent_application_arn.len() - 1)
    );
    assert_eq!(
        longest_application_identifier.len(),
        2048,
        "the longest row must sit exactly on the published upper bound, got {}",
        longest_application_identifier.len()
    );

    let event_names: Vec<String> = vec![
        "absent-integration".to_string(),
        "n".to_string(),
        "n".repeat(255),
        "nested/name.with_punctuation-1".to_string(),
    ];
    let data_identifiers: Vec<String> = vec![
        absent_uuid.to_string(),
        "i".to_string(),
        "i".repeat(255),
        format!(
            "arn:aws:app-integrations:{REGION}:{ACCOUNT}:data-integration/\
             11111111-2222-3333-4444-555555555555"
        ),
        // A live data integration id under a Region this account holds nothing in.
        format!(
            "arn:aws:app-integrations:eu-west-1:{ACCOUNT}:data-integration/{data_integration_id}"
        ),
    ];
    let application_identifiers: Vec<String> = vec![
        absent_uuid.to_string(),
        absent_application_arn.clone(),
        "arn:aws:a:::a".to_string(),
        longest_application_identifier,
        // A live application id under another Region, and under another resource type of
        // this same service: neither names an application here.
        format!("arn:aws:app-integrations:eu-west-1:{ACCOUNT}:application/{application_id}"),
        format!("arn:aws:app-integrations:{REGION}:{ACCOUNT}:data-integration/{application_id}"),
    ];

    for name in &event_names {
        for (operation, reply) in event_integration_replies(&emulator, name).await {
            assert_not_found(
                &format!("{operation} on {name:?}"),
                &reply,
                &expected_message("EventIntegration", "name", name),
            );
        }
    }

    for identifier in &data_identifiers {
        for (operation, reply) in data_integration_replies(&emulator, identifier).await {
            assert_not_found(
                &format!("{operation} on {identifier:?}"),
                &reply,
                &expected_message("DataIntegration", "identifier", identifier),
            );
        }
    }

    for identifier in &application_identifiers {
        for (operation, reply) in application_replies(&emulator, identifier).await {
            assert_not_found(
                &format!("{operation} on {identifier:?}"),
                &reply,
                &expected_message("Application", "identifier", identifier),
            );
        }
    }
}

#[tokio::test]
async fn the_not_found_template_is_the_same_before_and_after_a_delete() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    // Rows: a resource of each type, read back after the delete that removed it. The
    // post-delete read is the path the recorded suite takes, and it must answer the
    // same template as a read of something that never existed.
    let name = "deleted.event-integration";
    emulator
        .send(
            "POST",
            "/eventIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "EventBridgeBus": "default",
                "EventFilter": { "Source": "aws.cases" },
            })),
        )
        .await;
    emulator
        .send("DELETE", &format!("/eventIntegrations/{name}"), REGION, None)
        .await;
    let read_back = emulator
        .send("GET", &format!("/eventIntegrations/{name}"), REGION, None)
        .await;
    assert_not_found(
        &format!("GetEventIntegration after delete on {name:?}"),
        &read_back,
        &expected_message("EventIntegration", "name", name),
    );

    let created = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({ "Name": "deleted-data-integration", "KmsKey": kms_key })),
        )
        .await;
    let id = created
        .string("Id")
        .expect("CreateDataIntegration reports the minted Id");
    emulator
        .send("DELETE", &format!("/dataIntegrations/{id}"), REGION, None)
        .await;
    let read_back = emulator
        .send("GET", &format!("/dataIntegrations/{id}"), REGION, None)
        .await;
    assert_not_found(
        &format!("GetDataIntegration after delete on {id:?}"),
        &read_back,
        &expected_message("DataIntegration", "identifier", &id),
    );

    let created = emulator
        .send(
            "POST",
            "/applications",
            REGION,
            Some(json!({
                "Name": "deleted application",
                "Namespace": "deleted-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/deleted" }
                },
            })),
        )
        .await;
    let id = created
        .string("Id")
        .expect("CreateApplication reports the minted Id");
    let deleted = emulator
        .send("DELETE", &format!("/applications/{id}"), REGION, None)
        .await;
    assert_eq!(
        deleted.status, 200,
        "the delete of a stored application must succeed, got {} / {}",
        deleted.status, deleted.body
    );
    let read_back = emulator
        .send("GET", &format!("/applications/{id}"), REGION, None)
        .await;
    assert_not_found(
        &format!("GetApplication after delete on {id:?}"),
        &read_back,
        &expected_message("Application", "identifier", &id),
    );
}

/// The status, the error code and the message a 404 of this service must carry.
fn assert_not_found(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: expected HTTP 404, got {} / {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type, "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.message().as_deref(),
        Some(expected),
        "case {case:?}: expected {expected:?}, got {:?}",
        reply.body.get("message").unwrap_or(&Value::Null)
    );
}
