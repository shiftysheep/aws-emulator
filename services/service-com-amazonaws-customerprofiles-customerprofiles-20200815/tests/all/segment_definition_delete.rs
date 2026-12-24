// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DeleteSegmentDefinition` and what the reads of a deleted
//! definition report.
//!
//! The rule under test: a delete REMOVES the resource it addressed, so every later read of
//! that name reports it as absent — the read of the definition and a second delete are
//! `ResourceNotFoundException` (404) worded for the definition, the domain's listing no
//! longer carries it, and the name is free to be created again — while every other
//! definition of the domain, and the same name in another domain, are untouched. A delete
//! naming a domain the service does not hold is 404 worded for the DOMAIN, which is the
//! resource that is missing.
//!
//! Each rule is asserted over a SET of inputs: the rows differ along the kind of criteria
//! the definition was created with, how many definitions the domain holds, which of them is
//! deleted and what else it carries. Every case goes through the real router, so what is
//! asserted is the wire behaviour a client sees; the HTTP plumbing and the create helpers
//! are this crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};


/// The sentence a READ of a segment definition the domain does not hold is refused with:
/// the fixed text that surface words it in, whose one variable part is the name the request
/// carried.
fn read_not_found_message(name: &str) -> String {
    format!("Segment definition {name} is not found")
}

/// The sentence a DELETE of a segment definition the domain does not hold is refused with:
/// the delete's own fixed text, whose one variable part is the name the request carried.
fn delete_not_found_message(name: &str) -> String {
    format!("Segment definition with name {name} could not be found")
}

/// `CreateSegmentDefinition` over the wire:
/// `POST /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/segment-definitions/{name}"), body)
        .await
}

/// `GetSegmentDefinition` over the wire:
/// `GET /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/segment-definitions/{name}"),
            None,
        )
        .await
}

/// `DeleteSegmentDefinition` over the wire:
/// `DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn delete(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/segment-definitions/{name}"),
            None,
        )
        .await
}

/// The `SegmentDefinitionName`s `ListSegmentDefinitions` reports for a domain, in the order
/// reported.
async fn listed(emulator: &Emulator, domain: &str) -> Vec<String> {
    let (status, body) = emulator
        .send("GET", &format!("/domains/{domain}/segment-definitions"), None)
        .await;
    assert_eq!(
        status, 200,
        "ListSegmentDefinitions for {domain:?}: expected 200, got {status} {body:?}"
    );
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("SegmentDefinitionName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The definitions every case below is seeded with: the case, the name, and the create
/// body — the rows differ along the kind of criteria (the segment-group structure or a SQL
/// query), the number of groups and dimensions, and which optional labels the create
/// carries.
fn seed_definitions() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "a classic definition on one profile attribute",
            "Loyal_Customers",
            json!({
                "DisplayName": "Loyal customers",
                "SegmentGroups": {
                    "Include": "ALL",
                    "Groups": [{
                        "Type": "ALL",
                        "SourceType": "ALL",
                        "Dimensions": [{ "ProfileAttributes": {
                            "LastName": { "DimensionType": "INCLUSIVE", "Values": ["Lovelace"] },
                        }}],
                    }],
                },
            }),
        ),
        (
            "an enhanced definition built from a SQL query",
            "Sql_Segment",
            json!({
                "DisplayName": "Everyone the query returns",
                "Description": "an enhanced segment",
                "SegmentSqlQuery": "select profile_id from profiles",
            }),
        ),
        (
            "a tagged classic definition over two groups",
            "Tagged-Segment",
            json!({
                "DisplayName": "Tagged",
                "SegmentGroups": {
                    "Include": "ANY",
                    "Groups": [
                        {
                            "Type": "ANY",
                            "SourceType": "ALL",
                            "Dimensions": [{ "ProfileAttributes": {
                                "FirstName": { "DimensionType": "BEGINS_WITH", "Values": ["A"] },
                            }}],
                        },
                        {
                            "Type": "ALL",
                            "SourceType": "ALL",
                            "Dimensions": [{ "ProfileAttributes": {
                                "Gender": { "DimensionType": "INCLUSIVE", "Values": ["FEMALE"] },
                            }}],
                        },
                    ],
                },
            }),
        ),
    ]
}

