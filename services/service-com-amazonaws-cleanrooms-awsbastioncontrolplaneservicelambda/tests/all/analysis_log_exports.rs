// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Clean Rooms analysis-log-export slice
//! (`StartAnalysisLogExport` / `GetAnalysisLogExport`).
//!
//! The rule under test: an export of a protected query's analysis logs is RECORDED against
//! persisted state and every member of the response is computed from it — the export is
//! served only to a membership whose collaboration granted it the
//! `CAN_EXPORT_QUERY_ANALYSIS_LOG` ability and only for a query the store holds in a status
//! a RUN reached, it is reported IN_PROGRESS as the operation documents, a later
//! `GetAnalysisLogExport` reports exactly what the start call recorded, and the status it
//! settles in is the outcome of the WRITE the clock owes it rather than one a read invents.
//!
//! Each table varies what the rule generalises over (which abilities the collaboration
//! granted, which status the query is stored in, which destination the logs go to, which
//! membership the export is addressed under), so no row is the one recorded case.
//!
//! The sentence a lookup answers with when the identifier names no export of the membership in
//! the path is its own table at the end of this suite
//! ([`an_export_lookup_that_resolves_to_nothing_states_the_requested_export_and_membership`]).
//!
//! The object the write leaves in the caller's bucket is asserted where a bucket can be
//! staged through the object store's own write — the unit tests of
//! `crate::state::analysis_log_exports`, whose harness mounts Amazon S3 beside Clean Rooms.
//! Here no bucket is held at all, which is itself a row of the rule: an export whose
//! destination does not exist settles FAILED with the reason the write was refused for.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{error_code, error_message, Emulator};
use super::protected_queries::{poll_until_terminal, start_query};

/// A well-formed `UUID`/`MembershipIdentifier` (36 characters, lowercase hex, the pattern
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) that no call ever
/// created, so only state decides the answer.
const ABSENT_UUID: &str = "3c2b1a09-8f7e-4d6c-9b8a-7c6d5e4f3a2b";

/// The destination bucket the exports below name. Nothing in this harness holds it: the
/// object store is mounted in the unit tests of the state slice, so here the write the clock
/// owes an export is one the store refuses — which is the FAILED row of the rule.
const BUCKET: &str = "analysis-log-exports";

