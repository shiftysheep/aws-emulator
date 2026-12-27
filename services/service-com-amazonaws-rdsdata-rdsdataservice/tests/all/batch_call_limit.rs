// SPDX-License-Identifier: CC0-1.0

//! What ONE CALL of `BatchExecuteStatement` may spend on the engine, over the real wire: a
//! batch whose statement outruns the Data API's own call limit is ANSWERED — with the
//! modelled `StatementTimeoutException` — rather than left open, and the batch is a unit of
//! work, so none of its parameter sets survives the refusal and nothing of it is still
//! running afterwards.
//!
//! Every call goes through the router, so routing, restJson1 deserialization, the handler
//! and serialization are all exercised; the client harness is the one `sql_data_api` builds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::sql_data_api::{error_code, list, parameter, DataApi};

/// The sentence a statement the server's own statement timeout CANCELLED is refused with.
const CANCELLED: &str =
    service_com_amazonaws_rdsdata_rdsdataservice::state::STATEMENT_TIMEOUT_MESSAGE;

/// A GENEROUS bound on one call, far above the shortened limit each case runs under: what it
/// pins is that the call is ANSWERED at all rather than left outstanding, which is the one
/// thing a client blocking on its own socket cannot tell apart from a slow service. It is not
/// a measurement of how long the call took.
const NEVER_LEFT_OPEN: Duration =
    service_com_amazonaws_rdsdata_rdsdataservice::state::REQUEST_TIME_BUDGET;

/// What one call of these cases may spend on the engine. The limit a call is terminated at is
/// the API's own documented one, far longer than anything a suite runs, so these cases shorten
/// it rather than waiting for the documented one — the same way the suites beside this one
/// reach a window by moving the instants it is measured from.
const SHORTENED_LIMIT: Duration = Duration::from_secs(2);

/// A pause no call of these cases can finish: far longer than the shortened limit above, so
/// only that limit can end the statement asking for it.
const PAST_THE_LIMIT: i64 = 70;

/// The statement every case runs: one row per parameter set, each set naming the row's id and
/// the pause the session serves before the row is written — the shape a client uses to hold a
/// batch's statement open.
const INSERT_AFTER_A_PAUSE: &str =
    "INSERT INTO ledger_rows (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait";

/// The ids the CONTROL batch of every case commits before the case's own batch runs, so each
/// assertion below is about what the refused batch left behind and not about an empty table.
const CONTROL_IDS: [i64; 3] = [1, 2, 3];

/// RULE: a Data API call is synchronous and bounded by the call limit the service carries, so
/// a batch whose statement outruns that limit is answered with HTTP 400
/// `StatementTimeoutException` carrying the server's own cancellation sentence — never left
/// outstanding — and the batch is ONE unit of work, so the refusal applies no parameter set
/// (not even one that finished before the slow one), leaves no backend of this server running
/// the batch's statement, and leaves the rows committed before it exactly as they were; the
/// same batch asking for no pause past the limit then commits every set.
///
/// The rows differ along which parameter set outruns the limit (the first, a middle one and
/// the last), how many sets the batch carries, and the form the duration arrives in — the
/// fractional, whole-number and text forms a `Field` carries a duration as.
#[tokio::test]
async fn a_batch_that_outruns_the_call_limit_is_refused_and_applies_nothing() {
    // (case, the ids of the batch, which of them pauses past the limit, the pause's form)
    let rows: &[(&str, &[i64], usize, Value)] = &[
        (
            "a middle parameter set pauses, the duration a fraction",
            &[11, 12, 13],
            1,
            json!({"doubleValue": PAST_THE_LIMIT as f64}),
        ),
        (
            "the first parameter set pauses, the duration a whole number",
            &[21, 22],
            0,
            json!({"longValue": PAST_THE_LIMIT}),
        ),
        (
            "the last parameter set pauses, the duration text",
            &[31, 32, 33, 34],
            3,
            json!({"stringValue": PAST_THE_LIMIT.to_string()}),
        ),
    ];
    for (case, ids, slow, pause) in rows {
        let api = DataApi::new();
        api.shorten_the_call_limit(SHORTENED_LIMIT);
        api.run(json!({"sql": "CREATE TABLE ledger_rows (id BIGINT PRIMARY KEY)"}))
            .await;

        // The control: the same statement with no pause past the limit commits every set.
        let (status, control) = api
            .batch(json!({
                "sql": INSERT_AFTER_A_PAUSE,
                "parameterSets": quick_sets(&CONTROL_IDS),
            }))
            .await;
        assert_eq!(
            (status, list(&control, "updateResults").len()),
            (200, CONTROL_IDS.len()),
            "case {case:?}: the control batch must commit every set, got {status} {control}"
        );
        assert_eq!(
            stored_ids(&api).await,
            CONTROL_IDS.to_vec(),
            "case {case:?}: the control batch must leave its own rows committed"
        );

        // The batch one of whose sets outruns the limit: ANSWERED, with the modelled timeout.
        let sets = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let duration = match index == *slow {
                    true => pause.clone(),
                    false => json!({"longValue": 0}),
                };
                json!([
                    parameter("id", json!({"longValue": id})),
                    parameter("pause", duration),
                ])
            })
            .collect::<Vec<_>>();
        let (status, refused) = tokio::time::timeout(
            NEVER_LEFT_OPEN,
            api.batch(json!({"sql": INSERT_AFTER_A_PAUSE, "parameterSets": sets})),
        )
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the call was left open"));
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (400, "StatementTimeoutException", json!(CANCELLED)),
            "case {case:?}: expected 400 StatementTimeoutException and {CANCELLED:?}, got \
             {status} {refused}"
        );

        // NOTHING of it was applied: not the set that outran the limit, and not the sets that
        // finished before it.
        assert_eq!(
            stored_ids(&api).await,
            CONTROL_IDS.to_vec(),
            "case {case:?}: no row of a refused batch may be committed"
        );
        // And nothing of it is still RUNNING: no backend of this server is left on the batch's
        // statement, so no row of it can arrive once the pause it asked for has elapsed.
        let still_running = running_backends(&api, case).await;
        assert_eq!(
            still_running, 0,
            "case {case:?}: no backend may be left running the refused batch, got \
             {still_running}"
        );
        assert_eq!(
            stored_ids(&api).await,
            CONTROL_IDS.to_vec(),
            "case {case:?}: no row of a refused batch may arrive after it was answered"
        );

        // And the SAME batch asking for no pause past the limit commits every set: the refusal
        // was the limit, not the statement.
        let (status, restored) = api
            .batch(json!({"sql": INSERT_AFTER_A_PAUSE, "parameterSets": quick_sets(ids)}))
            .await;
        assert_eq!(
            (status, list(&restored, "updateResults").len()),
            (200, ids.len()),
            "case {case:?}: the batch without the pause must commit every set, got {status} \
             {restored}"
        );
        let mut committed = CONTROL_IDS.to_vec();
        committed.extend_from_slice(ids);
        assert_eq!(
            stored_ids(&api).await,
            committed,
            "case {case:?}: the batch without the pause must leave every row committed"
        );
    }
}

