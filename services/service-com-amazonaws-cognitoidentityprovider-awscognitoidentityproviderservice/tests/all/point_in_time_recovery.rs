// SPDX-License-Identifier: CC0-1.0

//! POINT-IN-TIME RECOVERY of a user pool over the wire, driven through the
//! router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: every `InitiatePointInTimeRecovery` request is ANSWERED
//! with exactly one response computed from the pool's stored state — 200
//! carrying the `Restoration` record the call minted, or the modelled refusal
//! for the cause the request ran into (an absent pool, a feature plan that does
//! not include the feature, a recovery point outside the published window, or a
//! recovery the pool already holds) — and the recovery the call mints is a real
//! resource of the pool: a later describe, listing, cancel or start reads the
//! stored record, and applying it changes the pool's own entities.
//!
//! The statuses a recovery moves through are ones the CLOCK owes
//! (`PREVIEW_GENERATING` -> `PREVIEW_GENERATED`, `RESTORING` ->
//! `RESTORE_COMPLETED`), so every wait here looks again for the CONDITION until
//! a generous deadline rather than sleeping a span, and nothing asserts on
//! elapsed time.
//!
//! This suite keeps the engine handle its router was built from: a recovery
//! point is "at least 15 minutes in the past" and "can't be earlier than the
//! creation time of the user pool", so rewinding the STORED creation instants of
//! a pool and its users is the only way a test reaches an admissible recovery
//! point at all.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes it to this service, and the
/// Region it names is the Region the request was addressed to. The signature is
/// never checked here: the suite turns request authentication off.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// The Region every pool of this suite is created in, which therefore holds its
/// PRIMARY replica.
const POOL_REGION: &str = "us-east-1";

/// A Region a pool is replicated to, which therefore holds a SECONDARY replica
/// of it. Replication needs "a customer-managed key", which
/// [`replicated_pool`] names without creating one.
const REPLICA_REGION: &str = "eu-west-1";

/// The key such a pool names, exactly as the sibling suites of this crate do.
const MULTI_REGION_KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/multi-region-example";

/// One hour, the unit the ages below are stated in.
const HOUR: Duration = Duration::from_secs(60 * 60);

/// One day.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How long a status the clock owes is waited for before the wait is called a
/// failure: generous, because what is waited for is the CONDITION and the spans
/// themselves are sub-second.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll loop waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The statuses a recovery whose preview is still standing may report: the
/// generation is a span the clock owes, so a response served either side of it
/// is correct and no row reads one of them off how fast the host ran.
const PREVIEW_STATUSES: [&str; 2] = ["PREVIEW_GENERATING", "PREVIEW_GENERATED"];

/// One emulator with just this service mounted, beside the engine its state
/// lives in.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// Call `operation` with `body` in the Region this suite's pools live in, and
/// return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in(router, POOL_REGION, operation, body).await
}

/// Call `operation` with `body` in `region` — the Region the request is
/// addressed to, which is what decides whether the Region it reached serves a
/// write of the pool's own data — and return its status and JSON response body.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization(region))
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The wire error code of an error body: the `__type` member, without the
/// namespace a protocol may prefix it with.
fn error_code(payload: &Value) -> &str {
    let rendered = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    rendered.rsplit('#').next().unwrap_or(rendered)
}

/// The `message` member of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool on `tier` whose stored creation instant is `age` in the past, and its
/// minted id.
///
/// The creation instant is REWOUND in the store because a recovery point "can't
/// be earlier than the creation time of the user pool" and is "at least 15
/// minutes in the past" (`InitiatePointInTimeRecovery`): a pool created by this
/// very call admits no recovery point at all, so no test could reach one.
async fn aged_pool(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    tier: &str,
    age: Duration,
) -> String {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": name, "UserPoolTier": tier }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a created pool carries its id: {created}"))
        .to_string();
    age_pool(engine, &user_pool_id, age);
    user_pool_id
}

/// Rewind the stored creation instant of `user_pool_id` by `age`, for the reason
/// [`aged_pool`] states.
fn age_pool(engine: &Arc<engine::InMemoryEngine>, user_pool_id: &str, age: Duration) {
    let store = state::service_state(&**engine).expect("this service's state");
    let mut guard = store.lock();
    let pool = guard.pool_mut(user_pool_id).expect("the stored pool");
    pool.creation_date = SystemTime::now() - age;
}

/// Rewind the stored instants of `username` in `user_pool_id` by `age`, so the
/// profile existed at a recovery point this suite can name.
fn age_user(
    engine: &Arc<engine::InMemoryEngine>,
    user_pool_id: &str,
    username: &str,
    age: Duration,
) {
    let store = state::service_state(&**engine).expect("this service's state");
    let mut guard = store.lock();
    let user = guard
        .pool_mut(user_pool_id)
        .and_then(|pool| pool.user_mut(username))
        .expect("the stored user");
    let at = SystemTime::now() - age;
    user.user_create_date = at;
    user.user_last_modified_date = at;
}

/// The recovery `restore_id` of `user_pool_id` as a describe reports it.
async fn describe(router: &MultiServiceRouter, user_pool_id: &str, restore_id: &str) -> Value {
    let read = ok(
        router,
        "DescribePointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreId": restore_id }),
    )
    .await;
    read["Restoration"].clone()
}

/// Read the stored recovery until it reports `wanted`, and return it as it read
/// then.
///
/// The CONDITION is what this waits for, not a span of time: the clock owes the
/// move, so the loop looks again until the recovery reports it or
/// [`POLL_DEADLINE`] passes.
async fn poll_until_status(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    restore_id: &str,
    wanted: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let restoration = describe(router, user_pool_id, restore_id).await;
        let reported = restoration
            .get("RestoreStatus")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if reported == wanted {
            return restoration;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the recovery to reach {wanted}, last read {restoration}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `RestorePreview` row of `entity`, as the preview reports it.
fn preview_row<'a>(preview: &'a Value, entity: &str) -> &'a Value {
    preview
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("Entity").and_then(Value::as_str) == Some(entity))
        })
        .unwrap_or_else(|| panic!("the preview carries a {entity} row: {preview}"))
}