/// Create a collaboration whose creator holds `abilities` and join it, answering the stored
/// membership id.
async fn join(emulator: &Emulator, name: &str, abilities: &[&str]) -> String {
    let (status, created) = emulator
        .create_collaboration(json!({
            "name": name,
            "creatorDisplayName": "log-exporter",
            "creatorMemberAbilities": abilities,
            "members": [],
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateCollaboration must succeed, got {status} with {created}"
    );

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": created["collaboration"]["id"],
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateMembership must succeed, got {status} with {joined}"
    );
    joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no membership.id in {joined}"))
        .to_string()
}

/// Start a protected query under `membership_id` and answer its id once the run the clock
/// owes it has happened — whatever outcome that run reached.
async fn settled_query(emulator: &Emulator, membership_id: &str) -> String {
    let (status, started) = start_query(
        emulator,
        membership_id,
        json!({
            "type": "SQL",
            "sqlParameters": { "queryString": "SELECT COUNT(*) FROM orders" },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: StartProtectedQuery must succeed, got {status} with {started}"
    );
    let query_id = started["protectedQuery"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no protectedQuery.id in {started}"))
        .to_string();
    poll_until_terminal(emulator, membership_id, &query_id).await;
    query_id
}

/// The `StartAnalysisLogExport` body for `analysis_id` into `bucket` under `key_prefix`.
fn export_request(analysis_id: &str, bucket: &str, key_prefix: Option<&str>) -> Value {
    let mut s3 = json!({ "bucket": bucket });
    if let Some(prefix) = key_prefix {
        s3["keyPrefix"] = json!(prefix);
    }
    json!({
        "analysisId": analysis_id,
        "analysisType": cleanrooms_state::LOG_EXPORT_ANALYSIS_TYPE_PROTECTED_QUERY,
        "resultConfiguration": { "outputConfiguration": { "s3": s3 } },
    })
}

/// `StartAnalysisLogExport` under `membership_id`.
async fn start_export(emulator: &Emulator, membership_id: &str, body: Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/analysislogexports"),
            Some(body),
        )
        .await
}

/// `GetAnalysisLogExport` under `membership_id`.
async fn get_export(emulator: &Emulator, membership_id: &str, export_id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/analysislogexports/{export_id}"),
            None,
        )
        .await
}

/// How long a poll waits for the write an export is owed to have been attempted, and how
/// often it looks again. Generous rather than tight: the deadline is only the point at which
/// the write is declared never to have happened, so a loaded host must not trip it.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(120);
const POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// Read the export until it reports a terminal status, and answer it. Waits for the
/// CONDITION, never for a fixed time.
async fn poll_until_settled(emulator: &Emulator, membership_id: &str, export_id: &str) -> Value {
    let deadline = std::time::Instant::now() + PATIENCE;
    loop {
        let (status, read) = get_export(emulator, membership_id, export_id).await;
        assert_eq!(
            status, 200,
            "expected GetAnalysisLogExport 200 while waiting for the write, got {status} with \
             {read}"
        );
        let export = read["analysisLogExport"].clone();
        if export["status"]
            .as_str()
            .is_some_and(cleanrooms_state::analysis_log_export_is_terminal)
        {
            return export;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the export never settled, last read {export}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: `StartAnalysisLogExport` is served only to a membership whose collaboration granted
/// it the `CAN_EXPORT_QUERY_ANALYSIS_LOG` ability, and every other grant is refused as this
/// service refuses an operation the caller's grant does not carry — decided from the STORED
/// grant, with nothing persisted for a refused call.
///
/// The rows span the `MemberAbility` catalog: each of the other three abilities beside the
/// query ability that lets the row run a query at all, the export ability itself, and every
/// declared ability at once.
#[tokio::test]
async fn an_analysis_log_export_needs_the_export_ability_the_collaboration_granted() {
    let emulator = Emulator::new();

    let rows: [(&str, Vec<&str>); 5] = [
        ("only the query ability", vec!["CAN_QUERY"]),
        (
            "the results ability beside it",
            vec!["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
        ),
        (
            "the job ability beside it",
            vec!["CAN_QUERY", "CAN_RUN_JOB"],
        ),
        (
            "the export ability",
            vec!["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
        ),
        (
            "every declared ability",
            vec![
                "CAN_QUERY",
                "CAN_RECEIVE_RESULTS",
                "CAN_RUN_JOB",
                "CAN_EXPORT_QUERY_ANALYSIS_LOG",
            ],
        ),
    ];

    for (index, (case, abilities)) in rows.iter().enumerate() {
        let membership_id = join(&emulator, &format!("abilities-{index}"), abilities).await;
        let query_id = settled_query(&emulator, &membership_id).await;
        let (status, body) = start_export(
            &emulator,
            &membership_id,
            export_request(&query_id, BUCKET, Some("spark")),
        )
        .await;

        if abilities.contains(&"CAN_EXPORT_QUERY_ANALYSIS_LOG") {
            assert_eq!(
                status, 200,
                "case {case:?}: a member granted the export ability may export, got {status} with \
                 {body}"
            );
            assert_eq!(
                body["analysisLogExport"]["status"].as_str(),
                Some(cleanrooms_state::ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS),
                "case {case:?}: a started export is reported IN_PROGRESS, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a member without the export ability cannot export, got {status} \
                 with {body}"
            );
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?}: unexpected error code, got {body}"
            );
            assert_eq!(
                body["reason"].as_str(),
                Some(cleanrooms_state::ACCESS_DENIED_REASON_INSUFFICIENT_PERMISSIONS),
                "case {case:?}: unexpected reason, got {body}"
            );
            assert!(
                error_message(&body)
                    .contains(cleanrooms_state::ABILITY_CAN_EXPORT_QUERY_ANALYSIS_LOG)
                    && error_message(&body).contains(&membership_id),
                "case {case:?}: the denial names the refused membership and the ability to \
                 add, got {}",
                error_message(&body)
            );
            assert!(
                emulator.store().lock().analysis_log_exports.is_empty(),
                "case {case:?}: a refused export persists nothing"
            );
        }
    }
}

/// RULE: analysis logs exist only for a protected query that reached the EXECUTION stage, so
/// an export is started only for a query the store holds in one of those statuses and refused
/// for every other one, with the refusal naming the status the query is stored in.
///
/// The rows span the whole `ProtectedQueryStatus` catalog (SUBMITTED | STARTED | CANCELLING |
/// CANCELLED | FAILED | SUCCESS | TIMED_OUT), each driven by the status the STORE holds for
/// the query rather than by anything in the request.
#[tokio::test]
async fn an_analysis_log_export_needs_a_query_that_reached_the_execution_stage() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "query-statuses",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;

    let statuses = [
        "SUBMITTED",
        "STARTED",
        "CANCELLING",
        "CANCELLED",
        "FAILED",
        "SUCCESS",
        "TIMED_OUT",
    ];

    for (index, status) in statuses.iter().enumerate() {
        let query_id = settled_query(&emulator, &membership_id).await;
        {
            // The stored status is what the rule turns on, so each row is driven by setting
            // it; the clock owes the query nothing further.
            let store = emulator.store();
            let mut store = store.lock();
            let record = store
                .protected_queries
                .get_mut(&query_id)
                .unwrap_or_else(|| panic!("case {status:?}: the started query is stored"));
            record.terminal_due = None;
            record.query.status = (*status).to_string();
        }

        let (answered, body) = start_export(
            &emulator,
            &membership_id,
            export_request(&query_id, BUCKET, Some(&format!("spark/{index}"))),
        )
        .await;

        if cleanrooms_state::protected_query_produced_analysis_logs(status) {
            assert_eq!(
                answered, 200,
                "case {status:?}: a query that ran has logs to export, got {answered} with {body}"
            );
            assert_eq!(
                body["analysisLogExport"]["analysisId"].as_str(),
                Some(query_id.as_str()),
                "case {status:?}: the export names the query it was started for, got {body}"
            );
        } else {
            assert_eq!(
                answered, 400,
                "case {status:?}: a query that produced no logs cannot be exported, got \
                 {answered} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {status:?}: unexpected error code, got {body}"
            );
            assert_eq!(
                error_message(&body),
                cleanrooms_state::analysis_logs_not_exportable_message(&query_id, status),
                "case {status:?}: unexpected refusal, got {body}"
            );
        }
    }
}

/// RULE: a started export is reported IN_PROGRESS, a later read reports exactly the record
/// the start wrote, and the status it settles in is the outcome of its own WRITE — here a
/// destination bucket the object store does not hold, so the export settles FAILED carrying
/// the reason that write was refused for, and never SUCCESS for logs nothing wrote.
#[tokio::test]
async fn an_export_to_a_destination_that_does_not_exist_settles_failed() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "missing-destination",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;

    // The rows differ in the destination the logs were asked for; none of these buckets
    // exists, so each export has to settle on the same failure.
    for (case, key_prefix) in [
        ("no key prefix", None),
        ("a key prefix", Some("spark/2026")),
        ("a key prefix ending in the separator", Some("spark/")),
    ] {
        let query_id = settled_query(&emulator, &membership_id).await;
        let request = export_request(&query_id, BUCKET, key_prefix);
        let (status, started) = start_export(&emulator, &membership_id, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartAnalysisLogExport 200, got {status} with {started}"
        );
        let export = started["analysisLogExport"].clone();
        let export_id = export["analysisLogExportId"]
            .as_str()
            .unwrap_or_else(|| panic!("no analysisLogExportId in {export}"))
            .to_string();

        assert_eq!(
            export["status"].as_str(),
            Some(cleanrooms_state::ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS),
            "case {case:?}: a started export is IN_PROGRESS, got {export}"
        );
        assert_eq!(
            export["createTime"], export["updateTime"],
            "case {case:?}: nothing has moved the export yet, got {export}"
        );
        assert!(
            export.get("error").is_none(),
            "case {case:?}: only a FAILED export carries an error, got {export}"
        );
        assert_eq!(
            export["membershipId"].as_str(),
            Some(membership_id.as_str()),
            "case {case:?}: the export names the membership it was started under, got {export}"
        );
        assert_eq!(
            export["resultConfiguration"], request["resultConfiguration"],
            "case {case:?}: the export reports the destination it was given, got {export}"
        );

        let settled = poll_until_settled(&emulator, &membership_id, &export_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some(cleanrooms_state::ANALYSIS_LOG_EXPORT_STATUS_FAILED),
            "case {case:?}: an export whose object could not be written fails, got {settled}"
        );
        assert_eq!(
            settled["error"]["code"].as_str(),
            Some(cleanrooms_state::ANALYSIS_LOG_EXPORT_ERROR_CODE_RESOURCE_NOT_FOUND),
            "case {case:?}: the failure names what refused the write, got {settled}"
        );
        assert_eq!(
            settled["analysisLogExportId"].as_str(),
            Some(export_id.as_str()),
            "case {case:?}: the export keeps the identity the start minted, got {settled}"
        );
        assert_eq!(
            settled["resultConfiguration"], request["resultConfiguration"],
            "case {case:?}: a settled export keeps the destination it was given, got {settled}"
        );

        let (status, read) = get_export(&emulator, &membership_id, &export_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAnalysisLogExport 200, got {status} with {read}"
        );
        assert_eq!(
            read["analysisLogExport"], settled,
            "case {case:?}: the read reports the settled export, got {read}"
        );
    }
}

/// RULE: only one export of one query runs to one destination at a time, so a second start to
/// the same bucket and key prefix is refused while the first is still running and one to any
/// other destination is served.
#[tokio::test]
async fn one_export_of_a_query_runs_to_one_destination_at_a_time() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "one-at-a-time",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;
    let query_id = settled_query(&emulator, &membership_id).await;

    // An export still running: recorded exactly as a start records one, with its write owed
    // far enough ahead that the rows below are decided by the rule rather than by the clock.
    let (status, started) = start_export(
        &emulator,
        &membership_id,
        export_request(&query_id, BUCKET, Some("spark")),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: StartAnalysisLogExport must succeed, got {status} with {started}"
    );
    let running = started["analysisLogExport"]["analysisLogExportId"]
        .as_str()
        .unwrap_or_else(|| panic!("no analysisLogExportId in {started}"))
        .to_string();
    {
        let store = emulator.store();
        let mut store = store.lock();
        if let Some(record) = store.analysis_log_exports.get_mut(&running) {
            record.write_due =
                Some(std::time::SystemTime::now() + std::time::Duration::from_secs(3_600));
        }
    }

    let rows: [(&str, &str, Option<&str>, bool); 4] = [
        ("the same bucket and prefix", BUCKET, Some("spark"), false),
        (
            "the same bucket, another prefix",
            BUCKET,
            Some("spark-2"),
            true,
        ),
        ("the same bucket, no prefix", BUCKET, None, true),
        ("another bucket", "other-export-bucket", Some("spark"), true),
    ];

    for (case, bucket, key_prefix, served) in rows {
        let (status, body) = start_export(
            &emulator,
            &membership_id,
            export_request(&query_id, bucket, key_prefix),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: another destination is a second export, got {status} with {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: one destination takes one export at a time, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: unexpected error code, got {body}"
            );
            assert_eq!(
                error_message(&body),
                cleanrooms_state::analysis_log_export_destination_busy_message(&query_id, &running),
                "case {case:?}: the refusal names the export already running, got {body}"
            );
        }
    }
}

/// RULE: an export is a sub-resource of ONE membership, so both operations answer the modelled
/// 404 for a membership the store does not hold, for an identifier that names no export of the
/// membership in the path, and for an analysis that membership never ran.
#[tokio::test]
async fn an_analysis_log_export_is_addressed_under_the_membership_that_started_it() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "addressing",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;
    let other_membership_id = join(
        &emulator,
        "addressing-other",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;
    let query_id = settled_query(&emulator, &membership_id).await;

    let (status, started) = start_export(
        &emulator,
        &membership_id,
        export_request(&query_id, BUCKET, Some("spark")),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: StartAnalysisLogExport must succeed, got {status} with {started}"
    );
    let export_id = started["analysisLogExport"]["analysisLogExportId"]
        .as_str()
        .unwrap_or_else(|| panic!("no analysisLogExportId in {started}"))
        .to_string();

    // Each row: the membership in the path, the export identifier, and the status the read
    // must answer.
    let rows: [(&str, &str, &str, u16); 4] = [
        (
            "the membership that started it",
            &membership_id,
            &export_id,
            200,
        ),
        (
            "another membership of the same account",
            &other_membership_id,
            &export_id,
            404,
        ),
        (
            "a membership the store does not hold",
            ABSENT_UUID,
            &export_id,
            404,
        ),
        (
            "an export identifier nothing holds",
            &membership_id,
            ABSENT_UUID,
            404,
        ),
    ];

    for (case, path_membership, path_export, expected) in rows {
        let (status, body) = get_export(&emulator, path_membership, path_export).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} with {body}"
        );
        if expected == 404 {
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: unexpected error code, got {body}"
            );
        }
    }

    // And the start itself is addressed the same way.
    for (case, path_membership, analysis_id) in [
        ("a membership nothing holds", ABSENT_UUID, query_id.as_str()),
        (
            "an analysis the membership never ran",
            membership_id.as_str(),
            ABSENT_UUID,
        ),
    ] {
        let (status, body) = start_export(
            &emulator,
            path_membership,
            export_request(analysis_id, BUCKET, Some("spark")),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error code, got {body}"
        );
    }
}

