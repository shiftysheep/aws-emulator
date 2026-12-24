// SPDX-License-Identifier: CC0-1.0

//! The destination side of an analysis log export: the OBJECT the write the clock owes an
//! export leaves in the caller's bucket.
//!
//! These drive Clean Rooms beside the object store that holds the destination
//! ([`crate::state::test_emulator`] mounts Amazon S3 on the same engine), so the exported
//! logs are staged and read through that store's OWN reads rather than asserted from this
//! service's state. The control-plane rules of the same slice — which grant may export, which
//! query has logs to export, how an export is addressed, and one export per destination at a
//! time — are driven end-to-end in this crate's integration suite
//! (`tests/all/analysis_log_exports.rs`), whose harness holds no bucket at all.

use ::serde_json::{json, Value};

use super::*;
use crate::state::test_emulator::{at, Emulator};

/// The destination bucket the exports below are written to.
const BUCKET: &str = "analysis-log-exports";

/// How long a poll waits for a transition the clock owes to have been materialized, and how
/// often it looks again. Generous rather than tight: the deadline is only the point at which
/// the transition is declared never to have happened, so a loaded host must not trip it.
const PATIENCE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// Create the destination bucket through the object store's OWN write.
async fn given_bucket(emulator: &Emulator, bucket: &str) {
    let (status, answered) = emulator.s3("PUT", &format!("/{bucket}"), b"").await;
    assert!(
        status == 200 || status == 409,
        "setup: the destination bucket must exist, got {status} with {}",
        String::from_utf8_lossy(&answered)
    );
}