/// A domain holding every seeded definition.
async fn given_definitions(emulator: &Emulator, domain: &str) {
    emulator.create_domain(domain, 90).await;
    for (case, name, body) in seed_definitions() {
        let (status, created) = create(emulator, domain, name, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSegmentDefinition 200, got {status} {created:?}"
        );
    }
}

/// RULE: the delete removes the definition it addressed, so the read of it, the domain's
/// listing and a second delete all report it as absent, while every other definition of the
/// domain still reads back.
#[tokio::test]
async fn a_deleted_definition_is_absent_from_every_later_read() {
    let names: Vec<&str> = seed_definitions()
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();

    // One domain per row, so each row deletes a DIFFERENT definition out of a domain that
    // holds all of them.
    for (index, (case, deleted, _)) in seed_definitions().into_iter().enumerate() {
        let emulator = Emulator::new();
        let domain = format!("deldom{index}");
        given_definitions(&emulator, &domain).await;

        let (status, body) = delete(&emulator, &domain, deleted).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );
        assert_eq!(
            body.get("Message"),
            Some(&Value::Null),
            "case {case:?}: expected a success wording no message, got {body:?}"
        );

        // The read of the deleted definition is the absent resource the request addressed.
        let (status, refused) = get(&emulator, &domain, deleted).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected GetSegmentDefinition 404 ResourceNotFoundException, \
             got {status} {refused:?}"
        );
        let expected = read_not_found_message(deleted);
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );

        // A second delete of the same name reports the same absence, in the delete's own
        // wording.
        let (status, refused) = delete(&emulator, &domain, deleted).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a repeated delete to be 404, got {status} {refused:?}"
        );
        let expected = delete_not_found_message(deleted);
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected the repeated delete to report {expected:?}, got {:?}",
            error_message(&refused)
        );

        // The listing no longer carries the deleted definition, and every definition that
        // is left still reads back.
        let remaining: Vec<String> = names
            .iter()
            .filter(|name| **name != deleted)
            .map(|name| (*name).to_string())
            .collect();
        let reported = listed(&emulator, &domain).await;
        assert!(
            !reported.iter().any(|name| name == deleted),
            "case {case:?}: expected the listing to drop {deleted}, got {reported:?}"
        );
        for name in &remaining {
            assert!(
                reported.contains(name),
                "case {case:?}: expected the listing to keep {name}, got {reported:?}"
            );
            let (status, read) = get(&emulator, &domain, name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {name} to still read back, got {status} {read:?}"
            );
        }
    }
}