/// `ListAnalysisLogExports` under `membership_id`, with the query string `query` (already
/// encoded, without the leading `?`).
async fn list_exports(emulator: &Emulator, membership_id: &str, query: &str) -> (u16, Value) {
    let path = if query.is_empty() {
        format!("/memberships/{membership_id}/analysislogexports")
    } else {
        format!("/memberships/{membership_id}/analysislogexports?{query}")
    };
    emulator.call("GET", &path, None).await
}

/// The `analysisLogExportId` of every row a listing reports, in the order it reports them.
fn listed_ids(body: &Value) -> Vec<String> {
    body["analysisLogExports"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|row| {
            row["analysisLogExportId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE: the listing reports the STORED exports of the membership in the path and nothing else
/// — most recent first, as the operation documents, each row the summary projection of the
/// stored record, narrowed by whichever of the two documented filters the query carries, and
/// paged in that one order so a token resumes where the previous page stopped.
///
/// The rows differ along what the rule generalises over: which filter the query carries
/// (none, the analysis, the status, both), which page size it asks for, and which membership
/// it is addressed under — including one the store does not hold.
#[tokio::test]
async fn the_listing_reports_the_stored_exports_of_its_membership() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "listing",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;
    let other_membership_id = join(
        &emulator,
        "listing-other",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;

    // Nothing started yet: the listing is served and empty, and carries no token.
    let (status, empty) = list_exports(&emulator, &membership_id, "").await;
    assert_eq!(
        status, 200,
        "case nothing started: expected 200, got {status} with {empty}"
    );
    assert!(
        listed_ids(&empty).is_empty() && empty["nextToken"].is_null(),
        "case nothing started: expected an empty page with no token, got {empty}"
    );

    // Two queries under this membership, and exports to three different destinations, so one
    // query carries two exports and the analysis filter has something to narrow.
    let first_query = settled_query(&emulator, &membership_id).await;
    let second_query = settled_query(&emulator, &membership_id).await;
    let mut started: Vec<(String, String)> = Vec::new();
    for (analysis_id, prefix) in [
        (&first_query, "spark-a"),
        (&first_query, "spark-b"),
        (&second_query, "spark-c"),
    ] {
        let (status, body) = start_export(
            &emulator,
            &membership_id,
            export_request(analysis_id, BUCKET, Some(prefix)),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {prefix:?}: StartAnalysisLogExport must succeed, got {status} with {body}"
        );
        started.push((
            body["analysisLogExport"]["analysisLogExportId"]
                .as_str()
                .unwrap_or_else(|| panic!("no analysisLogExportId in {body}"))
                .to_string(),
            analysis_id.clone(),
        ));
    }
    // One export under the other membership, which no listing of this one may report.
    let other_query = settled_query(&emulator, &other_membership_id).await;
    let (status, body) = start_export(
        &emulator,
        &other_membership_id,
        export_request(&other_query, BUCKET, Some("spark-other")),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the other membership's export must start, got {status} with {body}"
    );
    let other_export_id = body["analysisLogExport"]["analysisLogExportId"]
        .as_str()
        .unwrap_or_else(|| panic!("no analysisLogExportId in {body}"))
        .to_string();

    // Every export's write is owed; wait for the CONDITION so the status filter is decided by
    // settled state rather than by how fast the host runs.
    for (export_id, _) in &started {
        poll_until_settled(&emulator, &membership_id, export_id).await;
    }
    poll_until_settled(&emulator, &other_membership_id, &other_export_id).await;

    // Most recent first: the reverse of the order they were started in.
    let newest_first: Vec<String> = started
        .iter()
        .rev()
        .map(|(id, _)| id.clone())
        .collect();

    let first_query_exports: Vec<String> = started
        .iter()
        .rev()
        .filter(|(_, analysis_id)| analysis_id == &first_query)
        .map(|(id, _)| id.clone())
        .collect();

    // No bucket is held in this harness, so every write was refused and every export settled
    // FAILED — which is what the status filter is read against here.
    let rows: [(&str, String, Vec<String>); 6] = [
        ("no filter", String::new(), newest_first.clone()),
        (
            "the analysis filter",
            format!("analysisIdentifier={first_query}"),
            first_query_exports,
        ),
        (
            "the analysis filter on a query with no export",
            format!("analysisIdentifier={other_query}"),
            Vec::new(),
        ),
        (
            "the settled status",
            "status=FAILED".to_string(),
            newest_first.clone(),
        ),
        (
            "a status no export is in",
            "status=SUCCESS".to_string(),
            Vec::new(),
        ),
        (
            "both filters at once",
            format!("analysisIdentifier={second_query}&status=FAILED"),
            vec![started[2].0.clone()],
        ),
    ];

    for (case, query, expected) in rows {
        let (status, body) = list_exports(&emulator, &membership_id, &query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        assert_eq!(
            listed_ids(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }

    // Each row is the summary projection of the stored export: the members the summary shape
    // declares, read back from the record the read of that export reports.
    let (_, listed) = list_exports(&emulator, &membership_id, "").await;
    for row in listed["analysisLogExports"].as_array().unwrap_or(&Vec::new()) {
        let export_id = row["analysisLogExportId"].as_str().unwrap_or_default();
        let (status, read) = get_export(&emulator, &membership_id, export_id).await;
        assert_eq!(
            status, 200,
            "case {export_id:?}: the read must serve the listed export, got {status} with {read}"
        );
        let stored = &read["analysisLogExport"];
        for member in [
            "analysisLogExportId",
            "analysisId",
            "analysisType",
            "status",
            "createTime",
        ] {
            assert_eq!(
                row[member], stored[member],
                "case {export_id:?}: the summary's {member} must be the stored one, got {row} \
                 against {stored}"
            );
        }
        assert!(
            row.get("membershipId").is_none() && row.get("resultConfiguration").is_none(),
            "case {export_id:?}: a summary carries only the members its shape declares, got {row}"
        );
    }

    // Paging walks the same order one row at a time, and the last page carries no token.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            Some(next) => format!("maxResults=1&nextToken={next}"),
            None => "maxResults=1".to_string(),
        };
        let (status, page) = list_exports(&emulator, &membership_id, &query).await;
        assert_eq!(
            status, 200,
            "case paging: expected 200, got {status} with {page}"
        );
        let ids = listed_ids(&page);
        assert!(
            ids.len() <= 1,
            "case paging: a page of one carries at most one row, got {page}"
        );
        paged.extend(ids);
        token = page["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            paged.len() <= newest_first.len(),
            "case paging: the walk must terminate, got {paged:?}"
        );
    }
    assert_eq!(
        paged, newest_first,
        "case paging: paging must walk the listing's own order, got {paged:?}"
    );

    // The other membership reports only its own export.
    let (status, theirs) = list_exports(&emulator, &other_membership_id, "").await;
    assert_eq!(
        status, 200,
        "case the other membership: expected 200, got {status} with {theirs}"
    );
    assert_eq!(
        listed_ids(&theirs),
        vec![other_export_id],
        "case the other membership: a listing reports only its own exports, got {theirs}"
    );

    // A membership the store does not hold reaches no listing at all.
    let (status, refused) = list_exports(&emulator, ABSENT_UUID, "").await;
    assert_eq!(
        status, 404,
        "case a membership nothing holds: expected 404, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case a membership nothing holds: unexpected error code, got {refused}"
    );

    // A token no page of this listing handed out is refused rather than silently restarting.
    let (status, refused) = list_exports(&emulator, &membership_id, "nextToken=00").await;
    assert_eq!(
        status, 400,
        "case an unknown token: expected 400, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case an unknown token: unexpected error code, got {refused}"
    );
}

/// Identifiers in the model's `AnalysisLogExportIdentifier` form (`len 36..36`, pattern
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`, from
/// `smithy_query(query="shape",shape="AnalysisLogExportIdentifier")`) that no start in this
/// suite mints, so the lookup reaches the not-found path with validation satisfied.
const NEVER_MINTED_EXPORT_IDS: [&str; 4] = [
    "00000000-0000-0000-0000-000000000000",
    "ffffffff-ffff-ffff-ffff-ffffffffffff",
    "0123456f-89ab-cdef-0123-456789abcdef",
    "5e5e5e5e-7c7c-4d4d-9a9a-000000000001",
];

/// The fixed text of the refusal: everything that is not one of the two identifiers the
/// request carried.
const MESSAGE_HEAD: &str = "Query analysis log export '";
const MESSAGE_JOIN: &str = "' not found for membership '";
const MESSAGE_TAIL: &str = "'. Verify that the export ID is correct and try again.";

/// RULE: a lookup for an analysis log export that resolves to nothing under the membership in
/// the path is refused with the service's one sentence for that class — the export class, the
/// requested export identifier and the membership identifier, each quoted and in that order,
/// then the clause that says which of the two to check — with both variable parts taken from
/// the request's own path labels and nothing else interpolated.
///
/// The rows differ along what the rule generalises over: the FORM of the export identifier
/// (four ids nothing ever minted, and an id that names an export of ANOTHER membership) and
/// WHICH membership the request addresses it through, so the two identifiers appear in both
/// orders across the table and the recorded case is one row among several.
#[tokio::test]
async fn an_export_lookup_that_resolves_to_nothing_states_the_requested_export_and_membership() {
    let emulator = Emulator::new();
    let membership_id = join(
        &emulator,
        "export-not-found-message",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;
    let other_membership_id = join(
        &emulator,
        "export-not-found-message-other",
        &["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
    )
    .await;

    // One real export per membership, so a row can address each through the other.
    let mut started_ids = Vec::new();
    for membership in [&membership_id, &other_membership_id] {
        let query_id = settled_query(&emulator, membership).await;
        let (status, started) = start_export(
            &emulator,
            membership,
            export_request(&query_id, BUCKET, Some("spark")),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: StartAnalysisLogExport must succeed, got {status} with {started}"
        );
        started_ids.push(
            started["analysisLogExport"]["analysisLogExportId"]
                .as_str()
                .unwrap_or_else(|| panic!("no analysisLogExportId in {started}"))
                .to_string(),
        );
    }
    let (kept, elsewhere) = (started_ids[0].clone(), started_ids[1].clone());

    // (row label, the membership the request addresses, the export identifier it addresses).
    let mut rows: Vec<(String, String, String)> = NEVER_MINTED_EXPORT_IDS
        .iter()
        .map(|id| {
            (
                format!("never minted {id}"),
                membership_id.clone(),
                id.to_string(),
            )
        })
        .collect();
    rows.push((
        "held by another membership".to_string(),
        membership_id.clone(),
        elsewhere.clone(),
    ));
    rows.push((
        "this membership's export addressed through the other one".to_string(),
        other_membership_id.clone(),
        kept.clone(),
    ));

    for (case, addressed_membership, export) in &rows {
        let (status, refused) = get_export(&emulator, addressed_membership, export).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused}"
        );

        let message = error_message(&refused);
        let expected =
            format!("{MESSAGE_HEAD}{export}{MESSAGE_JOIN}{addressed_membership}{MESSAGE_TAIL}");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The same sentence the state slice composes, so every lookup of the class agrees.
        assert_eq!(
            message,
            cleanrooms_state::analysis_log_export_not_found_message(export, addressed_membership),
            "case {case:?}: the refusal must be the class's one sentence, got {message:?}"
        );
        // The two variable parts are the REQUEST's, in the frame's order: the export
        // identifier first, the membership the lookup was scoped to second.
        assert!(
            message.starts_with(&format!("{MESSAGE_HEAD}{export}{MESSAGE_JOIN}")),
            "case {case:?}: expected the requested export id right after {MESSAGE_HEAD:?}, got \
             {message:?}"
        );
        assert!(
            message.ends_with(&format!("{addressed_membership}{MESSAGE_TAIL}")),
            "case {case:?}: expected the addressed membership before {MESSAGE_TAIL:?}, got \
             {message:?}"
        );

        assert_eq!(
            refused["resourceId"].as_str(),
            Some(export.as_str()),
            "case {case:?}: expected the requested export id as resourceId, got {:?}",
            refused.get("resourceId")
        );
        assert_eq!(
            refused["resourceType"].as_str(),
            Some("MEMBERSHIP"),
            "case {case:?}: expected resourceType MEMBERSHIP, got {:?}",
            refused.get("resourceType")
        );
    }

    // Nothing the refusals touched moved: each export still reads back under the membership
    // that started it, so the sentence above belongs to the lookup and not to the store.
    for (membership, export) in [(&membership_id, &kept), (&other_membership_id, &elsewhere)] {
        let (status, read) = get_export(&emulator, membership, export).await;
        assert_eq!(
            status, 200,
            "the export {export} must survive every refusal, got {status} with {read}"
        );
        assert_eq!(
            read["analysisLogExport"]["analysisLogExportId"].as_str(),
            Some(export.as_str()),
            "the export {export} must read back as itself, got {read}"
        );
    }

    // A membership the store holds nothing for is refused about the MEMBERSHIP, not about the
    // export, so the two classes keep their own sentences.
    let (status, refused) = get_export(&emulator, ABSENT_UUID, &kept).await;
    assert_eq!(
        status, 404,
        "case a membership nothing holds: expected 404, got {status} with {refused}"
    );
    let message = error_message(&refused);
    assert!(
        !message.starts_with(MESSAGE_HEAD),
        "case a membership nothing holds: an absent membership is not an export refusal, got \
         {message:?}"
    );
    assert_eq!(
        refused["resourceId"].as_str(),
        Some(ABSENT_UUID),
        "case a membership nothing holds: expected the membership as resourceId, got {refused}"
    );
}