/// Whether `restore_id` has the shape a minted recovery id carries: the modelled
/// `RestoreIdType` is a 36-character lowercase hexadecimal UUID
/// (`smithy_query(query="shape",shape="RestoreIdType")`).
fn is_restore_id_shaped(restore_id: &str) -> bool {
    let groups: Vec<&str> = restore_id.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(groups.iter())
            .all(|(width, group)| {
                group.len() == *width
                    && group
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
}

/// RULE: a recovery is a RESOURCE of the pool — one initiation mints it, a
/// describe and a listing report the stored record with the status the clock
/// owes it, a cancel discards it and changes nothing of the pool's data, and a
/// start APPLIES it: the entities created after the recovery point, which the
/// preview counted as deletes, are gone from the pool afterwards and the ones
/// that existed at the recovery point remain.
#[tokio::test]
async fn a_recovery_is_minted_reported_discarded_and_applied() {
    let case = "a recovery of a pool whose newest user and group postdate the recovery point";
    let (router, engine) = router_and_engine();
    // The pool predates the recovery point; the point itself is an hour in the
    // past, inside the Essentials plan's one-day recovery period.
    let user_pool_id = aged_pool(&router, &engine, "pitr-lifecycle", "ESSENTIALS", 2 * DAY).await;
    let recovery_point = SystemTime::now() - HOUR;

    // One user that existed at the recovery point and one created after it, plus
    // a group created after it: what the recovery deletes is read off those
    // stored instants.
    for username in ["alice", "bob"] {
        ok(
            &router,
            "AdminCreateUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
    }
    age_user(&engine, &user_pool_id, "alice", 3 * HOUR);
    ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": user_pool_id, "GroupName": "newcomers" }),
    )
    .await;

    let initiated = ok(
        &router,
        "InitiatePointInTimeRecovery",
        &json!({
            "UserPoolId": user_pool_id,
            "RestoreTimestamp": unix_seconds(recovery_point),
        }),
    )
    .await;
    let restoration = &initiated["Restoration"];
    let restore_id = restoration["RestoreId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an initiation answers a recovery id: {initiated}"))
        .to_string();
    assert!(
        is_restore_id_shaped(&restore_id),
        "case {case:?}: expected a UUID-shaped RestoreId, got {restore_id:?}"
    );
    let reported = restoration["RestoreStatus"].as_str().unwrap_or("<none>");
    assert!(
        PREVIEW_STATUSES.contains(&reported),
        "case {case:?}: expected one of {PREVIEW_STATUSES:?}, got {reported} in {initiated}"
    );
    assert_eq!(
        restoration["RestoreTimestamp"].as_i64(),
        Some(unix_seconds(recovery_point)),
        "case {case:?}: the recovery reports the point the request named, got {initiated}"
    );
    assert!(
        restoration["TriggerTimestamp"].as_f64().is_some(),
        "case {case:?}: the recovery reports when it was initiated, got {initiated}"
    );

    // The preview is due a moment after the initiation; what it counts is read
    // off the pool's own entities.
    let generated = poll_until_status(
        &router,
        case,
        &user_pool_id,
        &restore_id,
        "PREVIEW_GENERATED",
    )
    .await;
    let preview = &generated["RestorePreview"];
    for (entity, deletes, updates) in [
        ("Users", 1, 0),
        ("Groups", 1, 0),
        ("User MFAs", 0, 0),
        ("Passkeys", 0, 0),
    ] {
        let row = preview_row(preview, entity);
        assert_eq!(
            row["DeleteCount"].as_i64(),
            Some(deletes),
            "case {case:?}: expected {deletes} {entity} to be deleted, got {row}"
        );
        assert_eq!(
            row["UpdateCount"].as_i64(),
            Some(updates),
            "case {case:?}: expected {updates} {entity} to be updated, got {row}"
        );
        assert_eq!(
            row["CreateCount"].as_i64(),
            Some(0),
            "case {case:?}: no {entity} is re-created, got {row}"
        );
    }

    // The listing serves the same stored record as a summary.
    let listed = ok(
        &router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let summaries = listed["Restorations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a listing carries its collection: {listed}"));
    assert_eq!(
        summaries.len(),
        1,
        "case {case:?}: expected the pool's one recovery, got {listed}"
    );
    assert_eq!(
        summaries[0]["RestoreId"].as_str(),
        Some(restore_id.as_str()),
        "case {case:?}: the listing names the stored recovery, got {listed}"
    );
    assert_eq!(
        summaries[0]["RestoreStatus"].as_str(),
        Some("PREVIEW_GENERATED"),
        "case {case:?}: the listing reports the stored status, got {listed}"
    );

    // A discarded recovery changes nothing: the user created after the recovery
    // point is still there afterwards.
    let cancelled = ok(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreId": restore_id }),
    )
    .await;
    assert_eq!(
        cancelled["Restoration"]["RestoreStatus"].as_str(),
        Some("PREVIEW_CANCELLED"),
        "case {case:?}: a discarded recovery reports it, got {cancelled}"
    );
    assert_eq!(
        describe(&router, &user_pool_id, &restore_id).await["RestoreStatus"].as_str(),
        Some("PREVIEW_CANCELLED"),
        "case {case:?}: the stored recovery keeps the status the cancel wrote"
    );
    ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "bob" }),
    )
    .await;

    // A second recovery is admitted, because the first is no longer active, and
    // applying it removes exactly what its preview counted as deletes.
    let second = ok(
        &router,
        "InitiatePointInTimeRecovery",
        &json!({
            "UserPoolId": user_pool_id,
            "RestoreTimestamp": unix_seconds(recovery_point),
        }),
    )
    .await;
    let second_id = second["Restoration"]["RestoreId"]
        .as_str()
        .expect("the second recovery carries an id")
        .to_string();
    assert_ne!(
        second_id, restore_id,
        "case {case:?}: each initiation mints a recovery of its own"
    );
    poll_until_status(
        &router,
        case,
        &user_pool_id,
        &second_id,
        "PREVIEW_GENERATED",
    )
    .await;
    let started = ok(
        &router,
        "StartPointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreId": second_id }),
    )
    .await;
    let reported = started["Restoration"]["RestoreStatus"]
        .as_str()
        .unwrap_or("<none>");
    assert!(
        ["RESTORING", "RESTORE_COMPLETED"].contains(&reported),
        "case {case:?}: an applied recovery reports its restore, got {started}"
    );
    poll_until_status(
        &router,
        case,
        &user_pool_id,
        &second_id,
        "RESTORE_COMPLETED",
    )
    .await;

    // The pool's own entities, after the recovery: what postdated the recovery
    // point is gone and what existed at it remains.
    ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "alice" }),
    )
    .await;
    let (status, payload) = call(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "bob" }),
    )
    .await;
    assert_ne!(
        status, 200,
        "case {case:?}: the profile created after the recovery point is gone, got {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "UserNotFoundException",
        "case {case:?}: expected UserNotFoundException, got {payload}"
    );
    let (status, payload) = call(
        &router,
        "GetGroup",
        &json!({ "UserPoolId": user_pool_id, "GroupName": "newcomers" }),
    )
    .await;
    assert_ne!(
        status, 200,
        "case {case:?}: the group created after the recovery point is gone, got {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {payload}"
    );

    // A recovery that has run is no longer one to discard.
    let (status, payload) = call(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreId": second_id }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a completed recovery is not discarded, got {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "InvalidParameterException",
        "case {case:?}: expected InvalidParameterException, got {payload}"
    );
}

/// `at` as whole seconds since the epoch, the form an AWS JSON timestamp travels
/// in ("Amazon Cognito returns this timestamp in UNIX epoch time format").
fn unix_seconds(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs(),
    )
    .expect("an instant inside the epoch range")
}

/// One row of the recovery-point table.
#[derive(Debug)]
struct PointCase {
    /// What this row asserts.
    case: &'static str,
    /// The feature plan the pool is on.
    tier: &'static str,
    /// How long ago the pool was created.
    pool_age: Duration,
    /// How long ago the recovery point the request names lies.
    point_age: Duration,
    /// The HTTP status the request earns.
    status: u16,
    /// The wire error code it earns, or `None` for a request that is served.
    code: Option<&'static str>,
}

/// RULE: a recovery point is admitted only inside the window the published
/// requirements bound — at least 15 minutes in the past, inside the recovery
/// period of the pool's feature plan (up to 1 day on Essentials, up to 14 days
/// on Plus) and not earlier than the pool itself — and a pool whose feature plan
/// does not include point-in-time recovery is refused the operation outright.
/// Every other request is served.
///
/// The rows differ along the plan, the pool's age and where the point falls
/// relative to each bound, including each published bound and a point past it.
#[tokio::test]
async fn a_recovery_point_is_admitted_only_inside_the_published_window() {
    let rows = [
        PointCase {
            case: "a point five minutes in the past, inside the 15-minute floor",
            tier: "ESSENTIALS",
            pool_age: 2 * DAY,
            point_age: Duration::from_secs(5 * 60),
            status: 400,
            code: Some("InvalidParameterException"),
        },
        PointCase {
            case: "a point just past the 15-minute floor",
            tier: "ESSENTIALS",
            pool_age: 2 * DAY,
            point_age: Duration::from_secs(16 * 60),
            status: 200,
            code: None,
        },
        PointCase {
            case: "a point inside the Essentials plan's one-day period",
            tier: "ESSENTIALS",
            pool_age: 10 * DAY,
            point_age: 23 * HOUR,
            status: 200,
            code: None,
        },
        PointCase {
            // The Plus plan recovers this far and the Essentials plan does not, so
            // the obstacle is the pool's PLAN rather than the value.
            case: "a point two days back, past the Essentials plan's period",
            tier: "ESSENTIALS",
            pool_age: 10 * DAY,
            point_age: 2 * DAY,
            status: 400,
            code: Some("FeatureUnavailableInTierException"),
        },
        PointCase {
            // Past every published window, on a plan that is not the widest: the
            // plan a caller would have to be on for a point past its own window is
            // what the refusal names, whichever side of the wider window the point
            // falls.
            case: "a point a month back on Essentials, further than any plan recovers",
            tier: "ESSENTIALS",
            pool_age: 60 * DAY,
            point_age: 30 * DAY,
            status: 400,
            code: Some("FeatureUnavailableInTierException"),
        },
        PointCase {
            case: "the same two days back on the Plus plan, which serves 14",
            tier: "PLUS",
            pool_age: 10 * DAY,
            point_age: 2 * DAY,
            status: 200,
            code: None,
        },
        PointCase {
            case: "a point inside the Plus plan's 14-day period",
            tier: "PLUS",
            pool_age: 20 * DAY,
            point_age: 13 * DAY,
            status: 200,
            code: None,
        },
        PointCase {
            case: "a point 15 days back, past the Plus plan's period",
            tier: "PLUS",
            pool_age: 20 * DAY,
            point_age: 15 * DAY,
            status: 400,
            code: Some("InvalidParameterException"),
        },
        PointCase {
            case: "a point inside the plan's period but before the pool existed",
            tier: "PLUS",
            pool_age: DAY,
            point_age: 2 * DAY,
            status: 400,
            code: Some("InvalidParameterException"),
        },
        PointCase {
            case: "a pool on the Lite plan, which does not include the feature",
            tier: "LITE",
            pool_age: 10 * DAY,
            point_age: HOUR,
            // The model gives this class 403; this `awsJson1_1` endpoint carries
            // every modelled client refusal as a 400 whose `__type` names the
            // class, which is what the sibling suites of this crate assert too.
            status: 400,
            code: Some("FeatureUnavailableInTierException"),
        },
    ];

    let (router, engine) = router_and_engine();
    for (index, row) in rows.iter().enumerate() {
        let PointCase {
            case,
            tier,
            pool_age,
            point_age,
            status: expected_status,
            code,
        } = row;
        let user_pool_id = aged_pool(
            &router,
            &engine,
            &format!("pitr-window-{index}"),
            tier,
            *pool_age,
        )
        .await;
        let (status, payload) = call(
            &router,
            "InitiatePointInTimeRecovery",
            &json!({
                "UserPoolId": user_pool_id,
                "RestoreTimestamp": unix_seconds(SystemTime::now() - *point_age),
            }),
        )
        .await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {payload}"
        );
        match code {
            Some(expected) => {
                assert_eq!(
                    error_code(&payload),
                    *expected,
                    "case {case:?}: expected {expected}, got {payload}"
                );
                assert!(
                    !error_message(&payload).is_empty(),
                    "case {case:?}: the refusal states its cause, got {payload}"
                );
            }
            None => {
                let reported = payload["Restoration"]["RestoreStatus"]
                    .as_str()
                    .unwrap_or("<none>");
                assert!(
                    PREVIEW_STATUSES.contains(&reported),
                    "case {case:?}: expected one of {PREVIEW_STATUSES:?}, got {payload}"
                );
            }
        }
    }
}

