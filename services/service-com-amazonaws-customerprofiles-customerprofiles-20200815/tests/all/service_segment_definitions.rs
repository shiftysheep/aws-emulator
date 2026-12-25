// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the segment definitions the SERVICE provisions in every domain.
//!
//! The rule under test: a segment definition the service provisions exists in a domain from
//! the moment the domain is created, so `ListSegmentDefinitions` reports the whole set for a
//! domain nobody has created a definition in — each of the `CLASSIC` kind, with the empty
//! tag map, the domain's own creation instant and the domain-scoped ARN its operations are
//! bound to — and `GetSegmentDefinition` serves any one of them by name, beside whatever a
//! caller created. A provisioned definition is a definition like any other once it exists:
//! the name is taken, so a create of it is refused, and a delete of one removes it from the
//! listing.
//!
//! Every entry is asserted on the service's OWN display metadata: the label and the sentence
//! the service states for that definition, which a listing and a read both report and which
//! is never the definition's internal `SegmentDefinitionName`.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing lives in this crate's one test harness,
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    service_segment_definition_metadata, service_segment_definition_names, ARN_SERVICE,
    SEGMENT_TYPE_CLASSIC,
};

use crate::domain_profile_lifecycle::{error_code, Emulator, REGION};
use crate::profile_object_types::error_message;

/// The ARN a definition of `domain` named `name` is addressed by: this service's ARN
/// namespace, the Region the harness signs for, and the resource path the definition's own
/// operations are bound to.
fn expected_arn(domain: &str, name: &str) -> String {
    engine::emulator_arn(
        ARN_SERVICE,
        REGION,
        &format!("domains/{domain}/segment-definitions/{name}"),
    )
}

/// The service's own label and sentence for every definition it provisions, as the crate's
/// catalog states them — the text the wire must report for each one. Every definition the
/// service provisions carries both, so every entry answers with a label AND a sentence.
fn provisioned_metadata(name: &str) -> (&'static str, &'static str) {
    service_segment_definition_metadata(name)
        .unwrap_or_else(|| panic!("case {name:?}: expected the service to provision it"))
}

