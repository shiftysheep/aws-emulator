// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR a statement of the Data API is read in, over the real wire.
//!
//! RULE: `ExecuteStatement` and `BatchExecuteStatement` are an HTTP front end over the
//! engine the ADDRESSED DB cluster runs, so the statement is read in that engine's grammar
//! and in no other: a form only the other family spells is a statement this engine cannot
//! parse, refused with the modelled `DatabaseErrorException` (HTTP 400) carrying that
//! engine's own parse diagnostic — MySQL's `ER_PARSE_ERROR`, whose sentence opens with
//! "You have an error in your SQL syntax; " and closes with its own error number and
//! SQLSTATE, `; Error code: 1064; SQLState: 42000`, on an Aurora MySQL cluster, and
//! PostgreSQL's own `syntax error at or near` sentence under SQLSTATE 42601 on an Aurora
//! PostgreSQL one — and nothing of the refused statement runs, so nothing of it is
//! written.
//!
//! Which engine a cluster runs is the Amazon RDS control plane's own fact, so every case
//! here drives a real cluster of this emulator (the `Cloud` harness of
//! `tests/all/call_preconditions.rs`) rather than one nothing answered about.

use serde_json::{json, Value};

use crate::call_preconditions::Cloud;
use crate::sql_data_api::error_code;

/// The two engines the Data API serves, as the RDS control plane names them.
const MYSQL: &str = "aurora-mysql";
const POSTGRESQL: &str = "aurora-postgresql";

/// The fixed text MySQL's parse error opens with, and the frame of its own error number and
/// SQLSTATE it closes with, from that server's "Server Error Message Reference".
const MYSQL_PARSE_ERROR_OPENING: &str = "You have an error in your SQL syntax; ";
const MYSQL_PARSE_ERROR_FRAME: &str = "; Error code: 1064; SQLState: 42000";

/// One statement written in ONE family's own grammar, and what the table under it holds
/// afterwards.
struct Written {
    case: &'static str,
    sql: &'static str,
}

/// The table every case below writes into or reads from, and the row count a read of it
/// answers.
async fn rows_in(cloud: &Cloud, call: &impl Fn(Value) -> Value) -> Value {
    let counted = cloud
        .run(call(json!({"sql": "SELECT COUNT(*) FROM items"})))
        .await;
    counted["records"].clone()
}

/// RULE (the MySQL half): a statement carrying a form only PostgreSQL spells is refused by
/// an Aurora MySQL cluster with MySQL's own parse error, and writes nothing.
///
/// The rows differ along the form the statement carries (PostgreSQL's cast operator and
/// its containment operator), along the statement class it is written in (an insert, a
/// query, an update) and along the path the statement reaches the engine by
/// (`ExecuteStatement` and `BatchExecuteStatement`).
#[tokio::test]
async fn a_postgresql_form_is_refused_by_an_aurora_mysql_cluster() {
    let cloud = Cloud::new();
    let call = cloud.statements_on("emu-grammar-mysql", MYSQL).await;
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE items (id INT AUTO_INCREMENT PRIMARY KEY, v INT NOT NULL)",
        })))
        .await;

    let refused: &[Written] = &[
        Written {
            case: "PostgreSQL's cast operator in an inserted value",
            sql: "INSERT INTO items (v) VALUES ('5'::int)",
        },
        Written {
            case: "PostgreSQL's cast operator in a projection",
            sql: "SELECT v::text FROM items",
        },
        Written {
            case: "PostgreSQL's cast operator in an assignment",
            sql: "UPDATE items SET v = '7'::int",
        },
        Written {
            case: "PostgreSQL's containment operator in a condition",
            sql: "SELECT id FROM items WHERE v @> '{1}'",
        },
    ];
    for written in refused {
        let (status, body) = cloud.execute(call(json!({"sql": written.sql}))).await;
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            (status, error_code(&body)),
            (400, "DatabaseErrorException"),
            "case {:?}: the statement must be refused as an error the database raised, got \
             {status} with {body}",
            written.case
        );
        assert!(
            message.starts_with(MYSQL_PARSE_ERROR_OPENING)
                && message.ends_with(MYSQL_PARSE_ERROR_FRAME),
            "case {:?}: expected MySQL's own parse error, got {message:?}",
            written.case
        );

        // The same statement on the batch path is the same refusal: one grammar reads
        // every statement of this cluster.
        let (status, batched) = cloud
            .batch(call(json!({
                "sql": written.sql,
                "parameterSets": [[]],
            })))
            .await;
        let message = batched["message"].as_str().unwrap_or_default();
        assert!(
            (status, error_code(&batched)) == (400, "DatabaseErrorException")
                && message.starts_with(MYSQL_PARSE_ERROR_OPENING)
                && message.ends_with(MYSQL_PARSE_ERROR_FRAME),
            "case {:?} through BatchExecuteStatement: expected MySQL's own parse error, got \
             {status} with {batched}",
            written.case
        );
    }

    // Nothing any of those statements asked for happened: the table they would have
    // written to is still empty.
    let counted = rows_in(&cloud, &call).await;
    assert_eq!(
        counted,
        json!([[{"longValue": 0}]]),
        "case \"after every refusal\": a refused statement writes nothing, got {counted}"
    );

    // And the statements this cluster's OWN grammar reads run: the identity declaration
    // above, a plain insert and MySQL's own cast spelling.
    for written in [
        Written {
            case: "an insert both families spell",
            sql: "INSERT INTO items (v) VALUES (5)",
        },
        Written {
            case: "the cast MySQL itself spells",
            sql: "SELECT CAST(v AS CHAR) FROM items",
        },
    ] {
        let (status, body) = cloud.execute(call(json!({"sql": written.sql}))).await;
        assert_eq!(
            status, 200,
            "case {:?}: the statement must run on the engine that spells it, got {status} \
             with {body}",
            written.case
        );
    }
    let counted = rows_in(&cloud, &call).await;
    assert_eq!(
        counted,
        json!([[{"longValue": 1}]]),
        "case \"the insert this cluster's grammar reads\": its row is stored, got {counted}"
    );
}

