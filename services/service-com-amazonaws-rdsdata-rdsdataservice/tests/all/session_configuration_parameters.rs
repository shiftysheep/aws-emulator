// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION PARAMETERS one session of the Data API holds, driven end to end against
//! the services that own the cluster and its secret (the `Cloud` harness of
//! `tests/all/call_preconditions.rs`).
//!
//! RULES under test:
//!
//! * a statement that SETS one of the server's parameters is a statement the database RUNS: it
//!   is served (HTTP 200), changes no row and returns no result set, and every later statement
//!   of the SAME session reads the value it set — through `current_setting()` and, for the
//!   session's time zone, in the clock readings that are the session's own local time. A call
//!   that quotes no `transactionId` is a session of its own, so a parameter it set is not in
//!   force for the next call;
//! * a `timestamp with time zone` holds an INSTANT: the `Field` a read of such a column comes
//!   back in carries it in UTC whatever the session's zone is, while writing it out AS TEXT
//!   states that same instant in the session's zone — so the two differ by exactly that zone's
//!   offset and the instant itself never moves.
//!
//! The rows span what the rules generalise over: the spelling the parameter is set by (`SET
//! TIME ZONE <zone>`, `SET timezone TO <zone>`, `SET <parameter> = <value>`), the kind of zone
//! (one a whole number of hours from UTC, one half an hour off, one behind UTC, UTC itself) and
//! whether the session is a transaction's or a single call's.

use serde_json::{json, Value};

use crate::call_preconditions::{Cloud, DATABASE};

/// The engine the cluster of these cases runs: the session parameters below are the
/// PostgreSQL family's.
const POSTGRESQL: &str = "aurora-postgresql";

/// The instant every case stores, WRITTEN in a zone of its own — five and a half hours ahead
/// of UTC — so that what a read answers is the instant and not the spelling it was written in.
const WRITTEN_INSTANT: &str = "2026-03-01 17:30:00+05:30";

/// That same instant in UTC, which is what the `Field` a read of the column comes back in
/// carries: the Data API hands a caller the instant with no zone designator, in UTC.
const IN_UTC: &str = "2026-03-01 12:00:00";

/// And that same instant as the count of seconds since the epoch, which is what `EXTRACT(EPOCH
/// FROM …)` answers for it — the instant itself, so no session's zone moves it.
const EPOCH_SECONDS: i64 = 1_772_366_400;

/// The one string a statement answering a single column carries.
fn answered(case: &str, body: &Value) -> String {
    body["records"][0][0]["stringValue"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected one string, got {body}"))
        .to_string()
}

/// RULE: a `SET` of one of the server's configuration parameters is served, changes no row and
/// returns no result set, and the value it set is what every later statement of the SAME
/// session reads back.
#[tokio::test]
async fn a_session_reads_back_the_parameters_its_own_statements_set() {
    let cloud = Cloud::new();
    let (cluster, secret) = cloud
        .create_cluster_running("session-parameters", POSTGRESQL, true)
        .await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members
    };

    // (case, the statement that sets it, the parameter it sets, the value it must read back)
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "the historical spelling of the session's zone",
            "SET TIME ZONE 'Asia/Kolkata'",
            "TimeZone",
            "Asia/Kolkata",
        ),
        (
            "the parameter spelling of the same zone",
            "SET timezone TO 'America/Los_Angeles'",
            "TimeZone",
            "America/Los_Angeles",
        ),
        (
            "the zone set back to the server's own",
            "SET TIME ZONE 'UTC'",
            "TimeZone",
            "UTC",
        ),
        (
            "another parameter, set with an equals sign",
            "SET search_path = 'public'",
            "search_path",
            "public",
        ),
    ];
    for (case, statement, parameter, expected) in rows {
        // Each case runs in a transaction, which is the session its statements share.
        let (status, opened) = cloud
            .call("/BeginTransaction", call(json!({"database": DATABASE})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BeginTransaction must be served, got {opened}"
        );
        let transaction = opened["transactionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an opened transaction reports its id"))
            .to_string();

        let (status, set) = cloud
            .execute(call(json!({"sql": statement, "transactionId": transaction})))
            .await;
        assert_eq!(
            (status, set["numberOfRecordsUpdated"].as_i64().unwrap_or(0)),
            (200, 0),
            "case {case:?}: expected {statement:?} served with no row changed, got {status} {set}"
        );
        assert!(
            set.get("records").is_none() || set["records"].is_null(),
            "case {case:?}: a SET returns no result set, got {set}"
        );

        let read = cloud
            .run(call(json!({
                "sql": format!("SELECT current_setting('{parameter}') AS held"),
                "transactionId": transaction,
            })))
            .await;
        assert_eq!(
            answered(case, &read),
            *expected,
            "case {case:?}: expected the session to hold {expected:?}, got {read}"
        );

        // A call of its OWN is another session, which holds the server's value and not this
        // one: the parameter a transaction set is the transaction's.
        let outside = cloud
            .run(call(json!({
                "sql": "SELECT current_setting('TimeZone') AS held",
                "database": DATABASE,
            })))
            .await;
        assert_eq!(
            answered(case, &outside),
            "UTC",
            "case {case:?}: a call quoting no transaction is its own session, got {outside}"
        );

        let (status, rolled_back) = cloud
            .call(
                "/RollbackTransaction",
                call(json!({"transactionId": transaction})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction must still roll back, got {rolled_back}"
        );
    }
}