/// RULE: a pool holds one ACTIVE recovery at a time — a further initiation is
/// refused while a recovery's preview stands — and the pool admits another one
/// as soon as that recovery is over.
#[tokio::test]
async fn a_pool_holds_one_active_recovery_at_a_time() {
    let case = "a second initiation while the first recovery's preview stands";
    let (router, engine) = router_and_engine();
    let user_pool_id = aged_pool(&router, &engine, "pitr-active", "PLUS", 10 * DAY).await;
    let point = json!(unix_seconds(SystemTime::now() - HOUR));

    let first = ok(
        &router,
        "InitiatePointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": point }),
    )
    .await;
    let restore_id = first["Restoration"]["RestoreId"]
        .as_str()
        .expect("the first recovery carries an id")
        .to_string();

    let (status, payload) = call(
        &router,
        "InitiatePointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": point }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the second initiation to be refused, got {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "LimitExceededException",
        "case {case:?}: expected LimitExceededException, got {payload}"
    );

    // Once the first recovery is discarded it holds the pool no longer.
    ok(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreId": restore_id }),
    )
    .await;
    let third = ok(
        &router,
        "InitiatePointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": point }),
    )
    .await;
    assert!(
        third["Restoration"]["RestoreId"].as_str().is_some(),
        "case {case:?}: a pool with no active recovery admits another, got {third}"
    );
}

/// RULE: every operation of the family answers a request addressing something
/// the account does not hold as the MISSING RESOURCE it is —
/// `ResourceNotFoundException`, naming the pool it could not find or the
/// recovery the pool holds no record of.
///
/// The model gives that class 404; this `awsJson1_1` endpoint carries every
/// modelled client refusal as a 400 whose `__type` names the class, which is
/// what the sibling suites of this crate assert too.
#[tokio::test]
async fn an_absent_pool_or_recovery_is_refused_as_a_missing_resource() {
    let (router, engine) = router_and_engine();
    let user_pool_id = aged_pool(&router, &engine, "pitr-absent", "PLUS", 10 * DAY).await;
    // A well-formed `RestoreId` of a recovery nothing initiated.
    let unknown_id = "00000000-0000-4000-8000-000000000000";
    let absent_pool = "us-east-1_aaaaaaaaa";
    let recovery_point = json!(unix_seconds(SystemTime::now() - HOUR));

    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an initiation against a pool the account does not hold",
            "InitiatePointInTimeRecovery",
            json!({ "UserPoolId": absent_pool, "RestoreTimestamp": recovery_point }),
            format!("User pool {absent_pool} does not exist."),
        ),
        (
            "a describe against a pool the account does not hold",
            "DescribePointInTimeRecovery",
            json!({ "UserPoolId": absent_pool, "RestoreId": unknown_id }),
            format!("User pool {absent_pool} does not exist."),
        ),
        (
            "a listing against a pool the account does not hold",
            "ListPointInTimeRecoveries",
            json!({ "UserPoolId": absent_pool }),
            format!("User pool {absent_pool} does not exist."),
        ),
        (
            "a describe of a recovery the pool holds no record of",
            "DescribePointInTimeRecovery",
            json!({ "UserPoolId": user_pool_id, "RestoreId": unknown_id }),
            format!("Restore order {unknown_id} does not exist."),
        ),
        (
            "a cancel of a recovery the pool holds no record of",
            "CancelPointInTimeRecovery",
            json!({ "UserPoolId": user_pool_id, "RestoreId": unknown_id }),
            format!("Restore order {unknown_id} does not exist."),
        ),
        (
            "a start of a recovery the pool holds no record of",
            "StartPointInTimeRecovery",
            json!({ "UserPoolId": user_pool_id, "RestoreId": unknown_id }),
            format!("Restore order {unknown_id} does not exist."),
        ),
    ];

    for (case, operation, body, message) in rows {
        let (status, payload) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            message,
            "case {case:?}: expected the message {message:?}, got {payload}"
        );
    }
}

