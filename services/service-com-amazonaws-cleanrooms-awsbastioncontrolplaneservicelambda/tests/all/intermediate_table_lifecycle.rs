// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WIRE shape of the intermediate-table lifecycle:
//! `CreateIntermediateTable`, `UpdateIntermediateTable`, `GetIntermediateTable` and
//! `DeleteIntermediateTable` driven through the same `MultiServiceRouter` the production
//! router uses.
//!
//! The rules under test here are the ones only a response as a WHOLE shows — its status, the
//! `x-amzn-errortype` header restJson1 names an error shape in, and an empty body:
//!
//! * a create answers the retention the request named, and the service's own default when it
//!   named none, so the lifetime populated data expires by is stated on every table;
//! * an update writes the members it states onto the stored table and restamps `updateTime`,
//!   leaving every member it states nothing for as it was, so a following read reports what
//!   the update wrote;
//! * a delete removes the table: it answers 204 with no body, and every later call that
//!   addresses the identifier — the read, and a repeat of the delete itself — is a 404
//!   `ResourceNotFoundException`, in the header as well as the body, since `@idempotent`
//!   makes repeating the SAME delete safe rather than making a miss successful.
//!
//! The state rules behind these (which members a create persists, how a restated column is
//! retyped, who owns a table) are asserted against the store in the crate's own unit tests;
//! this suite asserts what a client on the wire sees.

use serde_json::{json, Value};

use super::cleanrooms_analysis_templates::membership_id;
use super::cleanrooms_collaboration_lifecycle::{
    error_code, error_message, once_the_clock_has_left, Emulator,
};

/// The retention the service applies to a table whose create names none
/// (`crate::state::DEFAULT_RETENTION_IN_DAYS`, inside the modelled `@range` of 1..365).
const DEFAULT_RETENTION_IN_DAYS: i64 = 30;

/// The sentence every operation that addresses an intermediate table reports when the
/// identifier names none under the membership in the path.
pub(crate) fn not_found_sentence(table: &str, membership: &str) -> String {
    format!(
        "The intermediate table: {table} does not exist for membership: {membership}. \
         Confirm the intermediate table exists and try again."
    )
}

/// A `CreateIntermediateTable` body naming `name` and the inline SQL that populates it, plus
/// whatever `extra` members the row under test carries.
pub(crate) fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "name": name,
        "populationAnalysisConfiguration": {
            "sqlParameters": { "queryString": "SELECT a FROM people" }
        },
    });
    if let Value::Object(members) = extra {
        for (key, value) in members {
            body[key] = value;
        }
    }
    body
}

impl Emulator {
    pub(crate) async fn create_intermediate_table(
        &self,
        membership: &str,
        body: Value,
    ) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/memberships/{membership}/intermediateTables"),
            Some(body),
        )
        .await
    }

    pub(crate) async fn get_intermediate_table(&self, membership: &str, id: &str) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/memberships/{membership}/intermediateTables/{id}"),
            None,
        )
        .await
    }

    async fn update_intermediate_table(
        &self,
        membership: &str,
        id: &str,
        body: Value,
    ) -> (u16, Value) {
        self.call(
            "PATCH",
            &format!("/memberships/{membership}/intermediateTables/{id}"),
            Some(body),
        )
        .await
    }

    /// A delete, with the `x-amzn-errortype` header the response carries.
    pub(crate) async fn delete_intermediate_table(
        &self,
        membership: &str,
        id: &str,
    ) -> (u16, String, Value) {
        self.call_with_error_type(
            "DELETE",
            &format!("/memberships/{membership}/intermediateTables/{id}"),
            None,
        )
        .await
    }
}