/// A membership of a fresh collaboration whose creator holds `abilities`, as
/// `(membership id, collaboration id)`.
async fn given_membership(
    emulator: &Emulator,
    name: &str,
    abilities: &[&str],
) -> (String, String) {
    let (status, collaboration) = emulator
        .cleanrooms(
            "POST",
            "/collaborations",
            Some(json!({
                "name": name,
                "creatorDisplayName": "log-exporter",
                "creatorMemberAbilities": abilities,
                "members": [],
                "queryLogStatus": "ENABLED",
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateCollaboration answered {collaboration}"
    );
    let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

    let (status, membership) = emulator
        .cleanrooms(
            "POST",
            "/memberships",
            Some(json!({
                "collaborationIdentifier": collaboration_id,
                "queryLogStatus": "ENABLED",
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateMembership answered {membership}"
    );
    (
        at(&membership, "/membership/id").to_string(),
        collaboration_id,
    )
}

/// Start a protected query under `membership_id` and answer its id once the run the clock owes
/// it has happened — whatever outcome that run reached.
async fn given_settled_query(emulator: &Emulator, membership_id: &str) -> String {
    let (status, started) = emulator
        .cleanrooms(
            "POST",
            &format!("/memberships/{membership_id}/protectedQueries"),
            Some(json!({
                "type": "SQL",
                "sqlParameters": { "queryString": "SELECT COUNT(*) FROM orders" },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: StartProtectedQuery answered {status} with {started}"
    );
    let query_id = at(&started, "/protectedQuery/id").to_string();

    let deadline = ::std::time::Instant::now() + PATIENCE;
    loop {
        let (status, read) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/protectedQueries/{query_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: GetProtectedQuery answered {status} with {read}"
        );
        if protected_query_is_terminal(at(&read, "/protectedQuery/status")) {
            return query_id;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "setup: the query never settled, last read {read}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The `StartAnalysisLogExport` body for `analysis_id` into `bucket` under `key_prefix`.
fn export_request(analysis_id: &str, bucket: &str, key_prefix: Option<&str>) -> Value {
    let mut s3 = json!({ "bucket": bucket });
    if let Some(prefix) = key_prefix {
        s3["keyPrefix"] = json!(prefix);
    }
    json!({
        "analysisId": analysis_id,
        "analysisType": LOG_EXPORT_ANALYSIS_TYPE_PROTECTED_QUERY,
        "resultConfiguration": { "outputConfiguration": { "s3": s3 } },
    })
}

/// Read the export until it reports a terminal status, and answer it. Waits for the
/// CONDITION, never for a fixed time.
async fn poll_until_settled(emulator: &Emulator, membership_id: &str, export_id: &str) -> Value {
    let deadline = ::std::time::Instant::now() + PATIENCE;
    loop {
        let (status, read) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/analysislogexports/{export_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "expected GetAnalysisLogExport 200 while waiting for the write, got {status} with \
             {read}"
        );
        let export = read["analysisLogExport"].clone();
        if analysis_log_export_is_terminal(at(&export, "/status")) {
            return export;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "the export never settled, last read {export}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: a started export settles SUCCESS only once the exported logs really sit in the
/// destination bucket, at the documented path — the key prefix the caller named, then the
/// collaboration, the protected query and the export id — and those bytes are the REDACTED run
/// record of the exported query, read off the store rather than invented.
///
/// The rows differ in the destination the logs were asked for: no key prefix at all, a prefix,
/// and a prefix that already ends in the separator — the path is the same folder either way,
/// and each export writes its own object because the path carries the export id.
#[tokio::test]
async fn a_started_export_writes_the_redacted_run_record_of_the_query_it_exported() {
    let emulator = Emulator::new();
    given_bucket(&emulator, BUCKET).await;
    let (membership_id, collaboration_id) = given_membership(
        &emulator,
        "export-destinations",
        &[ABILITY_CAN_QUERY, ABILITY_CAN_EXPORT_QUERY_ANALYSIS_LOG],
    )
    .await;

    for (case, key_prefix) in [
        ("no key prefix", None),
        ("a key prefix", Some("spark/2026")),
        ("a key prefix ending in the separator", Some("spark/")),
    ] {
        let query_id = given_settled_query(&emulator, &membership_id).await;
        let request = export_request(&query_id, BUCKET, key_prefix);
        let (status, started) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/analysislogexports"),
                Some(request.clone()),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartAnalysisLogExport 200, got {status} with {started}"
        );
        let export = started["analysisLogExport"].clone();
        let export_id = at(&export, "/analysisLogExportId").to_string();
        assert_eq!(
            at(&export, "/status"),
            ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS,
            "case {case:?}: a started export is IN_PROGRESS, got {export}"
        );

        let settled = poll_until_settled(&emulator, &membership_id, &export_id).await;
        assert_eq!(
            at(&settled, "/status"),
            ANALYSIS_LOG_EXPORT_STATUS_SUCCESS,
            "case {case:?}: an export whose object was written succeeds, got {settled}"
        );
        assert!(
            settled.get("error").is_none(),
            "case {case:?}: a successful export carries no error, got {settled}"
        );

        let key =
            analysis_log_export_object_key(key_prefix, &collaboration_id, &query_id, &export_id);
        let (object_status, object) = emulator.s3("GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            object_status,
            200,
            "case {case:?}: the exported logs are readable at {key:?}, got {object_status} with {}",
            String::from_utf8_lossy(&object)
        );

        // The bytes are the run record of the query that was exported: the identities it ran
        // under and the outcome its run reached, every one of them read off the store.
        let logged: Value = ::serde_json::from_slice(&object)
            .unwrap_or_else(|error| panic!("case {case:?}: the object is JSON: {error}"));
        assert_eq!(
            logged["protectedQueryId"].as_str(),
            Some(query_id.as_str()),
            "case {case:?}: the logs name the query they were exported for, got {logged}"
        );
        assert_eq!(
            logged["collaborationId"].as_str(),
            Some(collaboration_id.as_str()),
            "case {case:?}: the logs name the collaboration the query ran in, got {logged}"
        );
        assert_eq!(
            logged["membershipId"].as_str(),
            Some(membership_id.as_str()),
            "case {case:?}: the logs name the membership that ran the query, got {logged}"
        );
        assert_eq!(
            logged["analysisLogExportId"].as_str(),
            Some(export_id.as_str()),
            "case {case:?}: the logs name the export that wrote them, got {logged}"
        );
        // The status in the object is the one the store holds for that query, so the logs
        // cannot report a run that did not happen.
        let (status, read_query) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/protectedQueries/{query_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetProtectedQuery answered {status} with {read_query}"
        );
        assert_eq!(
            logged["status"].as_str(),
            Some(at(&read_query, "/protectedQuery/status")),
            "case {case:?}: the logs report the status the query really reached, got {logged}"
        );
        // The statement and its parameters are what the export redacts, so they are not in
        // the object at all.
        assert!(
            !String::from_utf8_lossy(&object).contains("SELECT"),
            "case {case:?}: the exported logs are redacted, got {}",
            String::from_utf8_lossy(&object)
        );
    }
}

/// RULE: the path an export writes under carries the export id, so exporting one query twice
/// leaves two objects rather than overwriting the first — the documented reason the id is part
/// of the path.
#[tokio::test]
async fn exporting_one_query_twice_leaves_both_objects() {
    let emulator = Emulator::new();
    given_bucket(&emulator, BUCKET).await;
    let (membership_id, collaboration_id) = given_membership(
        &emulator,
        "export-twice",
        &[ABILITY_CAN_QUERY, ABILITY_CAN_EXPORT_QUERY_ANALYSIS_LOG],
    )
    .await;
    let query_id = given_settled_query(&emulator, &membership_id).await;

    let mut keys = Vec::new();
    for round in 0..2 {
        let (status, started) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/analysislogexports"),
                // A different key prefix per round, which is what the model documents for two
                // exports of one query at once.
                Some(export_request(
                    &query_id,
                    BUCKET,
                    Some(&format!("spark/{round}")),
                )),
            )
            .await;
        assert_eq!(
            status, 200,
            "round {round}: expected StartAnalysisLogExport 200, got {status} with {started}"
        );
        let export_id = at(&started, "/analysisLogExport/analysisLogExportId").to_string();
        let settled = poll_until_settled(&emulator, &membership_id, &export_id).await;
        assert_eq!(
            at(&settled, "/status"),
            ANALYSIS_LOG_EXPORT_STATUS_SUCCESS,
            "round {round}: the export succeeds, got {settled}"
        );
        keys.push(analysis_log_export_object_key(
            Some(&format!("spark/{round}")),
            &collaboration_id,
            &query_id,
            &export_id,
        ));
    }

    assert_ne!(
        keys[0], keys[1],
        "two exports of one query write two paths, got {keys:?}"
    );
    for (round, key) in keys.iter().enumerate() {
        let (status, object) = emulator.s3("GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            status,
            200,
            "round {round}: the logs of each export stay readable at {key:?}, got {status} with {}",
            String::from_utf8_lossy(&object)
        );
    }
}