/// RULE: a pool nothing has initiated a recovery of reports an EMPTY collection
/// of recoveries rather than an absent one, which is what a paginating client
/// reads.
#[tokio::test]
async fn a_pool_with_no_recovery_lists_an_empty_collection() {
    let case = "a listing of a pool nothing has initiated a recovery of";
    let (router, engine) = router_and_engine();
    let user_pool_id = aged_pool(&router, &engine, "pitr-empty", "ESSENTIALS", DAY).await;
    let listed = ok(
        &router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    assert_eq!(
        listed["Restorations"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected an empty collection, got {listed}"
    );
    assert!(
        listed["NextToken"].is_null(),
        "case {case:?}: a single page resumes nothing, got {listed}"
    );
}

/// What the addressed pool's stored state holds when a row initiates its
/// recovery — the cause the request runs into, reached through STATE rather than
/// through the shape of the request.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// Nothing stands in the way, so the recovery is minted.
    Nothing,
    /// The request reached a Region holding a secondary replica of the pool.
    SecondaryReplicaRegion,
    /// A user import job of the pool is running.
    RunningImportJob,
    /// The pool has already had the recovery previews its 24-hour quota allows.
    DayOfPreviewsSpent,
    /// The account holds no pool of the id the request names.
    AbsentPool,
}

/// The one answer a row's state earns — stated as a choice, so no row can name
/// an error class without the sentence it carries.
#[derive(Debug)]
enum Answer {
    /// The recovery is minted, and the response carries the stored record.
    Served,
    /// The request is refused with this modelled error class, carrying this
    /// whole sentence.
    Refused {
        code: &'static str,
        message: String,
    },
}

/// One row of the answered-outcome table: the state the pool is in, and the one
/// answer that state earns.
#[derive(Debug)]
struct AnswerCase {
    /// What this row asserts.
    case: &'static str,
    /// The state the pool is put in before the recovery is initiated.
    standing: Standing,
    /// The HTTP status the request earns.
    status: u16,
    /// The outcome the request earns.
    answer: Answer,
    /// How many recoveries the pool holds afterwards, or `None` where there is
    /// no pool to ask.
    stored_after: Option<usize>,
}

/// The id of a pool nothing created, in the form `UserPoolIdType` fixes
/// (`^[\w-]+_[0-9a-zA-Z]+$`).
const ABSENT_POOL: &str = "us-east-1_aaaaaaaaa";

/// How many recovery previews of one pool a 24-hour period admits: "You can
/// create up to three recovery previews of a user pool ... in a 24-hour period"
/// (`InitiatePointInTimeRecovery` in this service's model).
const PREVIEWS_PER_DAY: usize = 3;

/// A pool on the Plus plan whose stored creation instant is `age` in the past
/// and which holds a SECONDARY replica in [`REPLICA_REGION`], and its minted id.
///
/// "A user pool with multi-Region replication requires a customer-managed key",
/// which this names without creating one, exactly as the sibling suites of this
/// crate do.
async fn replicated_pool(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    age: Duration,
) -> String {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "UserPoolTier": "PLUS",
            "KeyConfiguration": {
                "KeyType": "CUSTOMER_MANAGED_KEY",
                "KmsKeyArn": MULTI_REGION_KEY_ARN,
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a created pool carries its id: {created}"))
        .to_string();
    age_pool(engine, &user_pool_id, age);
    ok(
        router,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;
    user_pool_id
}

/// Store a user import job of `user_pool_id` that is RUNNING as of now.
///
/// A job's `InProgress` move and its completion are both spans the clock owes,
/// so the instants the status is computed from are written here rather than
/// waited for: no row of the table reads a status off how fast the host ran, and
/// the job stays running for the whole test.
fn running_import_job(engine: &Arc<engine::InMemoryEngine>, user_pool_id: &str) {
    let now = SystemTime::now();
    let store = state::service_state(&**engine).expect("this service's state");
    let mut guard = store.lock();
    let pool = guard.pool_mut(user_pool_id).expect("the stored pool");
    let mut job = state::UserImportJob::new(
        "import-under-way".to_string(),
        "an import that is under way".to_string(),
        user_pool_id.to_string(),
        "arn:aws:iam::000000000000:role/cognito-import".to_string(),
        None,
        None,
        now,
    );
    job.start_date = Some(now);
    job.in_progress_at = Some(now);
    job.completed_at = Some(now + DAY);
    pool.user_import_jobs.insert(job.job_id.clone(), job);
}

/// RULE: `InitiatePointInTimeRecovery` is a synchronous call, so every request
/// it is handed is ANSWERED — exactly once, within the request itself, with an
/// outcome computed from the addressed pool's stored state: HTTP 200 carrying
/// the `Restoration` the call stored, or the modelled error for the cause the
/// request ran into. No request is left without a response, and a refused one
/// stores no recovery.
///
/// The rows differ along the cause: nothing in the way, the Region the request
/// reached, a write of the pool's users already under way, the pool's spent
/// quota of previews, and a pool the account does not hold. Each asserts the
/// status, the error class and the whole sentence, and what the pool holds
/// afterwards.
#[tokio::test]
async fn every_initiation_is_answered_with_one_modelled_outcome() {
    let rows = [
        AnswerCase {
            case: "a pool on a plan that includes the feature, with nothing in the way",
            standing: Standing::Nothing,
            status: 200,
            answer: Answer::Served,
            stored_after: Some(1),
        },
        AnswerCase {
            case: "a request that reached a Region holding a secondary replica of the pool",
            standing: Standing::SecondaryReplicaRegion,
            // The model gives this class 400; this `awsJson1_1` endpoint carries
            // every modelled client refusal as a 400 whose `__type` names the
            // class, which is what the sibling suites of this crate assert too.
            status: 400,
            answer: Answer::Refused {
                code: "OperationNotEnabledException",
                message: "This operation is not enabled in this region for this User Pool"
                    .to_string(),
            },
            stored_after: Some(0),
        },
        AnswerCase {
            case: "a pool whose users a user import job is placing right now",
            standing: Standing::RunningImportJob,
            status: 400,
            answer: Answer::Refused {
                code: "ConcurrentModificationException",
                message: "You can't initiate a recovery while a user import job is in progress in \
                          your user pool."
                    .to_string(),
            },
            stored_after: Some(0),
        },
        AnswerCase {
            case: "a pool that has already had its day's recovery previews",
            standing: Standing::DayOfPreviewsSpent,
            status: 400,
            answer: Answer::Refused {
                code: "LimitExceededException",
                message: "You can create up to three recovery previews of a user pool in a \
                          24-hour period."
                    .to_string(),
            },
            stored_after: Some(PREVIEWS_PER_DAY),
        },
        AnswerCase {
            case: "a pool the account does not hold",
            standing: Standing::AbsentPool,
            status: 400,
            answer: Answer::Refused {
                code: "ResourceNotFoundException",
                message: format!("User pool {ABSENT_POOL} does not exist."),
            },
            stored_after: None,
        },
    ];

    let (router, engine) = router_and_engine();
    for (index, row) in rows.iter().enumerate() {
        let AnswerCase {
            case,
            standing,
            status: expected_status,
            answer,
            stored_after,
        } = row;
        let name = format!("pitr-answered-{index}");
        // Every pool is well past the recovery point the row names, so the point
        // itself is admissible and the row asserts the cause it set up.
        let (user_pool_id, region) = match standing {
            Standing::SecondaryReplicaRegion => (
                replicated_pool(&router, &engine, &name, 10 * DAY).await,
                REPLICA_REGION,
            ),
            Standing::AbsentPool => (ABSENT_POOL.to_string(), POOL_REGION),
            _ => (
                aged_pool(&router, &engine, &name, "PLUS", 10 * DAY).await,
                POOL_REGION,
            ),
        };
        let initiation = json!({
            "UserPoolId": user_pool_id,
            "RestoreTimestamp": unix_seconds(SystemTime::now() - HOUR),
        });
        match standing {
            Standing::RunningImportJob => running_import_job(&engine, &user_pool_id),
            Standing::DayOfPreviewsSpent => {
                // The day's previews are spent by initiating and DISCARDING that
                // many: a discarded recovery holds the pool no longer, so the
                // request under test is the one past the quota rather than one
                // the pool's active recovery holds up.
                for spent in 0..PREVIEWS_PER_DAY {
                    let initiated = ok(&router, "InitiatePointInTimeRecovery", &initiation).await;
                    let spent_id = initiated["Restoration"]["RestoreId"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: preview {spent} carries an id: {initiated}")
                        })
                        .to_string();
                    ok(
                        &router,
                        "CancelPointInTimeRecovery",
                        &json!({ "UserPoolId": user_pool_id, "RestoreId": spent_id }),
                    )
                    .await;
                }
            }
            _ => {}
        }

        let (status, payload) =
            call_in(&router, region, "InitiatePointInTimeRecovery", &initiation).await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {payload}"
        );
        match answer {
            Answer::Refused {
                code: expected_code,
                message: expected_message,
            } => {
                assert_eq!(
                    error_code(&payload),
                    *expected_code,
                    "case {case:?}: expected {expected_code}, got {payload}"
                );
                assert_eq!(
                    error_message(&payload),
                    expected_message.as_str(),
                    "case {case:?}: expected the message {expected_message:?}, got {payload}"
                );
                assert!(
                    payload.get("Restoration").is_none(),
                    "case {case:?}: a refusal answers no recovery at all, got {payload}"
                );
            }
            Answer::Served => {
                let restoration = &payload["Restoration"];
                let restore_id = restoration["RestoreId"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: a served initiation answers a recovery id: {payload}")
                });
                assert!(
                    is_restore_id_shaped(restore_id),
                    "case {case:?}: expected a UUID-shaped RestoreId, got {restore_id:?}"
                );
                let reported = restoration["RestoreStatus"].as_str().unwrap_or("<none>");
                assert!(
                    PREVIEW_STATUSES.contains(&reported),
                    "case {case:?}: expected one of {PREVIEW_STATUSES:?}, got {payload}"
                );
                // The answer is the STORED record: the describe of that id reads
                // back the recovery this call minted.
                let read = describe(&router, &user_pool_id, restore_id).await;
                assert_eq!(
                    read["RestoreTimestamp"],
                    restoration["RestoreTimestamp"],
                    "case {case:?}: the stored recovery is the one the call answered, got {read}"
                );
                assert_eq!(
                    read["TriggerTimestamp"],
                    restoration["TriggerTimestamp"],
                    "case {case:?}: the stored recovery is the one the call answered, got {read}"
                );
            }
        }

        if let Some(expected_held) = stored_after {
            let listed = ok(
                &router,
                "ListPointInTimeRecoveries",
                &json!({ "UserPoolId": user_pool_id }),
            )
            .await;
            assert_eq!(
                listed["Restorations"].as_array().map(Vec::len),
                Some(*expected_held),
                "case {case:?}: expected the pool to hold {expected_held} recoveries, got {listed}"
            );
        }
    }
}

/// How many initiations overlap in one row of the race below: a lone caller, a
/// pair, and more callers than a pool's day of previews admits.
const OVERLAPPING_INITIATIONS: [usize; 3] = [1, 2, 5];

/// The sentence a `LimitExceededException` carries for the pool's standing
/// recovery: "A user pool can have only one active recovery at a time"
/// (`InitiatePointInTimeRecovery` in this service's model).
const ONE_ACTIVE_RECOVERY: &str = "A user pool can have only one active recovery at a time.";

/// One emulator shared by every racer, so the overlapping calls reach one store.
fn shared_router() -> (Arc<MultiServiceRouter>, Arc<engine::InMemoryEngine>) {
    let (router, engine) = router_and_engine();
    (Arc::new(router), engine)
}