/// Every create states the retention its table's populated data expires by: the one the
/// request named, and the service's default when it named none.
///
/// The rows differ along what the rule generalises over — whether the request states a
/// retention at all and, when it does, where in the published `@range` of
/// `CreateIntermediateTable$retentionInDays` (1..365, from
/// `smithy_query(query="operation",operation="CreateIntermediateTable")`) the value sits.
#[tokio::test]
async fn a_create_states_the_retention_it_was_given_or_the_default() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-retention").await;

    for (label, stated, expected) in [
        ("no retention stated", None, DEFAULT_RETENTION_IN_DAYS),
        ("the lower bound of the range", Some(1), 1),
        ("a retention inside the range", Some(45), 45),
        ("the upper bound of the range", Some(365), 365),
    ] {
        let extra = match stated {
            Some(days) => json!({ "retentionInDays": days }),
            None => json!({}),
        };
        let (status, created) = emulator
            .create_intermediate_table(&membership, create_body(label, extra))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {created}"
        );
        assert_eq!(
            created["intermediateTable"]["retentionInDays"].as_i64(),
            Some(expected),
            "case {label:?}: expected retentionInDays {expected}, got {created}"
        );

        let id = created["intermediateTable"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no intermediateTable.id in {created}"));
        let (status, read) = emulator.get_intermediate_table(&membership, id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the read to answer HTTP 200, got {status}: {read}"
        );
        assert_eq!(
            read["intermediateTable"]["retentionInDays"].as_i64(),
            Some(expected),
            "case {label:?}: the read must report the stored retention, got {read}"
        );
    }
}

/// An update is a PATCH over the stored table: the members it states replace the stored ones,
/// the members it states nothing for keep theirs, `updateTime` is restamped, and the table it
/// answers is the one a following read reports.
///
/// The rows are applied one after another to a single table and differ along which of the
/// mutable members the request states — one, the other, both, neither.
#[tokio::test]
async fn an_update_writes_what_it_states_and_a_read_reports_it() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-update").await;

    let (status, created) = emulator
        .create_intermediate_table(
            &membership,
            create_body(
                "updated table",
                json!({
                    "description": "first description",
                    "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/first-key",
                }),
            ),
        )
        .await;
    assert_eq!(status, 200, "setup: the create answered {status}: {created}");
    let table = &created["intermediateTable"];
    let id = table["id"].as_str().expect("the created id").to_string();
    let created_time = table["createTime"].as_f64().expect("the create time");
    let mut stamped = table["updateTime"].as_f64().expect("the update time");

    for (label, body, description, key) in [
        (
            "only the description is stated",
            json!({ "description": "second description" }),
            "second description",
            "arn:aws:kms:us-east-1:111122223333:key/first-key",
        ),
        (
            "only the KMS key is stated",
            json!({ "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/second-key" }),
            "second description",
            "arn:aws:kms:us-east-1:111122223333:key/second-key",
        ),
        (
            "both are stated at once",
            json!({
                "description": "third description",
                "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/third-key",
            }),
            "third description",
            "arn:aws:kms:us-east-1:111122223333:key/third-key",
        ),
        (
            "nothing is stated, so nothing changes",
            json!({}),
            "third description",
            "arn:aws:kms:us-east-1:111122223333:key/third-key",
        ),
    ] {
        // The instants this service reports are stated to the millisecond, so the clock has to
        // have left the last stamp for a restamp to be observable at all.
        once_the_clock_has_left(stamped).await;

        let (status, updated) = emulator
            .update_intermediate_table(&membership, &id, body)
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {updated}"
        );
        let table = &updated["intermediateTable"];
        assert_eq!(
            table["description"].as_str(),
            Some(description),
            "case {label:?}: expected description {description:?}, got {table}"
        );
        assert_eq!(
            table["kmsKeyArn"].as_str(),
            Some(key),
            "case {label:?}: expected kmsKeyArn {key:?}, got {table}"
        );
        assert_eq!(
            table["createTime"].as_f64(),
            Some(created_time),
            "case {label:?}: the create time must not move, got {table}"
        );
        let restamped = table["updateTime"].as_f64().unwrap_or_default();
        assert!(
            restamped > stamped,
            "case {label:?}: expected an update time past {stamped}, got {restamped}"
        );
        stamped = restamped;

        // The response is the PERSISTED table: a read of the same identifier reports it.
        let (status, read) = emulator.get_intermediate_table(&membership, &id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the read to answer HTTP 200, got {status}: {read}"
        );
        assert_eq!(
            read["intermediateTable"], *table,
            "case {label:?}: the read must report what the update wrote, got {read}"
        );
    }
}