/// RULE (the PostgreSQL half): the SAME statement an Aurora MySQL cluster cannot parse is
/// the statement it is on an Aurora PostgreSQL cluster, and a form only MySQL spells is
/// what that cluster cannot parse — refused in PostgreSQL's own words, writing nothing.
#[tokio::test]
async fn the_same_forms_change_sides_on_an_aurora_postgresql_cluster() {
    let cloud = Cloud::new();
    let call = cloud
        .statements_on("emu-grammar-postgresql", POSTGRESQL)
        .await;
    cloud
        .run(call(json!({
            "sql": "CREATE TABLE items (id serial PRIMARY KEY, v INT NOT NULL)",
        })))
        .await;

    // PostgreSQL's own cast operator is read as the cast it is here.
    let (status, body) = cloud
        .execute(call(json!({"sql": "INSERT INTO items (v) VALUES ('5'::int)"})))
        .await;
    assert_eq!(
        status, 200,
        "case \"PostgreSQL's cast operator on its own engine\": the statement must run, got \
         {status} with {body}"
    );
    let counted = rows_in(&cloud, &call).await;
    assert_eq!(
        counted,
        json!([[{"longValue": 1}]]),
        "case \"PostgreSQL's cast operator on its own engine\": its row is stored, got \
         {counted}"
    );

    // And MySQL's own forms are the ones this cluster cannot parse: its upsert clause, its
    // identity attribute and the delimiter it writes an object name with. Each is refused
    // with PostgreSQL's own parse diagnostic, under the SQLSTATE its "Error Codes"
    // appendix gives a syntax error.
    for written in [
        Written {
            case: "MySQL's upsert clause",
            sql: "INSERT INTO items (id, v) VALUES (2, 1) ON DUPLICATE KEY UPDATE v = 2",
        },
        Written {
            case: "MySQL's identity column attribute",
            sql: "CREATE TABLE counted (id INT AUTO_INCREMENT, v INT)",
        },
        Written {
            case: "MySQL's backtick-delimited name",
            sql: "SELECT `v` FROM items",
        },
    ] {
        let (status, body) = cloud.execute(call(json!({"sql": written.sql}))).await;
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            (status, error_code(&body)),
            (400, "DatabaseErrorException"),
            "case {:?}: the statement must be refused as an error the database raised, got \
             {status} with {body}",
            written.case
        );
        assert!(
            message.starts_with("ERROR: syntax error at or near ")
                && message.ends_with("; SQLState: 42601"),
            "case {:?}: expected PostgreSQL's own syntax error, got {message:?}",
            written.case
        );
    }

    // None of those refusals wrote anything: the one row the served insert stored is the
    // only one, and the table the refused definition named is not there.
    let counted = rows_in(&cloud, &call).await;
    assert_eq!(
        counted,
        json!([[{"longValue": 1}]]),
        "case \"after every refusal\": a refused statement writes nothing, got {counted}"
    );
    let (status, absent) = cloud
        .execute(call(json!({"sql": "SELECT id FROM counted"})))
        .await;
    assert_eq!(
        (status, error_code(&absent)),
        (400, "DatabaseErrorException"),
        "case \"the table the refused definition named\": it must not exist, got {status} \
         with {absent}"
    );
}