/// RULE: `InitiatePointInTimeRecovery` completes INSIDE the request that
/// carries it, so every request is answered exactly once however many arrive at
/// the same time: overlapping initiations of ONE pool are serialized — one is
/// served the recovery it minted and each of the others is refused with the
/// modelled error for the recovery the pool holds — and the pool afterwards
/// holds exactly the one recovery that was served.
///
/// The rows differ along how many callers overlap. Nothing here waits for a
/// span: every racer's answer is awaited, and what is asserted is which answers
/// came back, never how long they took.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_initiations_of_one_pool_are_each_answered_and_mint_one_recovery() {
    for racers in OVERLAPPING_INITIATIONS {
        let case = format!("{racers} initiations of one pool arriving at once");
        let (router, engine) = shared_router();
        let user_pool_id = aged_pool(&router, &engine, "pitr-overlapping", "PLUS", 10 * DAY).await;
        let point = json!(unix_seconds(SystemTime::now() - HOUR));

        let mut tasks = Vec::new();
        for racer in 0..racers {
            let router = Arc::clone(&router);
            let body = json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": point });
            tasks.push(tokio::spawn(async move {
                (
                    racer,
                    call(&router, "InitiatePointInTimeRecovery", &body).await,
                )
            }));
        }

        let mut minted: Vec<String> = Vec::new();
        for task in tasks {
            let (racer, (status, payload)) =
                task.await.expect("a racing initiation must not panic");
            match status {
                200 => {
                    let restore_id = payload["Restoration"]["RestoreId"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case}: racer {racer} was served without a recovery id, \
                                 got {payload}"
                            )
                        });
                    assert!(
                        is_restore_id_shaped(restore_id),
                        "case {case}: racer {racer} expected a UUID-shaped RestoreId, \
                         got {restore_id:?}"
                    );
                    minted.push(restore_id.to_string());
                }
                400 => {
                    assert_eq!(
                        error_code(&payload),
                        "LimitExceededException",
                        "case {case}: racer {racer} expected LimitExceededException for the \
                         recovery the pool already holds, got {payload}"
                    );
                    assert_eq!(
                        error_message(&payload),
                        ONE_ACTIVE_RECOVERY,
                        "case {case}: racer {racer} expected the message \
                         {ONE_ACTIVE_RECOVERY:?}, got {payload}"
                    );
                }
                other => panic!(
                    "case {case}: racer {racer} expected either the recovery it minted or a \
                     modelled refusal, got {other} with {payload}"
                ),
            }
        }

        assert_eq!(
            minted.len(),
            1,
            "case {case}: expected exactly one of the overlapping initiations to be served, \
             got the ids {minted:?}"
        );
        let listed = ok(
            &router,
            "ListPointInTimeRecoveries",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        assert_eq!(
            listed_ids(&listed),
            vec![minted[0].clone()],
            "case {case}: expected the pool to hold exactly the recovery the served initiation \
             minted ({minted:?}), got {listed}"
        );

        // The served answer is the STORED record: the describe of that id reads
        // the recovery this race minted back.
        let read = describe(&router, &user_pool_id, &minted[0]).await;
        assert_eq!(
            read["RestoreId"],
            json!(minted[0]),
            "case {case}: expected the describe of {:?} to read that recovery back, got {read}",
            minted[0]
        );
        let reported = read["RestoreStatus"].as_str().unwrap_or("<none>");
        assert!(
            PREVIEW_STATUSES.contains(&reported),
            "case {case}: expected one of {PREVIEW_STATUSES:?}, got {read}"
        );
    }
}

/// How many pools are initiated at once in the race below.
const OVERLAPPING_POOLS: usize = 4;

/// RULE: a recovery holds the pool it recovers and no other, so initiations of
/// DIFFERENT pools that arrive at the same time are ALL served, each with a
/// recovery of its own, and each pool afterwards holds exactly that one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_initiations_of_different_pools_are_all_served() {
    let case = format!("{OVERLAPPING_POOLS} pools initiated at once");
    let (router, engine) = shared_router();
    let mut pools = Vec::new();
    for index in 0..OVERLAPPING_POOLS {
        pools.push(
            aged_pool(
                &router,
                &engine,
                &format!("pitr-parallel-{index}"),
                "PLUS",
                10 * DAY,
            )
            .await,
        );
    }
    let point = json!(unix_seconds(SystemTime::now() - HOUR));

    let mut tasks = Vec::new();
    for user_pool_id in pools {
        let router = Arc::clone(&router);
        let body = json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": point });
        tasks.push(tokio::spawn(async move {
            (
                user_pool_id,
                call(&router, "InitiatePointInTimeRecovery", &body).await,
            )
        }));
    }

    let mut minted: Vec<(String, String)> = Vec::new();
    for task in tasks {
        let (user_pool_id, (status, payload)) =
            task.await.expect("a racing initiation must not panic");
        assert_eq!(
            status, 200,
            "case {case}: nothing holds {user_pool_id}, so its initiation must be served, \
             got {status} with {payload}"
        );
        let restore_id = payload["Restoration"]["RestoreId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: {user_pool_id} was served without a recovery id, got {payload}")
            })
            .to_string();
        assert!(
            is_restore_id_shaped(&restore_id),
            "case {case}: {user_pool_id} expected a UUID-shaped RestoreId, got {restore_id:?}"
        );
        minted.push((user_pool_id, restore_id));
    }

    for (user_pool_id, restore_id) in &minted {
        let listed = ok(
            &router,
            "ListPointInTimeRecoveries",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        assert_eq!(
            listed_ids(&listed),
            vec![restore_id.clone()],
            "case {case}: expected {user_pool_id} to hold exactly the recovery its own \
             initiation minted ({restore_id:?}), got {listed}"
        );
    }

    let mut ids: Vec<&str> = minted.iter().map(|(_, id)| id.as_str()).collect();
    ids.sort_unstable();
    let served = ids.len();
    ids.dedup();
    assert_eq!(
        ids.len(),
        served,
        "case {case}: expected every pool's recovery to carry an id of its own, got {ids:?}"
    );
}

/// How many recoveries one ACCOUNT holds active at a time: "An Amazon Web
/// Services account can have up to five active recoveries at a time across all
/// of its user pools" (`InitiatePointInTimeRecovery` in this service's model).
const ACCOUNT_ACTIVE_RECOVERIES: usize = 5;

/// How many recovery previews one ACCOUNT creates in a 24-hour period: "You can
/// create up to three recovery previews of a user pool, ten recovery previews in
/// an Amazon Web Services account, and 15 recovery previews in an organization
/// in Amazon Web Services Organizations in a 24-hour period"
/// (`InitiatePointInTimeRecovery` in this service's model).
const ACCOUNT_PREVIEWS_PER_DAY: usize = 10;

/// The sentence a `LimitExceededException` carries for the recoveries the
/// account holds active.
const ACCOUNT_ACTIVE_RECOVERIES_MESSAGE: &str = "An Amazon Web Services account can have up to \
     five active recoveries at a time across all of its user pools.";

/// The sentence a `LimitExceededException` carries for the previews the account
/// created in the day.
const ACCOUNT_PREVIEWS_MESSAGE: &str = "You can create up to ten recovery previews in an Amazon \
     Web Services account in a 24-hour period.";

/// Which published limit of the ACCOUNT one row of the table below spends.
#[derive(Clone, Copy, Debug)]
enum AccountLimit {
    /// The recoveries the account holds ACTIVE at one time.
    ActiveRecoveries,
    /// The recovery previews the account CREATED in the day, which a discarded
    /// recovery still counts towards.
    DailyPreviews,
}

/// One row of the account-scope table: the limit it spends and the sentence the
/// initiation past it earns.
struct AccountLimitCase {
    case: &'static str,
    limit: AccountLimit,
    message: &'static str,
}

