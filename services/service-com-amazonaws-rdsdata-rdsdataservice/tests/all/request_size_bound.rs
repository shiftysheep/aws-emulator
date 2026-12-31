// SPDX-License-Identifier: CC0-1.0

//! The HTTP REQUEST bound the Data API reads up to, over the real wire: a request whose
//! content length is over the bound is refused by the front end — HTTP 413, with that
//! status as the error code — and nothing it asked for runs, while the same request just
//! inside the bound is served in full.
//!
//! The bound belongs to the HTTP request rather than to any member of any operation
//! ("the maximum size of the HTTP request submitted through the Data API is 4 MiB",
//! `BatchExecuteStatement` and `ExecuteStatement` in this service's model), so the cases
//! below drive it on both of the operations that carry a payload.

use serde_json::{json, Value};

use crate::sql_data_api::{error_code, list, parameter, DataApi, RESOURCE_ARN, SECRET_ARN};

/// The documented bound, in bytes: 4 MiB, written out here rather than read from the
/// service so the cases check the published number and the service's own.
const BOUND: usize = 4 * 1024 * 1024;

/// What the front end tells a caller whose request is over it.
const OVER_THE_BOUND: &str = "HTTP content length exceeded 4194304 bytes.";

/// The error code a refusal the HTTP front end makes carries: it names no modelled error
/// shape, so the status itself is what a client reads.
const OVER_THE_BOUND_CODE: &str = "413";

/// The table every case writes into, so what a refused request did NOT write is visible.
const BLOBS: &str = "CREATE TABLE blobs (id INT PRIMARY KEY, body TEXT NOT NULL)";

/// The statement every case runs: one row carrying the text that fills the request.
const INSERT: &str = "INSERT INTO blobs (id, body) VALUES (:id, :body)";

/// RULE: the Data API bounds the HTTP REQUEST it will read: one whose content length is
/// over 4 MiB is refused with HTTP 413 and the front end's own sentence naming that bound,
/// ahead of anything the request asks for — so no statement of it runs and no row of it is
/// written — while a request of the same shape at or under the bound is served and writes
/// every row.
///
/// The rows differ along which operation carries the payload, and along how the request's
/// length sits against the bound: a byte inside it, exactly on it, a byte over it, and far
/// over it.
#[tokio::test]
async fn a_request_over_the_four_mebibyte_bound_is_refused_and_writes_nothing() {
    let api = DataApi::new();
    api.run(json!({"sql": BLOBS})).await;

    // (case, path, how the call is built, the row's id, the request's content length,
    //  whether the front end reads it)
    type Build = fn(i64, &str) -> Value;
    let rows: Vec<(&str, &str, Build, i64, usize, bool)> = vec![
        (
            "a batch one byte inside the bound",
            "/BatchExecute",
            batch_call,
            1,
            BOUND - 1,
            true,
        ),
        (
            "a batch exactly at the bound",
            "/BatchExecute",
            batch_call,
            2,
            BOUND,
            true,
        ),
        (
            "a batch one byte over the bound",
            "/BatchExecute",
            batch_call,
            3,
            BOUND + 1,
            false,
        ),
        (
            "a batch far over the bound",
            "/BatchExecute",
            batch_call,
            4,
            BOUND + 64 * 1024,
            false,
        ),
        (
            "a statement exactly at the bound",
            "/Execute",
            statement_call,
            5,
            BOUND,
            true,
        ),
        (
            "a statement one byte over the bound",
            "/Execute",
            statement_call,
            6,
            BOUND + 1,
            false,
        ),
    ];

    for (case, path, build, id, length, served) in rows {
        let body = sized(case, length, |filler| build(id, filler));
        let (status, answered) = api.post_body(path, body).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: a request inside the bound must be served, got {status} \
                 {answered}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered), answered["message"].clone()),
                (413, OVER_THE_BOUND_CODE, json!(OVER_THE_BOUND)),
                "case {case:?}: expected 413 {OVER_THE_BOUND_CODE} and {OVER_THE_BOUND:?}, \
                 got {status} {answered}"
            );
        }
        let stored = stored_ids(&api).await;
        assert_eq!(
            stored.contains(&id),
            served,
            "case {case:?}: the row is written exactly when the request was read, got \
             {stored:?}"
        );
    }
}

/// A `BatchExecuteStatement` call writing the row `id`, with `filler` as the text it
/// carries.
fn batch_call(id: i64, filler: &str) -> Value {
    json!({
        "resourceArn": RESOURCE_ARN,
        "secretArn": SECRET_ARN,
        "sql": INSERT,
        "parameterSets": [row_parameters(id, filler)],
    })
}

/// The same row through `ExecuteStatement`, which carries its values in `parameters`.
fn statement_call(id: i64, filler: &str) -> Value {
    json!({
        "resourceArn": RESOURCE_ARN,
        "secretArn": SECRET_ARN,
        "sql": INSERT,
        "parameters": row_parameters(id, filler),
    })
}

/// The two parameters one row binds.
fn row_parameters(id: i64, filler: &str) -> Value {
    json!([
        parameter("id", json!({"longValue": id})),
        parameter("body", json!({"stringValue": filler})),
    ])
}

/// The body `build` makes, padded to EXACTLY `total` bytes.
///
/// The padding is the text the statement writes, so the request reaches the length the
/// case is about without changing what it asks for; the characters are ones JSON carries
/// as themselves, so a byte of padding is a byte of the request.
fn sized(case: &str, total: usize, build: impl Fn(&str) -> Value) -> String {
    let empty = build("").to_string().len();
    assert!(
        total >= empty,
        "case {case:?}: a request of {total} bytes cannot carry a call of {empty}"
    );
    let body = build(&"a".repeat(total - empty)).to_string();
    assert_eq!(
        body.len(),
        total,
        "case {case:?}: the padded body must be exactly {total} bytes"
    );
    body
}

/// The ids the table holds now, in key order.
async fn stored_ids(api: &DataApi) -> Vec<i64> {
    let read = api
        .run(json!({"sql": "SELECT id FROM blobs ORDER BY id"}))
        .await;
    list(&read, "records")
        .iter()
        .map(|record| record[0]["longValue"].as_i64().unwrap_or(i64::MIN))
        .collect()
}