/// RULE's other half: input to a `timestamp with time zone` that carries NO zone names an
/// instant against the SESSION's own zone — the same text written in two sessions is two
/// instants — while input that carries one names its instant by itself, whatever the session
/// holds.
///
/// The rows span the zone the session is set to and the form the input is written in: with no
/// zone at all (read against the session), with an offset of its own, and with the `Z` that
/// names UTC.
#[tokio::test]
async fn a_zone_aware_timestamp_reads_input_against_the_sessions_zone() {
    let cloud = Cloud::new();
    let (cluster, secret) = cloud
        .create_cluster_running("session-zone-input", POSTGRESQL, true)
        .await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members["database"] = json!(DATABASE);
        members
    };
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE arrivals (k INT PRIMARY KEY, at TIMESTAMPTZ NOT NULL)",
        })))
        .await;

    // (case, the zone the session is set to, the text the insert writes, that instant in UTC)
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "no zone at all, in a session half an hour ahead of UTC",
            "Asia/Kolkata",
            "2026-03-04 23:45:00",
            "2026-03-04 18:15:00",
        ),
        (
            "no zone at all, in a session behind UTC",
            "America/Los_Angeles",
            "2026-03-04 23:45:00",
            "2026-03-05 07:45:00",
        ),
        (
            "no zone at all, in a session holding UTC",
            "UTC",
            "2026-03-04 23:45:00",
            "2026-03-04 23:45:00",
        ),
        (
            "an offset of its own, which the session does not move",
            "Asia/Kolkata",
            "2026-03-04 23:45:00+02",
            "2026-03-04 21:45:00",
        ),
        (
            "the designator that names UTC, which the session does not move either",
            "America/Los_Angeles",
            "2026-03-04T23:45:00Z",
            "2026-03-04 23:45:00",
        ),
    ];
    for (index, (case, zone, written, in_utc)) in rows.iter().enumerate() {
        let (status, opened) = cloud.call("/BeginTransaction", call(json!({}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: BeginTransaction must be served, got {opened}"
        );
        let transaction = opened["transactionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an opened transaction reports its id"))
            .to_string();
        let inside =
            |sql: String| call(json!({"sql": sql, "transactionId": transaction.clone()}));

        cloud
            .run(inside(format!("SET TIME ZONE '{zone}'")))
            .await;
        let key = index + 1;
        cloud
            .run(inside(format!(
                "INSERT INTO arrivals (k, at) VALUES ({key}, '{written}'::timestamptz)"
            )))
            .await;
        let (status, committed) = cloud
            .call(
                "/CommitTransaction",
                call(json!({"transactionId": transaction})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction must commit, got {committed}"
        );

        // Read back from a session of its own, which holds the server's zone: the instant the
        // input named, in UTC.
        let read = cloud
            .run(call(json!({
                "sql": format!("SELECT at FROM arrivals WHERE k = {key}"),
            })))
            .await;
        assert_eq!(
            answered(case, &read),
            *in_utc,
            "case {case:?}: expected {written:?} read in {zone} to be the instant {in_utc:?}, \
             got {read}"
        );
    }

    // The same reading for a value only the REQUEST carries: what says such a value is an
    // instant is the COLUMN it is assigned to, and the zone it is read against is the
    // session's just as it is for a value the statement writes.
    let (status, opened) = cloud.call("/BeginTransaction", call(json!({}))).await;
    assert_eq!(
        status, 200,
        "case \"a value the request carries\": BeginTransaction must be served, got {opened}"
    );
    let transaction = opened["transactionId"]
        .as_str()
        .expect("an opened transaction reports its id")
        .to_string();
    cloud
        .run(call(json!({
            "sql": "SET TIME ZONE 'Asia/Kolkata'",
            "transactionId": transaction,
        })))
        .await;
    cloud
        .run(call(json!({
            "sql": "INSERT INTO arrivals (k, at) VALUES (99, :at)",
            "transactionId": transaction,
            "parameters": [{
                "name": "at",
                "value": {"stringValue": "2026-03-04 23:45:00"},
                "typeHint": "TIMESTAMP",
            }],
        })))
        .await;
    let (status, committed) = cloud
        .call(
            "/CommitTransaction",
            call(json!({"transactionId": transaction})),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a value the request carries\": the transaction must commit, got {committed}"
    );
    let read = cloud
        .run(call(json!({"sql": "SELECT at FROM arrivals WHERE k = 99"})))
        .await;
    assert_eq!(
        answered("a value the request carries", &read),
        "2026-03-04 18:15:00",
        "case \"a value the request carries\": expected the instant it named in the session's \
         zone, got {read}"
    );

    // And for a value the statement WRITES with no cast at all, which the column it is
    // assigned to types just the same.
    let (status, opened) = cloud.call("/BeginTransaction", call(json!({}))).await;
    assert_eq!(
        status, 200,
        "case \"a value written with no cast\": BeginTransaction must be served, got {opened}"
    );
    let transaction = opened["transactionId"]
        .as_str()
        .expect("an opened transaction reports its id")
        .to_string();
    cloud
        .run(call(json!({
            "sql": "SET TIME ZONE 'Asia/Kolkata'",
            "transactionId": transaction,
        })))
        .await;
    cloud
        .run(call(json!({
            "sql": "INSERT INTO arrivals (k, at) VALUES (98, '2026-03-04 23:45:00')",
            "transactionId": transaction,
        })))
        .await;
    let (status, committed) = cloud
        .call(
            "/CommitTransaction",
            call(json!({"transactionId": transaction})),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a value written with no cast\": the transaction must commit, got {committed}"
    );
    let read = cloud
        .run(call(json!({"sql": "SELECT at FROM arrivals WHERE k = 98"})))
        .await;
    assert_eq!(
        answered("a value written with no cast", &read),
        "2026-03-04 18:15:00",
        "case \"a value written with no cast\": expected the instant it named in the session's \
         zone, got {read}"
    );
}

/// RULE: a `timestamp with time zone` holds an INSTANT — the `Field` a read of it comes back in
/// carries it in UTC whatever the session's zone, while writing it out AS TEXT states that same
/// instant in the session's zone, so the two differ by exactly that zone's offset.
///
/// The rows span the kinds of zone a session can be set to: one a whole number of hours ahead
/// of UTC, one half an hour off it, one behind it, and UTC itself.
#[tokio::test]
async fn a_zone_aware_timestamp_comes_back_in_utc_whatever_the_session_zone() {
    let cloud = Cloud::new();
    let (cluster, secret) = cloud
        .create_cluster_running("session-zone-timestamps", POSTGRESQL, true)
        .await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members["database"] = json!(DATABASE);
        members
    };
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE moments (k INT PRIMARY KEY, at TIMESTAMPTZ NOT NULL)",
        })))
        .await;
    cloud
        .run(call(json!({
            "sql": format!("INSERT INTO moments (k, at) VALUES (1, '{WRITTEN_INSTANT}'::timestamptz)"),
        })))
        .await;

    // (case, the zone the session is set to, the local time that instant is in it)
    let rows: &[(&str, &str, &str)] = &[
        // The offsets are the IANA database's, read through the zone catalog this workspace
        // already reads a zone's offset from (`service_common::sql_dialect_time`).
        (
            "a zone half an hour ahead of UTC",
            "Asia/Kolkata",
            "2026-03-01 17:30:00+05:30",
        ),
        (
            "a zone a whole number of hours ahead of UTC",
            "Asia/Karachi",
            "2026-03-01 17:00:00+05",
        ),
        (
            "a zone behind UTC",
            "America/Los_Angeles",
            "2026-03-01 04:00:00-08",
        ),
        ("UTC itself", "UTC", "2026-03-01 12:00:00+00"),
    ];
    for (case, zone, local) in rows {
        let (status, opened) = cloud
            .call("/BeginTransaction", call(json!({})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BeginTransaction must be served, got {opened}"
        );
        let transaction = opened["transactionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an opened transaction reports its id"))
            .to_string();
        let inside = |sql: String| {
            call(json!({"sql": sql, "transactionId": transaction.clone()}))
        };

        let (status, set) = cloud
            .execute(inside(format!("SET TIME ZONE '{zone}'")))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setting the session's zone must be served, got {set}"
        );

        // The value itself: in UTC, whatever the session holds.
        let read = cloud
            .run(inside("SELECT at FROM moments WHERE k = 1".to_string()))
            .await;
        assert_eq!(
            answered(case, &read),
            IN_UTC,
            "case {case:?}: expected the instant in UTC, got {read}"
        );
        // ... and written out AS TEXT: the same instant, stated in the session's zone.
        let written = cloud
            .run(inside("SELECT at::text AS written FROM moments WHERE k = 1".to_string()))
            .await;
        assert_eq!(
            answered(case, &written),
            *local,
            "case {case:?}: expected the instant stated in {zone}, got {written}"
        );
        // ... and the session reads its zone back under the parameter's own name.
        let held = cloud
            .run(inside("SELECT current_setting('TimeZone') AS held".to_string()))
            .await;
        assert_eq!(
            answered(case, &held),
            *zone,
            "case {case:?}: expected the session to hold the zone it set, got {held}"
        );
        // ... while the count of seconds since the epoch is the INSTANT itself, which no
        // session's zone moves.
        let epoch = cloud
            .run(inside(
                "SELECT CAST(EXTRACT(EPOCH FROM at) AS BIGINT) AS seconds FROM moments \
                 WHERE k = 1"
                    .to_string(),
            ))
            .await;
        assert_eq!(
            epoch["records"][0][0]["longValue"].as_i64(),
            Some(EPOCH_SECONDS),
            "case {case:?}: expected the instant itself, got {epoch}"
        );

        let (status, rolled_back) = cloud
            .call(
                "/RollbackTransaction",
                call(json!({"transactionId": transaction})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction must roll back, got {rolled_back}"
        );
    }

    // And the row is where it was: nothing above wrote anything.
    let read = cloud
        .run(call(json!({"sql": "SELECT at FROM moments WHERE k = 1"})))
        .await;
    assert_eq!(
        answered("after every zone", &read),
        IN_UTC,
        "case \"after every zone\": expected the stored instant unchanged, got {read}"
    );
}