/// RULE: each published limit on point-in-time recovery is counted over the
/// SCOPE it is published for, so a limit stated for the account is counted
/// across all of its user pools: an initiation of a pool that holds nothing up
/// of its own is refused with that limit's modelled error once the account holds
/// as many active recoveries, or has created as many previews in the day, as it
/// may — and the same pool is served again as soon as the account's standing is
/// back under the limit, because the count is read off the stored recoveries
/// rather than latched.
///
/// The rows differ along which of the account's limits is spent, and each one is
/// spent across as many pools as the pool's OWN limits admit, so what the
/// request under test runs into is the account's limit and not a pool's. Every
/// initiation inside the limit is required to be served.
#[tokio::test]
async fn an_accounts_published_limits_are_counted_across_all_of_its_pools() {
    let rows = [
        AccountLimitCase {
            case: "the recoveries the account holds active",
            limit: AccountLimit::ActiveRecoveries,
            message: ACCOUNT_ACTIVE_RECOVERIES_MESSAGE,
        },
        AccountLimitCase {
            case: "the recovery previews the account created in the day",
            limit: AccountLimit::DailyPreviews,
            message: ACCOUNT_PREVIEWS_MESSAGE,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let AccountLimitCase {
            case,
            limit,
            message,
        } = row;
        // One emulator per row, so the account each row spends starts holding
        // nothing at all.
        let (router, engine) = router_and_engine();
        let point = json!(unix_seconds(SystemTime::now() - HOUR));
        let wanted = match limit {
            AccountLimit::ActiveRecoveries => ACCOUNT_ACTIVE_RECOVERIES,
            AccountLimit::DailyPreviews => ACCOUNT_PREVIEWS_PER_DAY,
        };
        let per_pool = match limit {
            // "A user pool can have only one active recovery at a time", so the
            // account's active recoveries are held one per pool.
            AccountLimit::ActiveRecoveries => 1,
            // A pool's own day of previews admits three, and a discarded
            // recovery holds its pool no longer, so one pool spends three of the
            // account's previews and holds none of them active.
            AccountLimit::DailyPreviews => PREVIEWS_PER_DAY,
        };

        let mut held: Vec<(String, String)> = Vec::new();
        let mut spent = 0usize;
        'spend: for pool_index in 0..wanted.div_ceil(per_pool) {
            let user_pool_id = aged_pool(
                &router,
                &engine,
                &format!("pitr-account-{index}-{pool_index}"),
                "PLUS",
                10 * DAY,
            )
            .await;
            for _ in 0..per_pool {
                if spent == wanted {
                    break 'spend;
                }
                let served = ok(
                    &router,
                    "InitiatePointInTimeRecovery",
                    &json!({ "UserPoolId": &user_pool_id, "RestoreTimestamp": point }),
                )
                .await;
                let restore_id = served["Restoration"]["RestoreId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: initiation {spent} is inside the limit, so it carries \
                             the recovery it minted: {served}"
                        )
                    })
                    .to_string();
                spent += 1;
                if matches!(limit, AccountLimit::DailyPreviews) {
                    ok(
                        &router,
                        "CancelPointInTimeRecovery",
                        &json!({ "UserPoolId": &user_pool_id, "RestoreId": restore_id }),
                    )
                    .await;
                } else {
                    held.push((user_pool_id.clone(), restore_id));
                }
            }
        }
        assert_eq!(
            spent, wanted,
            "case {case:?}: expected the account to reach its limit of {wanted}, got {spent}"
        );

        // A pool of its own: on a plan that includes the feature, holding no
        // recovery and having created no preview, so the only thing in the way
        // of its initiation is the limit the account has reached.
        let fresh = aged_pool(
            &router,
            &engine,
            &format!("pitr-account-{index}-fresh"),
            "PLUS",
            10 * DAY,
        )
        .await;
        let initiation = json!({ "UserPoolId": &fresh, "RestoreTimestamp": point });
        let (status, payload) = call(&router, "InitiatePointInTimeRecovery", &initiation).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            "LimitExceededException",
            "case {case:?}: expected LimitExceededException, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            *message,
            "case {case:?}: expected the message {message:?}, got {payload}"
        );
        let listed = ok(
            &router,
            "ListPointInTimeRecoveries",
            &json!({ "UserPoolId": &fresh }),
        )
        .await;
        assert!(
            listed_ids(&listed).is_empty(),
            "case {case:?}: a refused initiation leaves no recovery behind, got {listed}"
        );

        // The account's STANDING is what the limit is counted against, not a
        // latch: discarding one of the recoveries it holds active puts it back
        // under that limit, and the very same request is then served. A day of
        // previews is not given back the same way — a discarded recovery still
        // counts towards it — so only the row that spends active recoveries
        // holds any.
        if let Some((user_pool_id, restore_id)) = held.first() {
            ok(
                &router,
                "CancelPointInTimeRecovery",
                &json!({ "UserPoolId": user_pool_id, "RestoreId": restore_id }),
            )
            .await;
            let served = ok(&router, "InitiatePointInTimeRecovery", &initiation).await;
            let restore_id = served["Restoration"]["RestoreId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the account is under its limit again, so the initiation \
                         carries the recovery it minted: {served}"
                    )
                });
            assert!(
                is_restore_id_shaped(restore_id),
                "case {case:?}: expected a UUID-shaped RestoreId, got {restore_id:?}"
            );
            let read = describe(&router, &fresh, restore_id).await;
            assert_eq!(
                read["RestoreId"],
                json!(restore_id),
                "case {case:?}: the served initiation stored the recovery it answered, got {read}"
            );
        }
    }
}

/// The sentence an `InvalidParameterException` carries for a recovery point that
/// lies outside the window a recovery point may lie in, which is the member's own
/// documented requirement
/// (`smithy_query(query="doc",shape="InitiatePointInTimeRecoveryRequest",member="RestoreTimestamp")`).
const OUTSIDE_THE_RECOVERY_PERIOD: &str =
    "The recovery point must be at least 15 minutes in the past and within the recovery period \
     of your user pool feature plan: up to 1 day in the past with the Essentials feature plan, \
     or up to 14 days in the past with the Plus feature plan.";

/// One row of the recovery-point VALUE table: the wire value `RestoreTimestamp`
/// carries, and whether the pool's stored state admits it.
#[derive(Debug)]
struct PointValueCase {
    /// What this row asserts.
    case: &'static str,
    /// The value the member carries, exactly as it travels on the wire.
    point: Value,
    /// Whether the recovery is minted, rather than the request being refused
    /// with the window's modelled error.
    served: bool,
}

/// RULE: an `InitiatePointInTimeRecovery` request is ANSWERED inside the request
/// whatever value its `RestoreTimestamp` carries — every value the modelled
/// timestamp admits is decided against the published window and answered either
/// with the recovery the call minted or with the window's modelled refusal — so
/// no value of that member leaves the call without a response or the pool with a
/// recovery it did not answer.
///
/// `DateType` is a Smithy timestamp, which this `awsJson1_1` endpoint carries as
/// epoch seconds with an optional fraction
/// (`smithy_query(query="shape",shape="DateType")`), so the rows differ along
/// what such a number can be: the extremes of its signed 64-bit seconds, which
/// name instants no host clock represents, the epoch itself and a second before
/// it, a point in the future, the instant of the call, and a point inside the
/// window carried with a fraction of a second.
#[tokio::test]
async fn every_recovery_point_value_is_answered_against_the_published_window() {
    let now = SystemTime::now();
    let rows = [
        PointValueCase {
            case: "the largest instant the member's signed 64-bit seconds can name",
            point: json!(i64::MAX),
            served: false,
        },
        PointValueCase {
            case: "the smallest instant the member's signed 64-bit seconds can name",
            point: json!(i64::MIN),
            served: false,
        },
        PointValueCase {
            case: "the epoch itself, long before the pool and its plan's period",
            point: json!(0),
            served: false,
        },
        PointValueCase {
            case: "a second before the epoch",
            point: json!(-1),
            served: false,
        },
        PointValueCase {
            case: "a point a day in the future",
            point: json!(unix_seconds(now + DAY)),
            served: false,
        },
        PointValueCase {
            case: "the instant of the call, short of the published 15-minute floor",
            point: json!(unix_seconds(now)),
            served: false,
        },
        PointValueCase {
            case: "a point an hour back carrying a fraction of a second",
            point: json!(unix_seconds(now - HOUR) as f64 + 0.5),
            served: true,
        },
    ];

    let (router, engine) = router_and_engine();
    for (index, row) in rows.iter().enumerate() {
        let PointValueCase {
            case,
            point,
            served,
        } = row;
        // One pool per row, on the plan with the widest recovery period and well
        // older than every point the table names, so what each row runs into is
        // the VALUE it carries and nothing the pool holds.
        let user_pool_id = aged_pool(
            &router,
            &engine,
            &format!("pitr-point-value-{index}"),
            "PLUS",
            30 * DAY,
        )
        .await;
        let (status, payload) = call(
            &router,
            "InitiatePointInTimeRecovery",
            &json!({ "UserPoolId": &user_pool_id, "RestoreTimestamp": point }),
        )
        .await;

        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {payload}"
            );
            let restore_id = payload["Restoration"]["RestoreId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a served initiation answers a recovery id: {payload}")
                });
            assert!(
                is_restore_id_shaped(restore_id),
                "case {case:?}: expected a UUID-shaped RestoreId, got {restore_id:?}"
            );
            // The answer is the STORED record: the describe of that id reads the
            // recovery this call minted, with the recovery point it named.
            let read = describe(&router, &user_pool_id, restore_id).await;
            assert_eq!(
                read["RestoreTimestamp"],
                payload["Restoration"]["RestoreTimestamp"],
                "case {case:?}: the stored recovery is the one the call answered, got {read}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {payload}"
            );
            assert_eq!(
                error_message(&payload),
                OUTSIDE_THE_RECOVERY_PERIOD,
                "case {case:?}: expected the message {OUTSIDE_THE_RECOVERY_PERIOD:?}, \
                 got {payload}"
            );
            assert!(
                payload.get("Restoration").is_none(),
                "case {case:?}: a refusal answers no recovery at all, got {payload}"
            );
        }

        let listed = ok(
            &router,
            "ListPointInTimeRecoveries",
            &json!({ "UserPoolId": &user_pool_id }),
        )
        .await;
        assert_eq!(
            listed_ids(&listed).len(),
            usize::from(*served),
            "case {case:?}: expected the pool to hold {} recoveries, got {listed}",
            usize::from(*served)
        );
    }
}

