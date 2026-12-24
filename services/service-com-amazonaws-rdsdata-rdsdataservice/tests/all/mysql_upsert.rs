// SPDX-License-Identifier: CC0-1.0

//! The UPSERT the RDS Data API serves, over the wire.
//!
//! RULE: a statement is read in the grammar of the engine the ADDRESSED cluster runs, so
//! MySQL's upsert, `INSERT … ON DUPLICATE KEY UPDATE <assignments>`, is the statement it is
//! on an Aurora MySQL cluster: it inserts the row where no key of the table conflicts and
//! otherwise updates the named columns of the row already there, with `VALUES(<column>)`
//! standing for the value the insert half would have stored. A table whose declaration
//! carries no key can raise no duplicate-key condition, so the clause never fires and the
//! insert alone runs. On an Aurora PostgreSQL cluster that clause is a form PostgreSQL's
//! grammar has no reading for, and PostgreSQL's own upsert spelling (`ON CONFLICT (<key>)
//! DO UPDATE SET …`) is the one that runs there.
//!
//! The rows span what the rule generalises over: a fresh row and a conflicting one,
//! an assignment reading `VALUES(<column>)`, a literal and an expression over the
//! stored row, one assignment and several, a single-column primary key, a composite
//! one, a UNIQUE key declared without a primary key, a table whose declaration carries no
//! key at all, and a multi-row insert in which one row conflicts and one does not.

use serde_json::{json, Value};

use crate::call_preconditions::Cloud;
use crate::sql_data_api::{error_code, list, number, DataApi};

/// The engine the clusters below run: MySQL's own statements are read as MySQL's only on a
/// cluster the RDS control plane says runs that engine.
const MYSQL: &str = "aurora-mysql";

/// The rows one table holds after a statement, read back as `(id, val, hits)` text.
async fn rows_of(cloud: &Cloud, call: &impl Fn(Value) -> Value, table: &str) -> Vec<String> {
    let body = cloud
        .run(call(json!({"sql": format!("SELECT * FROM {table} ORDER BY 1")})))
        .await;
    list(&body, "records")
        .iter()
        .map(::std::string::ToString::to_string)
        .collect()
}

/// An upsert inserts a row that conflicts with nothing and updates the one it
/// conflicts with, and the update half reads the values the insert half would have
/// stored.
#[tokio::test]
async fn a_mysql_upsert_inserts_a_new_row_and_updates_the_one_it_conflicts_with() {
    let cloud = Cloud::new();
    let call = cloud.statements_on("emu-upsert-rows", MYSQL).await;
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE IF NOT EXISTS export_rows \
                    (id INT PRIMARY KEY, val VARCHAR(50), hits INT)",
        })))
        .await;

    // The insert half: nothing conflicts, so the row is stored as written.
    let inserted = cloud
        .run(call(json!({
            "sql": "INSERT INTO export_rows (id, val, hits) VALUES (1, 'alpha', 1) \
                    ON DUPLICATE KEY UPDATE val = VALUES(val), hits = hits + 1",
        })))
        .await;
    assert_eq!(
        number(&inserted, "numberOfRecordsUpdated"),
        1,
        "case \"the insert half\": the upsert stored one row, got {inserted}"
    );
    let rows = rows_of(&cloud, &call, "export_rows").await;
    assert!(
        rows.len() == 1 && rows[0].contains("alpha"),
        "case \"the insert half\": expected the row as written, got {rows:?}"
    );

    // The update half: the same key, so the named columns of the stored row are
    // updated — `VALUES(val)` is the value this statement would have inserted, and an
    // expression over the stored row reads what is already there. What is asserted is the
    // stored row: the count MySQL reports for a row an upsert UPDATED is the engine's own,
    // and this suite pins the effect rather than that count.
    cloud
        .run(call(json!({
            "sql": "INSERT INTO export_rows (id, val, hits) VALUES (1, 'beta', 1) \
                    ON DUPLICATE KEY UPDATE val = VALUES(val), hits = hits + 1",
        })))
        .await;
    let rows = rows_of(&cloud, &call, "export_rows").await;
    assert!(
        rows.len() == 1 && rows[0].contains("beta") && rows[0].contains('2'),
        "case \"the update half\": expected the stored row updated in place, got {rows:?}"
    );

    // A multi-row insert in which one row conflicts and one does not: the engine
    // applies the clause per row.
    cloud
        .run(call(json!({
            "sql": "INSERT INTO export_rows (id, val, hits) VALUES (1, 'gamma', 1), \
                    (2, 'delta', 1) ON DUPLICATE KEY UPDATE val = VALUES(val)",
        })))
        .await;
    let rows = rows_of(&cloud, &call, "export_rows").await;
    assert!(
        rows.len() == 2
            && rows[0].contains("gamma")
            && rows[0].contains('2')
            && rows[1].contains("delta"),
        "case \"one row conflicting and one not\": expected the first updated and the \
         second inserted, got {rows:?}"
    );
}

