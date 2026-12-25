// SPDX-License-Identifier: CC0-1.0

//! What `DeleteIntermediateTable` answers for an identifier the membership in the path holds
//! no table under.
//!
//! The rule under test: a delete that models `ResourceNotFoundException` refuses an
//! identifier naming no stored resource with that 404 — the SAME refusal a read of the same
//! identifier answers, down to the sentence, the `resourceId` and the `resourceType` — so the
//! answer tells a caller that reconciles against it whether this call removed anything.
//! `@idempotent` is retry safety, which makes repeating the SAME delete remove the resource
//! once and never twice; it is not a promise that an identifier naming nothing is accepted.
//!
//! The rows differ along WHY the identifier resolves to no table of this membership: one no
//! create minted (three of them, spanning the `UUID` form), one a delete already removed, and
//! one that names a table another membership really holds. The success the rule is the
//! complement of — a stored table of this membership, deleted once — is the last row, so a
//! refusal is not mistaken for "this delete refuses everything".
//!
//! The same rule for the sibling sub-resources of a membership is asserted in their own
//! suites (`super::analysis_template_deletion`, `super::intermediate_table_analysis_rules`).
//! Requests go over the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::json;

use super::cleanrooms_analysis_templates::membership_id;
use super::cleanrooms_collaboration_lifecycle::{error_code, error_message, Emulator};
use super::intermediate_table_lifecycle::{create_body, not_found_sentence};

/// Ids in the model's `UUID` form
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`, the pattern
/// `IntermediateTableIdentifier` declares) that no create in this suite mints.
const NEVER_MINTED_IDS: [&str; 3] = [
    "00000000-0000-0000-0000-000000000000",
    "ffffffff-ffff-ffff-ffff-ffffffffffff",
    "deadbeef-0000-4000-8000-000000000001",
];

#[tokio::test]
async fn a_delete_of_an_identifier_that_names_no_table_is_not_found() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-delete-refusals").await;

    // A table of this membership, deleted here, so one row addresses an identifier that named
    // a table until this call removed it.
    let (status, created) = emulator
        .create_intermediate_table(&membership, create_body("removed table", json!({})))
        .await;
    assert_eq!(
        status, 200,
        "setup: the create answered {status}: {created}"
    );
    let removed = created["intermediateTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no intermediateTable.id in {created}"))
        .to_string();
    let (status, _, body) = emulator
        .delete_intermediate_table(&membership, &removed)
        .await;
    assert_eq!(
        status, 204,
        "setup: the delete of a stored table must answer 204, got {status}: {body}"
    );

    // A table another membership holds: addressed under THIS membership it names nothing,
    // because a table is a sub-resource of the one membership that created it.
    let other_membership = membership_id(&emulator, "intermediate-table-delete-elsewhere").await;
    let (status, created) = emulator
        .create_intermediate_table(&other_membership, create_body("another's table", json!({})))
        .await;
    assert_eq!(
        status, 200,
        "setup: the create under the other membership answered {status}: {created}"
    );
    let elsewhere = created["intermediateTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no intermediateTable.id in {created}"))
        .to_string();

    // A table of this membership the rows must leave alone.
    let (status, created) = emulator
        .create_intermediate_table(&membership, create_body("kept table", json!({})))
        .await;
    assert_eq!(
        status, 200,
        "setup: the create answered {status}: {created}"
    );
    let kept = created["intermediateTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no intermediateTable.id in {created}"))
        .to_string();

    let mut rows: Vec<(String, String)> = NEVER_MINTED_IDS
        .iter()
        .map(|id| (format!("an id no create minted ({id})"), id.to_string()))
        .collect();
    rows.push(("an id a delete already removed".to_string(), removed));
    rows.push((
        "an id another membership holds a table under".to_string(),
        elsewhere.clone(),
    ));

    for (label, id) in &rows {
        let (status, error_type, body) = emulator.delete_intermediate_table(&membership, id).await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected HTTP 404, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {label:?}: expected a not-found error, got {body}"
        );
        assert!(
            error_type.ends_with("ResourceNotFoundException"),
            "case {label:?}: expected the x-amzn-errortype header to name \
             ResourceNotFoundException, got {error_type:?}"
        );
        assert_eq!(
            error_message(&body),
            not_found_sentence(id, &membership),
            "case {label:?}: the refusal must name both identifiers, got {body}"
        );
        assert_eq!(
            body["resourceId"].as_str(),
            Some(id.as_str()),
            "case {label:?}: the refusal must name the resource it looked for, got {body}"
        );
        assert_eq!(
            body["resourceType"].as_str(),
            Some("INTERMEDIATE_TABLE"),
            "case {label:?}: the refusal must name the resource type, got {body}"
        );

        // The delete answers exactly what the read of the same identifier answers.
        let (read_status, _, read) = emulator
            .call_with_error_type(
                "GET",
                &format!("/memberships/{membership}/intermediateTables/{id}"),
                None,
            )
            .await;
        assert_eq!(
            (status, error_message(&body)),
            (read_status, error_message(&read)),
            "case {label:?}: the delete must refuse what the read refuses, got {body} against \
             {read}"
        );
    }

    // Every refusal removed nothing: the table this membership kept, and the table the other
    // membership holds, are both still readable.
    for (label, membership, id) in [
        ("the table this membership kept", &membership, &kept),
        (
            "the table the other membership holds",
            &other_membership,
            &elsewhere,
        ),
    ] {
        let (status, still_there) = emulator.get_intermediate_table(membership, id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: a refused delete must remove nothing, got {status}: {still_there}"
        );
    }
}