/// The `RestoreId` of every recovery a listing reports, in the order the
/// listing reports them.
fn listed_ids(listed: &Value) -> Vec<String> {
    listed["Restorations"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row["RestoreId"]
                        .as_str()
                        .unwrap_or("<no RestoreId>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Initiate a recovery of `user_pool_id` to `point` and answer its `RestoreId`,
/// once the clock has made its preview due.
async fn initiated_and_generated(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    point: SystemTime,
) -> String {
    let restore_id = initiated(router, user_pool_id, point).await;
    poll_until_status(router, case, user_pool_id, &restore_id, "PREVIEW_GENERATED").await;
    restore_id
}

/// Initiate a recovery of `user_pool_id` to `point` and answer its `RestoreId`.
async fn initiated(router: &MultiServiceRouter, user_pool_id: &str, point: SystemTime) -> String {
    let served = ok(
        router,
        "InitiatePointInTimeRecovery",
        &json!({ "UserPoolId": user_pool_id, "RestoreTimestamp": unix_seconds(point) }),
    )
    .await;
    served["Restoration"]["RestoreId"]
        .as_str()
        .unwrap_or_else(|| panic!("an initiation answers a recovery id: {served}"))
        .to_string()
}

/// One row of the listing table: the recovery the pool holds, which initiation
/// minted it and the status its own lifecycle leaves it in.
#[derive(Debug)]
struct ListedCase {
    /// What this row asserts.
    case: &'static str,
    /// The recovery's own id, as its initiation answered it.
    restore_id: String,
    /// The statuses the row's recovery may report: one for a recovery whose
    /// lifecycle is over, and the two of a standing preview, whose generation is
    /// a span the clock owes.
    statuses: Vec<&'static str>,
}

/// RULE: a listing of a pool's point-in-time recoveries reports EVERY recovery
/// the pool holds, most recent first — "the response lists the most recent
/// recoveries first" (`ListPointInTimeRecoveries`) — each carrying its own
/// `RestoreId`, the status its own stored instants owe, and the
/// `TriggerTimestamp` that closes the period of changes it reverts: "the recovery
/// reverts changes to user data that occurred between `RestoreTimestamp` and
/// `TriggerTimestamp`" (`RestorationType.TriggerTimestamp`), so a summary without
/// it names one end of that window and not the other.
///
/// The rows span the lifecycle a listed recovery can be in — discarded, applied
/// and run, and a preview still standing — and the listing is read twice: whole,
/// and a page at a time, because the order a page is cut out of is the order this
/// listing reports.
#[tokio::test]
async fn a_listing_reports_every_recovery_most_recent_first_with_its_own_status() {
    let case = "a pool holding a discarded, an applied and a standing recovery";
    let (router, engine) = router_and_engine();
    let user_pool_id = aged_pool(&router, &engine, "pitr-listing", "ESSENTIALS", 10 * DAY).await;
    let point = SystemTime::now() - HOUR;

    // Three recoveries, initiated one after another, so the order the listing
    // owes is the reverse of the order they were minted in. A pool holds one
    // ACTIVE recovery at a time, so each is taken out of that state before the
    // next is initiated.
    let discarded = initiated_and_generated(&router, case, &user_pool_id, point).await;
    ok(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": &user_pool_id, "RestoreId": &discarded }),
    )
    .await;
    let applied = initiated_and_generated(&router, case, &user_pool_id, point).await;
    ok(
        &router,
        "StartPointInTimeRecovery",
        &json!({ "UserPoolId": &user_pool_id, "RestoreId": &applied }),
    )
    .await;
    poll_until_status(&router, case, &user_pool_id, &applied, "RESTORE_COMPLETED").await;
    let standing = initiated(&router, &user_pool_id, point).await;

    let rows = [
        ListedCase {
            case: "the recovery initiated last, whose preview is still standing",
            restore_id: standing.clone(),
            statuses: PREVIEW_STATUSES.to_vec(),
        },
        ListedCase {
            case: "the recovery that was applied, which has run",
            restore_id: applied.clone(),
            statuses: vec!["RESTORE_COMPLETED"],
        },
        ListedCase {
            case: "the recovery initiated first, which was discarded",
            restore_id: discarded.clone(),
            statuses: vec!["PREVIEW_CANCELLED"],
        },
    ];

    let listed = ok(
        &router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;
    let summaries = listed["Restorations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a listing carries its collection: {listed}"));
    assert_eq!(
        summaries.len(),
        rows.len(),
        "case {case:?}: expected {} recoveries, got {listed}",
        rows.len()
    );

    for (position, row) in rows.iter().enumerate() {
        let ListedCase {
            case,
            restore_id,
            statuses,
        } = row;
        let summary = &summaries[position];
        assert_eq!(
            summary["RestoreId"].as_str(),
            Some(restore_id.as_str()),
            "case {case:?}: expected it in position {position}, got {listed}"
        );
        let reported = summary["RestoreStatus"].as_str().unwrap_or("<none>");
        assert!(
            statuses.contains(&reported),
            "case {case:?}: expected one of {statuses:?}, got {reported} in {summary}"
        );
        // The window the recovery reverts, both ends of it: the point it restores
        // to, and the end of the period of changes it reverts, which is shortly
        // after the initiation and therefore never before that point.
        let trigger = summary["TriggerTimestamp"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a listed recovery carries its TriggerTimestamp: {summary}")
        });
        let restore_timestamp = summary["RestoreTimestamp"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a listed recovery carries its recovery point: {summary}")
        });
        assert!(
            trigger >= restore_timestamp,
            "case {case:?}: the period a recovery reverts ends at or after the point it \
             restores to, got {summary}"
        );
        // The summary and the detailed read are one record: the listing reports
        // the same window the describe of that recovery reports.
        let read = describe(&router, &user_pool_id, restore_id).await;
        assert_eq!(
            summary["TriggerTimestamp"], read["TriggerTimestamp"],
            "case {case:?}: the listing and the describe report one window, got {read}"
        );
    }

    // A page is cut out of that same order: the first page carries the newest
    // recoveries and the token leads to the rest.
    let first_page = ok(
        &router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": &user_pool_id, "MaxResults": 2 }),
    )
    .await;
    assert_eq!(
        listed_ids(&first_page),
        vec![standing.clone(), applied.clone()],
        "case {case:?}: a page is cut out of the order the listing reports, got {first_page}"
    );
    let next_token = first_page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a cut listing carries its token: {first_page}"))
        .to_string();
    let second_page = ok(
        &router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": &user_pool_id, "MaxResults": 2, "NextToken": next_token }),
    )
    .await;
    assert_eq!(
        listed_ids(&second_page),
        vec![discarded],
        "case {case:?}: the token leads to the rest of that same order, got {second_page}"
    );
}

/// One row of the write-pause table: a call of this API, and whether a pool with
/// an outstanding recovery serves it.
struct PausedCase {
    /// What this row asserts.
    case: &'static str,
    /// The operation the row calls.
    operation: &'static str,
    /// Its request body, which names the paused pool.
    body: Value,
    /// Whether the pool serves the call while a recovery of it is outstanding:
    /// "sign-in and read operations continue to work"
    /// (`StartPointInTimeRecovery`), while a write of the pool's resources is
    /// withheld.
    served_while_paused: bool,
}

/// RULE: while a user pool holds a recovery whose status pauses writes —
/// `PREVIEW_GENERATING` and `PREVIEW_GENERATED` ("write operations in the user
/// pool are paused", `RestorationType.RestoreStatus`) and `RESTORING` ("write
/// operations in the user pool remain paused until the recovery is complete",
/// `StartPointInTimeRecovery`) — every call that CHANGES that pool's resources is
/// refused with HTTP 400 `ValidationException` and one fixed sentence, while
/// reads continue to be served; and once the recovery is over the pool accepts
/// those same writes again, because a cancel means "Amazon Cognito resumed write
/// operations and didn't change your user pool data"
/// (`RestoreStatusType.PREVIEW_CANCELLED`).
///
/// The rows span what the rule generalises over: WHICH resource of the pool a
/// call writes (a new profile, a new group, a change to a stored profile, a
/// change to one profile's group membership) and whether the call writes at all
/// (the profile read, the user listing and the recovery's own reads).
#[tokio::test]
async fn an_outstanding_recovery_withholds_a_pools_writes_and_resumes_them_when_it_is_over() {
    let case = "a pool whose recovery preview is outstanding";
    let (router, engine) = router_and_engine();
    let user_pool_id = aged_pool(&router, &engine, "pitr-pause", "ESSENTIALS", 10 * DAY).await;
    let point = SystemTime::now() - HOUR;

    // What the pool holds BEFORE the recovery is initiated: a profile and a group
    // that existed at the recovery point, which the rows below write to.
    ok(
        &router,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": "alice" }),
    )
    .await;
    ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": &user_pool_id, "GroupName": "established" }),
    )
    .await;
    age_user(&engine, &user_pool_id, "alice", 3 * HOUR);

    let rows = vec![
        PausedCase {
            case: "a create of a profile the pool does not hold",
            operation: "AdminCreateUser",
            body: json!({ "UserPoolId": &user_pool_id, "Username": "carol" }),
            served_while_paused: false,
        },
        PausedCase {
            case: "a create of a group",
            operation: "CreateGroup",
            body: json!({ "UserPoolId": &user_pool_id, "GroupName": "newcomers" }),
            served_while_paused: false,
        },
        PausedCase {
            case: "a change to a profile the pool already holds",
            operation: "AdminDisableUser",
            body: json!({ "UserPoolId": &user_pool_id, "Username": "alice" }),
            served_while_paused: false,
        },
        PausedCase {
            case: "a change to one profile's group membership",
            operation: "AdminAddUserToGroup",
            body: json!({
                "UserPoolId": &user_pool_id,
                "Username": "alice",
                "GroupName": "established",
            }),
            served_while_paused: false,
        },
        PausedCase {
            case: "a read of one profile",
            operation: "AdminGetUser",
            body: json!({ "UserPoolId": &user_pool_id, "Username": "alice" }),
            served_while_paused: true,
        },
        PausedCase {
            case: "a read of the pool's profiles",
            operation: "ListUsers",
            body: json!({ "UserPoolId": &user_pool_id }),
            served_while_paused: true,
        },
        PausedCase {
            case: "a read of the pool's recoveries",
            operation: "ListPointInTimeRecoveries",
            body: json!({ "UserPoolId": &user_pool_id }),
            served_while_paused: true,
        },
    ];

    let restore_id = initiated(&router, &user_pool_id, point).await;
    for row in &rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        if row.served_while_paused {
            assert_eq!(
                status, 200,
                "case {:?}: a read is served while the pool is paused, got {status} with \
                 {payload}",
                row.case
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with {payload}",
            row.case
        );
        assert_eq!(
            error_code(&payload),
            "ValidationException",
            "case {:?}: expected ValidationException, got {payload}",
            row.case
        );
        assert_eq!(
            error_message(&payload),
            WRITES_PAUSED,
            "case {:?}: expected the message {WRITES_PAUSED:?}, got {payload}",
            row.case
        );
    }
    // Nothing a refused write asked for was stored: the profile it would have
    // created is not there, and the one it would have changed is untouched.
    let (status, payload) = call(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": "carol" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a refused create stored no profile, got {payload}"
    );
    let alice = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": "alice" }),
    )
    .await;
    assert_eq!(
        alice["Enabled"],
        json!(true),
        "case {case:?}: a refused change left the stored profile as it was, got {alice}"
    );

    // The cancel is served while the pause is on — it is what lifts it — and the
    // pool accepts the very same writes afterwards.
    ok(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": &user_pool_id, "RestoreId": &restore_id }),
    )
    .await;
    for row in rows.iter().filter(|row| !row.served_while_paused) {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, 200,
            "case {:?}: a discarded recovery resumes the pool's writes, got {status} with \
             {payload}",
            row.case
        );
    }
    // The write that was refused while the pause was on is a real write now: the
    // profile it creates reads back.
    let created = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": "carol" }),
    )
    .await;
    assert_eq!(
        created["Username"].as_str(),
        Some("carol"),
        "case {case:?}: the resumed create stored the profile, got {created}"
    );
}