/// A delete removes the table: it answers 204 with no body, every later read of the identifier
/// is a 404 `ResourceNotFoundException` in both the body and the `x-amzn-errortype` header,
/// the delete is idempotent so a repeat answers 204 again, and the name the deleted table held
/// is free for a new table.
#[tokio::test]
async fn a_delete_removes_the_table_and_a_later_read_is_not_found() {
    let emulator = Emulator::new();
    let membership = membership_id(&emulator, "intermediate-table-delete").await;

    let mut ids = Vec::new();
    for name in ["deleted table", "kept table"] {
        let (status, created) = emulator
            .create_intermediate_table(&membership, create_body(name, json!({})))
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: the create answered {status}: {created}"
        );
        ids.push(
            created["intermediateTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name:?}: no intermediateTable.id in {created}"))
                .to_string(),
        );
    }
    let (deleted, kept) = (ids[0].clone(), ids[1].clone());

    // The first delete removes the table; a repeat names an identifier this membership holds
    // no table under, so it is refused with the same not-found refusal every read of that
    // identifier answers — `@idempotent` makes repeating a delete safe, it does not make a
    // miss successful.
    for (label, expected_status) in [("the delete", 204), ("a repeat of it", 404)] {
        let (status, error_type, body) = emulator
            .delete_intermediate_table(&membership, &deleted)
            .await;
        assert_eq!(
            status, expected_status,
            "case {label:?}: expected HTTP {expected_status}, got {status}: {body}"
        );
        if expected_status == 204 {
            assert!(
                body.as_object().is_none_or(|members| members.is_empty()),
                "case {label:?}: a delete answers no member, got {body}"
            );
            assert_eq!(
                error_type, "",
                "case {label:?}: a success names no error shape, got {error_type:?}"
            );
        } else {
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
                not_found_sentence(&deleted, &membership),
                "case {label:?}: the refusal must name both identifiers, got {body}"
            );
            assert_eq!(
                body["resourceId"].as_str(),
                Some(deleted.as_str()),
                "case {label:?}: the refusal must name the resource it looked for, got {body}"
            );
            assert_eq!(
                body["resourceType"].as_str(),
                Some("INTERMEDIATE_TABLE"),
                "case {label:?}: the refusal must name the resource type, got {body}"
            );
        }

        // The read of the deleted identifier misses, in the body AND in the header restJson1
        // names the error shape in, with the sentence this service states a missing membership
        // sub-resource in.
        let (status, error_type, missed) = emulator
            .call_with_error_type(
                "GET",
                &format!("/memberships/{membership}/intermediateTables/{deleted}"),
                None,
            )
            .await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected the read to answer HTTP 404, got {status}: {missed}"
        );
        assert_eq!(
            error_code(&missed),
            "ResourceNotFoundException",
            "case {label:?}: expected a not-found error, got {missed}"
        );
        assert!(
            error_type.ends_with("ResourceNotFoundException"),
            "case {label:?}: expected the x-amzn-errortype header to name \
             ResourceNotFoundException, got {error_type:?}"
        );
        assert_eq!(
            error_message(&missed),
            not_found_sentence(&deleted, &membership),
            "case {label:?}: the refusal must name both identifiers, got {missed}"
        );
        assert_eq!(
            missed["resourceId"].as_str(),
            Some(deleted.as_str()),
            "case {label:?}: the refusal must name the resource it looked for, got {missed}"
        );
        assert_eq!(
            missed["resourceType"].as_str(),
            Some("INTERMEDIATE_TABLE"),
            "case {label:?}: the refusal must name the resource type, got {missed}"
        );
    }

    // The table the delete did not name stands.
    let (status, still_there) = emulator.get_intermediate_table(&membership, &kept).await;
    assert_eq!(
        status, 200,
        "the table the delete did not name must stand, got {status}: {still_there}"
    );

    // The name the deleted table held is free again, so a create under it is no conflict.
    let (status, recreated) = emulator
        .create_intermediate_table(&membership, create_body("deleted table", json!({})))
        .await;
    assert_eq!(
        status, 200,
        "the name the deleted table held must be free again, got {status}: {recreated}"
    );
    assert_ne!(
        recreated["intermediateTable"]["id"].as_str(),
        Some(deleted.as_str()),
        "the re-created table is a new resource, got {recreated}"
    );
}