/// Every provisioned definition's name, as the crate's catalog orders them.
fn provisioned_names() -> Vec<String> {
    service_segment_definition_names()
        .into_iter()
        .map(str::to_string)
        .collect()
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

/// One `SegmentGroups` body: the criteria a caller's own classic definition carries.
fn segment_groups(values: &[&str]) -> Value {
    json!({
        "Include": "ALL",
        "Groups": [{
            "SourceType": "ALL",
            "Type": "ALL",
            "Dimensions": [{
                "ProfileAttributes": {
                    "LastName": { "DimensionType": "INCLUSIVE", "Values": values },
                },
            }],
        }],
    })
}

/// Walk the whole listing, following its cursor, and answer every item it reported, keyed by
/// the name it reports.
async fn list_every_item(
    emulator: &Emulator,
    domain: &str,
    page_size: usize,
) -> Vec<(String, Value)> {
    let mut items: Vec<(String, Value)> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            Some(cursor) => format!("?max-results={page_size}&next-token={cursor}"),
            None => format!("?max-results={page_size}"),
        };
        let (status, body) = emulator
            .send(
                "GET",
                &format!("/domains/{domain}/segment-definitions{query}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "listing {domain:?} at page size {page_size}: expected 200, got {status} {body:?}"
        );
        let page: Vec<(String, Value)> = body
            .get("Items")
            .and_then(Value::as_array)
            .map(|page| {
                page.iter()
                    .map(|item| {
                        (
                            item.get("SegmentDefinitionName")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            item.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            page.len() <= page_size,
            "listing {domain:?} at page size {page_size}: a page must not exceed the requested \
             size, got {page:?}"
        );
        items.extend(page);
        match body.get("NextToken").and_then(Value::as_str) {
            Some(cursor) => token = Some(cursor.to_string()),
            None => break,
        }
        assert!(
            items.len() <= provisioned_names().len() + 8,
            "listing {domain:?}: the cursor must terminate, got {items:?}"
        );
    }
    items
}

/// RULE: a domain nobody has created a definition in already holds the ones the service
/// provisions, and the listing reports each of them of the `CLASSIC` kind, with the empty
/// tag map, the domain's own creation instant and the ARN its operations are bound to,
/// labelled with the service's own `DisplayName` for it and described by the service's own
/// `Description` sentence — never with the definition's internal name as its label, and
/// never with a sentence of this emulator's own.
#[tokio::test]
async fn a_new_domain_lists_the_definitions_the_service_provisions() {
    let emulator = Emulator::new();
    let domain = emulator.create_domain("seededseg", 90).await;
    let created_at = domain
        .get("CreatedAt")
        .cloned()
        .unwrap_or_else(|| panic!("setup: expected CreateDomain to report CreatedAt, got {domain:?}"));

    let items = list_every_item(&emulator, "seededseg", 500).await;
    let listed: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(
        listed,
        provisioned_names(),
        "case \"a fresh domain\": expected every definition the service provisions, in name \
         order, got {listed:?}"
    );

    for (name, item) in &items {
        let case = name.as_str();
        let (expected_label, expected_sentence) = provisioned_metadata(case);
        assert_eq!(
            item.get("DisplayName").and_then(Value::as_str),
            Some(expected_label),
            "case {case:?}: expected the label {expected_label:?}, got {item:?}"
        );
        assert_ne!(
            item.get("DisplayName").and_then(Value::as_str),
            Some(case),
            "case {case:?}: a provisioned definition is never labelled by its own name, \
             got {item:?}"
        );
        assert_eq!(
            item.get("Description").and_then(Value::as_str),
            Some(expected_sentence),
            "case {case:?}: expected {expected_sentence:?} as the sentence, got {item:?}"
        );
        assert_eq!(
            item.get("SegmentType").and_then(Value::as_str),
            Some(SEGMENT_TYPE_CLASSIC),
            "case {case:?}: expected the kind the service reports for it, got {item:?}"
        );
        assert_eq!(
            item.get("Tags"),
            Some(&json!({})),
            "case {case:?}: expected the empty tag map, got {item:?}"
        );
        assert_eq!(
            item.get("SegmentDefinitionArn").and_then(Value::as_str),
            Some(expected_arn("seededseg", case).as_str()),
            "case {case:?}: expected the ARN of its own domain-scoped path, got {item:?}"
        );
        assert_eq!(
            item.get("CreatedAt"),
            Some(&created_at),
            "case {case:?}: a provisioned definition exists from the moment the domain does, \
             got {item:?}"
        );
    }
}

/// RULE, the reader half: each provisioned definition is addressable by name and reads back
/// exactly as the listing reported it — while a name the catalog does not hold is absent,
/// whatever prefix it carries.
#[tokio::test]
async fn each_provisioned_definition_is_readable_by_name() {
    let emulator = Emulator::new();
    emulator.create_domain("readseg", 90).await;

    let listed = list_every_item(&emulator, "readseg", 500).await;
    for name in provisioned_names() {
        let case = name.as_str();
        let (status, read) = get(&emulator, "readseg", case).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a provisioned definition to be readable, \
             got {status} {read:?}"
        );
        let item = listed
            .iter()
            .find(|(listed_name, _)| listed_name == &name)
            .map(|(_, item)| item.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report it"));
        for member in [
            "SegmentDefinitionName",
            "SegmentDefinitionArn",
            "DisplayName",
            "Description",
            "SegmentType",
            "CreatedAt",
            "Tags",
        ] {
            assert_eq!(
                read.get(member),
                item.get(member),
                "case {case:?}: the reader and the listing must agree on {member}, got {:?} \
                 and {:?}",
                read.get(member),
                item.get(member)
            );
        }
        // The criteria of a provisioned definition are not published, so the reader reports
        // none rather than criteria this emulator made up for it.
        for member in ["SegmentGroups", "SegmentSqlQuery", "SegmentSort"] {
            assert_eq!(
                read.get(member),
                None,
                "case {case:?}: expected no {member}, got {read:?}"
            );
        }
    }

    for (case, name) in [
        ("a name the service provisions nothing under", "_default_of_my_own"),
        ("a name differing in case from a provisioned one", "_DEFAULT_REPEAT_CALLER"),
        ("a name the catalog does not hold at all", "Absent_Segment"),
    ] {
        let (status, refused) = get(&emulator, "readseg", name).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
    }
}

/// RULE, the text itself: the label and the sentence of a definition the service provisions
/// are the service's OWN fixed text, so the listing reports that text, the same for every
/// domain, and neither is ever derived from the definition's own name. The rows below are
/// that text, one per definition the catalog holds (its source is an observation of the
/// service — the catalog in `src/state/service_segment_definitions.rs` records what
/// establishes an entry); asserting them here pins the text on the wire rather than against
/// the crate's own constant.
#[tokio::test]
async fn the_provisioned_definitions_report_the_display_metadata_of_the_service() {
    let emulator = Emulator::new();
    emulator.create_domain("labelseg", 90).await;

    let rows = [
        (
            "_default_lifetime_value_high",
            "High lifetime value",
            "Customers whose total order value meets or exceeds the high lifetime value \
             threshold.",
        ),
        (
            "_default_lifetime_value_low",
            "Low lifetime value",
            "Customers whose total order value is at or below the low lifetime value \
             threshold.",
        ),
        (
            "_default_lifetime_value_medium",
            "Medium lifetime value",
            "Customers whose total order value falls between the high and low lifetime value \
             thresholds.",
        ),
        (
            "_default_repeat_caller",
            "Repeat caller",
            "Customers who have called multiple times.",
        ),
    ];
    assert_eq!(
        rows.len(),
        provisioned_names().len(),
        "case \"the table\": every provisioned definition must have a row, got {:?}",
        provisioned_names()
    );

    let listed = list_every_item(&emulator, "labelseg", 500).await;
    for (name, label, sentence) in rows {
        let case = name;
        let item = listed
            .iter()
            .find(|(listed_name, _)| listed_name == name)
            .map(|(_, item)| item.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report it"));
        assert_eq!(
            (
                item.get("DisplayName").and_then(Value::as_str),
                item.get("Description").and_then(Value::as_str)
            ),
            (Some(label), Some(sentence)),
            "case {case:?}: expected the service's own label and sentence in the listing, \
             got {item:?}"
        );

        let (status, read) = get(&emulator, "labelseg", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a provisioned definition to be readable, \
             got {status} {read:?}"
        );
        assert_eq!(
            (
                read.get("DisplayName").and_then(Value::as_str),
                read.get("Description").and_then(Value::as_str)
            ),
            (Some(label), Some(sentence)),
            "case {case:?}: expected the same label and sentence from the reader, got {read:?}"
        );
        // The sentence is the service's own text, inside the bound
        // `SegmentDefinitionItem$Description` models for it (sensitiveString1To4000,
        // @length 1..4000), and is never the definition's own name or its label.
        assert!(
            (1..=4000).contains(&sentence.chars().count())
                && sentence != name
                && sentence != label,
            "case {case:?}: expected a sentence of the modelled length that is neither the \
             name nor the label, got {sentence:?}"
        );
    }
}

/// RULE, beside a caller's own: a created definition is listed alongside the provisioned ones
/// at its own place in name order and displaces none of them, however the listing is paged;
/// and the provisioned names are taken, so a create of one is refused as already existing
/// while a name the catalog does not hold is free.
///
/// Driven over caller names that sort BEFORE and AFTER every provisioned name — a name's
/// first character decides, and the leading underscore the service writes its own names with
/// sits between the upper-case and the lower-case letters `SegmentDefinitionName`'s pattern
/// allows — so the created definition lands at each end of the set.
#[tokio::test]
async fn a_created_definition_is_listed_beside_the_provisioned_ones() {
    let emulator = Emulator::new();

    for (case, domain, created) in [
        (
            "a caller's name sorting before every provisioned one",
            "beforeseg",
            "Loyal_Customers",
        ),
        (
            "a caller's name sorting after every provisioned one",
            "afterseg",
            "loyal_customers",
        ),
    ] {
        emulator.create_domain(domain, 30).await;
        let (status, body) = create(
            &emulator,
            domain,
            created,
            json!({
                "DisplayName": "Loyal customers",
                "SegmentGroups": segment_groups(&["Lovelace"]),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created definition admitted, got {status} {body:?}"
        );

        let mut expected = provisioned_names();
        expected.push(created.to_string());
        expected.sort();

        // One page at the modelled maximum, and the same set walked one item at a time: the
        // cursor must report each definition exactly once either way.
        for page_size in [1usize, 2, 500] {
            let items = list_every_item(&emulator, domain, page_size).await;
            let listed: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
            assert_eq!(
                listed, expected,
                "case {case:?} at page size {page_size}: expected every provisioned definition \
                 at its place in name order beside the created one, got {listed:?}"
            );

            // Each position the provisioned set occupies holds that definition, labelled and
            // described by the service — never the created definition standing in for it.
            for (position, (name, item)) in items.iter().enumerate() {
                if name == created {
                    continue;
                }
                let (label, sentence) = provisioned_metadata(name);
                assert_eq!(
                    (
                        expected.get(position).map(String::as_str),
                        item.get("DisplayName").and_then(Value::as_str),
                        item.get("Description").and_then(Value::as_str)
                    ),
                    (Some(name.as_str()), Some(label), Some(sentence)),
                    "case {case:?} at page size {page_size}: expected {name:?} at position \
                     {position} labelled {label:?} and described {sentence:?}, got {item:?}"
                );
            }
        }
    }

    // A provisioned definition is a definition like any other: the name is taken, so a create
    // of it is refused as already existing, with the service's sentence for that refusal.
    for name in provisioned_names() {
        let (status, refused) = create(
            &emulator,
            "beforeseg",
            &name,
            json!({
                "DisplayName": "mine",
                "SegmentGroups": segment_groups(&["Lovelace"]),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "BadRequestException"),
            "case {name:?}: expected a create of a provisioned name to be refused, \
             got {status} {refused:?}"
        );
        let expected = format!("Segment definition with name {name} already exists");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {name:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }

    // A name the catalog does NOT hold is free, leading prefix and all.
    let (status, admitted) = create(
        &emulator,
        "beforeseg",
        "_default_of_my_own",
        json!({
            "DisplayName": "mine",
            "SegmentGroups": segment_groups(&["Lovelace"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a name the service provisions nothing under\": expected 200, \
         got {status} {admitted:?}"
    );

    // Another domain holds its own copies, each addressed under its own domain: the set is
    // per domain, not shared state.
    emulator.create_domain("otherseg", 90).await;
    let other = list_every_item(&emulator, "otherseg", 500).await;
    let listed: Vec<String> = other.iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(
        listed,
        provisioned_names(),
        "case \"another domain\": expected only the definitions the service provisions, \
         got {listed:?}"
    );
    for (name, item) in &other {
        assert_eq!(
            item.get("SegmentDefinitionArn").and_then(Value::as_str),
            Some(expected_arn("otherseg", name).as_str()),
            "case {name:?} in \"another domain\": expected the ARN of ITS domain, got {item:?}"
        );
        // The display metadata is the service's own fixed text, so it is the SAME in every
        // domain while the ARN is the one of this domain.
        let (label, sentence) = provisioned_metadata(name);
        assert_eq!(
            (
                item.get("DisplayName").and_then(Value::as_str),
                item.get("Description").and_then(Value::as_str)
            ),
            (Some(label), Some(sentence)),
            "case {name:?} in \"another domain\": expected the service's own label and \
             sentence, got {item:?}"
        );
    }
}

/// RULE: a provisioned definition is removed by a delete like any other, so the listing stops
/// carrying it and the reader reports it absent, while the rest of the set is untouched —
/// asserted once per definition the service provisions, each in its own domain.
#[tokio::test]
async fn a_deleted_provisioned_definition_stops_being_listed() {
    for (index, deleted) in provisioned_names().into_iter().enumerate() {
        let emulator = Emulator::new();
        let domain = format!("delseg{index}");
        emulator.create_domain(&domain, 90).await;

        let (status, body) = delete(&emulator, &domain, &deleted).await;
        assert_eq!(
            status, 200,
            "case {deleted:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );

        let listed: Vec<String> = list_every_item(&emulator, &domain, 500)
            .await
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let expected: Vec<String> = provisioned_names()
            .into_iter()
            .filter(|name| name != &deleted)
            .collect();
        assert_eq!(
            listed, expected,
            "case {deleted:?}: expected the listing to drop only the deleted definition, \
             got {listed:?}"
        );

        let (status, refused) = get(&emulator, &domain, &deleted).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {deleted:?}: expected the reader to report it absent, got {status} {refused:?}"
        );
        let expected_message = format!("Segment definition {deleted} is not found");
        assert_eq!(
            error_message(&refused),
            expected_message,
            "case {deleted:?}: expected {expected_message:?}, got {:?}",
            error_message(&refused)
        );
    }
}