/// RULE: the delete frees the name, so a later create of it stores a NEW definition — the
/// one the second create carried, not the one the delete removed.
#[tokio::test]
async fn the_deleted_name_is_free_to_be_created_again() {
    let emulator = Emulator::new();
    given_definitions(&emulator, "recreatedom").await;

    for (case, name, _) in seed_definitions() {
        let (status, body) = delete(&emulator, "recreatedom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );

        // A definition of the same name, created from the OTHER kind of criteria than the
        // seeded rows carry where they carried groups, so the record a read reports can
        // only be the new one.
        let (status, created) = create(
            &emulator,
            "recreatedom",
            name,
            json!({
                "DisplayName": "created again",
                "Description": "the second definition of this name",
                "SegmentSqlQuery": "select profile_id from profiles where 1 = 1",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the re-create to be 200, got {status} {created:?}"
        );

        let (status, read) = get(&emulator, "recreatedom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the re-created definition to read back, \
             got {status} {read:?}"
        );
        for (member, expected) in [
            ("DisplayName", json!("created again")),
            ("Description", json!("the second definition of this name")),
            (
                "SegmentSqlQuery",
                json!("select profile_id from profiles where 1 = 1"),
            ),
            ("SegmentType", json!("ENHANCED")),
        ] {
            assert_eq!(
                read.get(member),
                Some(&expected),
                "case {case:?}: expected {member} = {expected:?}, got {:?}",
                read.get(member)
            );
        }
        assert!(
            read.get("SegmentGroups").is_none(),
            "case {case:?}: expected the re-created definition to carry none of the \
             deleted one's criteria, got {read:?}"
        );
    }
}

/// RULE: a delete addressing a resource the service does not hold is 404, worded for the
/// resource that is missing — the domain, or the definition in it — and it removes nothing:
/// the same name in another domain is a different resource.
#[tokio::test]
async fn a_delete_of_an_absent_resource_is_not_found_and_removes_nothing() {
    let emulator = Emulator::new();
    given_definitions(&emulator, "here").await;
    given_definitions(&emulator, "elsewhere").await;

    for (case, domain) in [
        ("a domain that was never created", "nowhere"),
        ("a domain whose name differs in case", "Here"),
    ] {
        let (status, refused) = delete(&emulator, domain, "Loyal_Customers").await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
        let expected = format!("Domain {domain} is not found");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }

    for (case, name) in [
        (
            "a definition that was never created",
            "Absent_Segment".to_string(),
        ),
        (
            "a definition whose name differs in case",
            "loyal_customers".to_string(),
        ),
        // `name` is `@length(min: 1, max: 64)` with `@pattern ^[a-zA-Z0-9_-]+$`
        // (`DeleteSegmentDefinitionRequest$SegmentDefinitionName`), so these are the two
        // published bounds of a name the request may carry at all.
        ("the shortest name the model admits", "S".to_string()),
        ("the longest name the model admits", "s".repeat(64)),
    ] {
        let (status, refused) = delete(&emulator, "here", &name).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
        let expected = delete_not_found_message(&name);
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }

    // Deleting one domain's definition leaves the same name in the other domain alone.
    let (status, body) = delete(&emulator, "here", "Loyal_Customers").await;
    assert_eq!(
        status, 200,
        "case \"the stored definition\": expected 200, got {status} {body:?}"
    );
    let (status, read) = get(&emulator, "elsewhere", "Loyal_Customers").await;
    assert_eq!(
        status, 200,
        "case \"the other domain\": expected its definition of the same name to be \
         untouched, got {status} {read:?}"
    );
    let names: Vec<&str> = seed_definitions()
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();
    let reported = listed(&emulator, "elsewhere").await;
    for name in names {
        assert!(
            reported.iter().any(|listed| listed == name),
            "case \"the other domain\": expected its listing to keep {name}, got {reported:?}"
        );
    }
}

/// RULE: a snapshot is reachable only under the definition it was taken of, so the
/// snapshots of a deleted definition go with it — a definition later created under the same
/// name does not resurrect them.
#[tokio::test]
async fn the_snapshots_of_a_deleted_definition_go_with_it() {
    let emulator = Emulator::new();
    given_definitions(&emulator, "snapdom").await;

    let (status, snapshot) = emulator
        .post(
            "/domains/snapdom/segments/Sql_Segment/snapshots",
            json!({
                "DataFormat": "CSV",
                "DestinationUri": "s3://segment-exports/out",
                "RoleArn": "arn:aws:iam::000000000000:role/segment-export",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateSegmentSnapshot 200, got {status} {snapshot:?}"
    );
    let snapshot_id = snapshot
        .get("SnapshotId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: no SnapshotId in {snapshot:?}"))
        .to_string();

    let (status, body) = delete(&emulator, "snapdom", "Sql_Segment").await;
    assert_eq!(
        status, 200,
        "case \"the snapshot's definition\": expected the delete to be 200, \
         got {status} {body:?}"
    );

    // The name is created again, so the snapshot's whole address resolves once more.
    let (status, created) = create(
        &emulator,
        "snapdom",
        "Sql_Segment",
        json!({
            "DisplayName": "created again",
            "SegmentSqlQuery": "select profile_id from profiles",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the re-created definition\": expected 200, got {status} {created:?}"
    );

    let (status, refused) = emulator
        .send(
            "GET",
            &format!("/domains/snapdom/segments/Sql_Segment/snapshots/{snapshot_id}"),
            None,
        )
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (404, "ResourceNotFoundException"),
        "case \"the deleted definition's snapshot\": expected 404 \
         ResourceNotFoundException, got {status} {refused:?}"
    );
}