/// The forms of the clause, over a table whose key is composite and over one the
/// engine reports no key for.
#[tokio::test]
async fn the_upsert_conflicts_on_the_key_the_table_declares() {
    let cloud = Cloud::new();
    let call = cloud.statements_on("emu-upsert-keys", MYSQL).await;
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE pairs (left_id INT, right_id INT, label VARCHAR(20), \
                    PRIMARY KEY (left_id, right_id))",
        })))
        .await;
    cloud
        .run(call(json!({
            "sql": "INSERT INTO pairs (left_id, right_id, label) VALUES (1, 2, 'first') \
                    ON DUPLICATE KEY UPDATE label = VALUES(label)",
        })))
        .await;
    // Only the row whose WHOLE key matches conflicts: one column in common is a
    // different row.
    cloud
        .run(call(json!({
            "sql": "INSERT INTO pairs (left_id, right_id, label) VALUES (1, 3, 'other') \
                    ON DUPLICATE KEY UPDATE label = VALUES(label)",
        })))
        .await;
    cloud
        .run(call(json!({
            "sql": "INSERT INTO pairs (left_id, right_id, label) VALUES (1, 2, 'again') \
                    ON DUPLICATE KEY UPDATE label = VALUES(label)",
        })))
        .await;
    let rows = rows_of(&cloud, &call, "pairs").await;
    assert!(
        rows.len() == 2 && rows[0].contains("again") && rows[1].contains("other"),
        "case \"a composite key\": expected the whole key to decide the conflict, got {rows:?}"
    );

    // A table whose declaration carries a UNIQUE key but no primary key conflicts on THAT
    // key: MySQL's clause fires on any unique key of the table.
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE tagged (slug VARCHAR(20) UNIQUE, hits INT)",
        })))
        .await;
    for (slug, hits) in [("one", 1), ("one", 2), ("two", 1)] {
        cloud
            .run(call(json!({
                "sql": format!(
                    "INSERT INTO tagged (slug, hits) VALUES ('{slug}', {hits}) \
                     ON DUPLICATE KEY UPDATE hits = VALUES(hits)"
                ),
            })))
            .await;
    }
    let rows = rows_of(&cloud, &call, "tagged").await;
    assert!(
        rows.len() == 2 && rows[0].contains('2'),
        "case \"a UNIQUE key and no primary key\": expected the conflicting row updated in \
         place, got {rows:?}"
    );

    // A table whose declaration carries NO key at all can raise no duplicate-key
    // condition, so the clause can never fire and the statement is the insert alone: the
    // row is stored, exactly as MySQL stores it.
    cloud
        .run(call(json!({"sql": "CREATE TABLE unkeyed (id INT, val VARCHAR(10))"})))
        .await;
    for value in ["a", "b"] {
        let (status, body) = cloud
            .execute(call(json!({
                "sql": format!(
                    "INSERT INTO unkeyed (id, val) VALUES (1, '{value}') \
                     ON DUPLICATE KEY UPDATE val = VALUES(val)"
                ),
            })))
            .await;
        assert_eq!(
            status, 200,
            "case \"a table with no key\": the insert MySQL runs for such a table must be \
             served, got {status} with {body}"
        );
    }
    let rows = rows_of(&cloud, &call, "unkeyed").await;
    assert_eq!(
        rows.len(),
        2,
        "case \"a table with no key\": both rows are stored, since nothing can conflict, \
         got {rows:?}"
    );
}

/// MySQL's clause is MySQL's own: an Aurora PostgreSQL cluster has no reading for it, and
/// answers the upsert spelling that IS its own.
#[tokio::test]
async fn the_postgresql_spelling_of_the_upsert_is_the_one_a_postgresql_cluster_runs() {
    let api = DataApi::new();
    api.run(json!({"sql": "CREATE TABLE counters (id INT PRIMARY KEY, hits INT)"}))
        .await;
    for (case, sql) in [
        (
            "do nothing",
            "INSERT INTO counters (id, hits) VALUES (1, 1) ON CONFLICT (id) DO NOTHING",
        ),
        (
            "do update",
            "INSERT INTO counters (id, hits) VALUES (1, 5) ON CONFLICT (id) \
             DO UPDATE SET hits = excluded.hits",
        ),
    ] {
        let (status, body) = api.execute(json!({"sql": sql})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the engine's own upsert spelling must run, got {status} with {body}"
        );
    }
    let body = api
        .run(json!({"sql": "SELECT * FROM counters ORDER BY 1"}))
        .await;
    let rows: Vec<String> = list(&body, "records")
        .iter()
        .map(::std::string::ToString::to_string)
        .collect();
    assert!(
        rows.len() == 1 && rows[0].contains('5'),
        "case \"the PostgreSQL spelling\": expected the stored row updated, got {rows:?}"
    );

    // And MySQL's spelling of the same upsert is refused there, as the modelled class an
    // error the database raised carries, with nothing of it written.
    let (status, refused) = api
        .execute(json!({
            "sql": "INSERT INTO counters (id, hits) VALUES (2, 1) \
                    ON DUPLICATE KEY UPDATE hits = VALUES(hits)",
        }))
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "DatabaseErrorException"),
        "case \"MySQL's spelling on a PostgreSQL cluster\": expected the statement to be \
         refused, got {status} with {refused}"
    );
    let body = api
        .run(json!({"sql": "SELECT * FROM counters ORDER BY 1"}))
        .await;
    let rows: Vec<String> = list(&body, "records")
        .iter()
        .map(::std::string::ToString::to_string)
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "case \"MySQL's spelling on a PostgreSQL cluster\": the refused statement writes \
         nothing, got {rows:?}"
    );
}