/// RULE: the bound is on OUTRUNNING the call limit and not on pausing at all, so a batch whose
/// every parameter set pauses INSIDE what one call may spend is served and commits every one
/// of them.
#[tokio::test]
async fn a_batch_that_pauses_inside_the_call_limit_commits_every_set() {
    let api = DataApi::new();
    api.shorten_the_call_limit(SHORTENED_LIMIT);
    api.run(json!({"sql": "CREATE TABLE ledger_rows (id BIGINT PRIMARY KEY)"}))
        .await;

    let ids = [41, 42, 43];
    let sets = ids
        .iter()
        .map(|id| {
            json!([
                parameter("id", json!({"longValue": id})),
                // A pause every set of which fits inside the shortened limit together.
                parameter("pause", json!({"doubleValue": 0.01})),
            ])
        })
        .collect::<Vec<_>>();
    let (status, served) = tokio::time::timeout(
        NEVER_LEFT_OPEN,
        api.batch(json!({"sql": INSERT_AFTER_A_PAUSE, "parameterSets": sets})),
    )
    .await
    .unwrap_or_else(|_| panic!("case a batch pausing inside the limit: the call was left open"));
    assert_eq!(
        (status, list(&served, "updateResults").len()),
        (200, ids.len()),
        "case a batch pausing inside the limit: expected one result per set, got {status} \
         {served}"
    );
    assert_eq!(
        stored_ids(&api).await,
        ids.to_vec(),
        "case a batch pausing inside the limit: every set must be committed"
    );
}

/// The parameter sets of a batch that asks for no pause: one set per id in `ids`.
fn quick_sets(ids: &[i64]) -> Vec<Value> {
    ids.iter()
        .map(|id| {
            json!([
                parameter("id", json!({"longValue": id})),
                parameter("pause", json!({"longValue": 0})),
            ])
        })
        .collect()
}

/// The ids the table holds now, in key order.
async fn stored_ids(api: &DataApi) -> Vec<i64> {
    let read = api
        .run(json!({"sql": "SELECT id FROM ledger_rows ORDER BY id"}))
        .await;
    list(&read, "records")
        .iter()
        .map(|record| record[0]["longValue"].as_i64().unwrap_or(i64::MIN))
        .collect()
}

/// How many OTHER backends of this server are running the batch's statement, read from the
/// server's own view of its activity.
///
/// Polled until the view reports none, rather than waited on for a time: the call that was
/// refused is answered, so its backend is gone by the time this is asked — and a host that is
/// slower to get there is given a generous deadline to.
async fn running_backends(api: &DataApi, case: &str) -> i64 {
    let gone_by = Instant::now() + NEVER_LEFT_OPEN;
    loop {
        let view = api
            .run(json!({
                "sql": "SELECT COUNT(*) FILTER (WHERE pid <> pg_backend_pid()) AS others \
                        FROM pg_stat_activity WHERE query LIKE 'INSERT INTO ledger_rows %'",
            }))
            .await;
        let others = list(&view, "records")
            .first()
            .and_then(|record| record[0]["longValue"].as_i64())
            .unwrap_or_else(|| panic!("case {case:?}: the view answers a count, got {view}"));
        if others == 0 || Instant::now() >= gone_by {
            return others;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