/// The one fixed sentence a write of a paused pool is refused with.
const WRITES_PAUSED: &str =
    "Cannot modify user pool resources while point-in-time recovery is in progress.";

/// One row of the recovery-refusal table: a call this API refuses, with the error
/// class and the whole sentence it refuses with.
struct RefusalCase {
    /// What this row asserts.
    case: &'static str,
    /// The operation the row calls.
    operation: &'static str,
    /// Its request body.
    body: Value,
    /// The wire error code the refusal carries.
    code: &'static str,
    /// The whole message it carries.
    message: String,
}

/// RULE: each refusal of this family states the CAUSE a caller has to act on, in
/// the words this API states it: a recovery that is not in the status a start
/// applies from is refused with that status named, and a pool whose feature plan
/// excludes point-in-time recovery is refused for its PLAN — before any
/// `RestoreId` is resolved, since such a pool can hold no recovery at all, so the
/// caller is told about the plan rather than about an id that could never have
/// resolved.
///
/// The rows span the statuses a start is refused from (a discarded recovery and
/// one that has already run) and the operations of the family a tier-excluded
/// pool refuses (the start, the describe and the cancel, each of which models
/// both that refusal and the absent recovery).
#[tokio::test]
async fn a_refusal_of_this_family_states_the_cause_the_caller_has_to_act_on() {
    let (router, engine) = router_and_engine();
    let served = aged_pool(&router, &engine, "pitr-refusals", "ESSENTIALS", 10 * DAY).await;
    let lite = aged_pool(&router, &engine, "pitr-refusals-lite", "LITE", 10 * DAY).await;
    let point = SystemTime::now() - HOUR;
    let case = "a recovery taken out of the status a start applies from";

    // A discarded recovery and one that has run: the two statuses a start is
    // refused from here.
    let discarded = initiated_and_generated(&router, case, &served, point).await;
    ok(
        &router,
        "CancelPointInTimeRecovery",
        &json!({ "UserPoolId": &served, "RestoreId": &discarded }),
    )
    .await;
    let applied = initiated_and_generated(&router, case, &served, point).await;
    ok(
        &router,
        "StartPointInTimeRecovery",
        &json!({ "UserPoolId": &served, "RestoreId": &applied }),
    )
    .await;
    poll_until_status(&router, case, &served, &applied, "RESTORE_COMPLETED").await;

    // A well-formed `RestoreId` of a recovery nothing initiated, which the
    // tier-excluded pool could not hold under any id.
    let unknown_id = "00000000-0000-4000-8000-00000000beef";
    let tier_refusal = format!(
        "The following feature is not available for the LITE pricing tier configured: {}",
        state::POINT_IN_TIME_RECOVERY_FEATURE
    );
    let rows = vec![
        RefusalCase {
            case: "a start of a recovery that was discarded",
            operation: "StartPointInTimeRecovery",
            body: json!({ "UserPoolId": &served, "RestoreId": &discarded }),
            code: "InvalidParameterException",
            message: "Restore order must be in PREVIEW_GENERATED status to start recovery. \
                      Current: PREVIEW_CANCELLED"
                .to_string(),
        },
        RefusalCase {
            case: "a start of a recovery that has already run",
            operation: "StartPointInTimeRecovery",
            body: json!({ "UserPoolId": &served, "RestoreId": &applied }),
            code: "InvalidParameterException",
            message: "Restore order must be in PREVIEW_GENERATED status to start recovery. \
                      Current: RESTORE_COMPLETED"
                .to_string(),
        },
        RefusalCase {
            case: "a start against a pool whose plan excludes the feature",
            operation: "StartPointInTimeRecovery",
            body: json!({ "UserPoolId": &lite, "RestoreId": unknown_id }),
            code: "FeatureUnavailableInTierException",
            message: tier_refusal.clone(),
        },
        RefusalCase {
            case: "a describe against a pool whose plan excludes the feature",
            operation: "DescribePointInTimeRecovery",
            body: json!({ "UserPoolId": &lite, "RestoreId": unknown_id }),
            code: "FeatureUnavailableInTierException",
            message: tier_refusal.clone(),
        },
        RefusalCase {
            case: "a cancel against a pool whose plan excludes the feature",
            operation: "CancelPointInTimeRecovery",
            body: json!({ "UserPoolId": &lite, "RestoreId": unknown_id }),
            code: "FeatureUnavailableInTierException",
            message: tier_refusal.clone(),
        },
    ];

    for row in &rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with {payload}",
            row.case
        );
        assert_eq!(
            error_code(&payload),
            row.code,
            "case {:?}: expected {}, got {payload}",
            row.case,
            row.code
        );
        assert_eq!(
            error_message(&payload),
            row.message,
            "case {:?}: expected the message {:?}, got {payload}",
            row.case,
            row.message
        );
    }
}
