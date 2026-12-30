// SPDX-License-Identifier: CC0-1.0

//! A write this service is handed either STORES its resource and answers it, or is
//! refused and stores nothing — never neither — over the wire, driven exactly as an
//! SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test, over two writes of a user pool:
//!
//! * `InitiatePointInTimeRecovery` is an ordinary synchronous AWS JSON 1.1 call, so
//!   every request it is handed is ANSWERED inside that request with exactly one
//!   outcome computed from the addressed pool's stored state — HTTP 200 carrying the
//!   `Restoration` the call stored, or the modelled refusal for the cause the request
//!   ran into — and only the served request leaves a recovery behind: a listing of a
//!   pool whose every initiation was refused reports none.
//! * A `CreateUserPoolClient` whose `ClientName` the member's own declared
//!   constraints refuse — the character class its published expression states, or
//!   either bound of its declared length — is answered as invalid input and stores no
//!   app client, so `ListUserPoolClients` afterwards reports exactly the clients the
//!   ACCEPTED creates made — in the ascending `ClientId` order that listing states,
//!   with an accepted client in first place — however many refused creates came
//!   before them.
//!
//! The rows of each table differ along the cause rather than along the shape of one
//! recorded request: the plan the pool is on, where the recovery point falls relative
//! to each published bound, a pool nothing created, a value the member's expression
//! does not admit and a value past each of its length bounds. Every answer is read
//! back through a reader of the same state, so no row trusts a write's own answer.
//!
//! Nothing here waits for a span of time, and no assertion reads anything off how
//! fast the host ran: the statuses the clock owes a recovery are not what this suite
//! is about, so each row admits either side of the span the preview is generated
//! over.
//!
//! Each assertion names its case and reports the value it saw.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

use super::log_delivery_configuration::{call, error_code, error_message, ok};

/// One day, the unit the pool ages below are stated in.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// One hour.
const HOUR: Duration = Duration::from_secs(60 * 60);

/// The error class this service answers a request its modelled constraints refuse.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The error class a request addressing a pool the account does not hold earns.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error class a pool whose feature plan excludes point-in-time recovery earns.
const FEATURE_UNAVAILABLE: &str = "FeatureUnavailableInTierException";

/// The status this `awsJson1_1` endpoint carries every modelled client refusal with,
/// which is what the sibling suites of this crate assert too.
const REFUSED: u16 = 400;

/// The statuses a recovery whose preview is still standing may report: generating the
/// preview is a span the CLOCK owes, so a response served either side of it is
/// correct and no row reads one of them off how fast the host ran.
const PREVIEW_STATUSES: [&str; 2] = ["PREVIEW_GENERATING", "PREVIEW_GENERATED"];

/// The expression a clause about a pool's ID quotes: `UserPoolIdType`'s declared text
/// without the whole-value anchors
/// (`smithy_query(query="shape",shape="UserPoolIdType")`).
const POOL_ID_PATTERN: &str = r"[\w-]+_[0-9a-zA-Z]+";

/// The expression a clause about an app client's NAME quotes: the word, whitespace
/// and punctuation characters `ClientNameType` declares
/// (`smithy_query(query="shape",shape="ClientNameType")`) and the parentheses Amazon
/// Cognito's recorded refusal of that member publishes beside them.
const CLIENT_NAME_PATTERN: &str = r"[\w\s+=,.@()-]+";

/// The longest `ClientName` the member's declared length admits
/// (`ClientNameType` is `@length` 1..128).
const CLIENT_NAME_MAX: usize = 128;

/// One emulator with just this service mounted, beside the engine its state lives in.
///
/// The engine handle is kept because a recovery point "must be at least 15 minutes in
/// the past" and "can't be earlier than the creation time of the user pool"
/// (`InitiatePointInTimeRecovery`): rewinding the STORED creation instant of a pool is
/// the only way a test reaches an admissible recovery point at all.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// A pool on `tier` whose stored creation instant is `age` in the past, and its minted
/// id.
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
        .unwrap_or_else(|| panic!("case {name:?}: a created pool carries its id: {created}"))
        .to_string();
    let store = state::service_state(&**engine).expect("this service's state");
    let mut guard = store.lock();
    let pool = guard
        .pool_mut(&user_pool_id)
        .unwrap_or_else(|| panic!("case {name:?}: the pool the create stored"));
    pool.creation_date = SystemTime::now() - age;
    drop(guard);
    user_pool_id
}

/// `at` as whole seconds since the epoch, the form an AWS JSON timestamp travels in
/// ("Amazon Cognito returns this timestamp in UNIX epoch time format").
fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or_default()
}

/// The envelope the framework states one broken constraint in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The envelope the framework states SEVERAL broken constraints in: the count it
/// announces and the clauses joined the way it joins them, in the order this endpoint
/// states them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The clause a refused member whose value is quoted earns.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half of a length MAXIMUM clause.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The requirement half of a length MINIMUM clause.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The `RestoreId` of every recovery `ListPointInTimeRecoveries` reports for
/// `user_pool_id`.
async fn listed_recoveries(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
) -> Vec<String> {
    let listed = ok(
        router,
        "ListPointInTimeRecoveries",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    listed["Restorations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing answers a collection: {listed}"))
        .iter()
        .map(|restoration| {
            restoration["RestoreId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a listed recovery carries its id: {restoration}")
                })
                .to_string()
        })
        .collect()
}

/// The one answer a row's state earns, stated as a choice so no row can name an error
/// class without the sentence it carries.
enum Answer {
    /// HTTP 200 carrying the `Restoration` the call stored.
    Recovery,
    /// One modelled refusal: the error class, and the whole sentence it carries.
    Refusal {
        code: &'static str,
        message: String,
    },
}

/// One row of the answered-initiation table: the request, and the one answer the state
/// it addresses earns.
struct InitiationRow {
    case: &'static str,
    body: Value,
    answer: Answer,
}

/// RULE: every `InitiatePointInTimeRecovery` request is answered inside the request
/// with exactly one outcome computed from the addressed pool's stored state, and only
/// a SERVED one leaves a recovery behind.
///
/// The rows differ along the cause: a request everything admits, a plan that excludes
/// the feature, a recovery point short of the published floor, one past the plan's
/// recovery period, one before the pool existed, a pool nothing created, a pool id the
/// member's expression does not admit, and a request carrying no recovery point at
/// all.
#[tokio::test]
async fn every_initiation_is_answered_and_only_a_served_one_stores_a_recovery() {
    let (router, engine) = router_and_engine();
    // One pool per row, so a row's own answer is the only thing its state reflects.
    let served = aged_pool(&router, &engine, "pitr-served", "ESSENTIALS", 2 * DAY).await;
    let lite = aged_pool(&router, &engine, "pitr-lite", "LITE", 2 * DAY).await;
    let window = aged_pool(&router, &engine, "pitr-window", "ESSENTIALS", 2 * DAY).await;
    let plus = aged_pool(&router, &engine, "pitr-plus", "PLUS", DAY).await;
    let absent_pool = "us-east-1_000nopool";
    let malformed_pool = "nounderscore";
    let now = SystemTime::now();

    let rows = vec![
        InitiationRow {
            case: "a recovery point the pool's plan and age both admit",
            body: json!({
                "UserPoolId": &served,
                "RestoreTimestamp": unix_seconds(now - HOUR),
            }),
            answer: Answer::Recovery,
        },
        InitiationRow {
            case: "a pool on the plan that excludes the feature",
            body: json!({
                "UserPoolId": &lite,
                "RestoreTimestamp": unix_seconds(now - HOUR),
            }),
            answer: Answer::Refusal {
                code: FEATURE_UNAVAILABLE,
                message: "The following feature is not available for the LITE pricing tier \
                          configured: Point-In-Time Recovery"
                    .to_string(),
            },
        },
        InitiationRow {
            case: "a recovery point short of the published 15-minute floor",
            body: json!({
                "UserPoolId": &window,
                "RestoreTimestamp": unix_seconds(now - Duration::from_secs(5 * 60)),
            }),
            answer: Answer::Refusal {
                code: INVALID_PARAMETER,
                message: OUTSIDE_THE_RECOVERY_PERIOD.to_string(),
            },
        },
        InitiationRow {
            // A point the Plus plan recovers to and the Essentials plan does not:
            // the obstacle is the pool's PLAN, which is the class the model gives a
            // feature a pool's current plan does not include.
            case: "a recovery point past the Essentials plan's one-day recovery period",
            body: json!({
                "UserPoolId": &window,
                "RestoreTimestamp": unix_seconds(now - (DAY + HOUR)),
            }),
            answer: Answer::Refusal {
                code: FEATURE_UNAVAILABLE,
                message: NEEDS_THE_PLUS_PLAN.to_string(),
            },
        },
        InitiationRow {
            case: "a recovery point inside the Plus plan's period but before the pool itself",
            body: json!({
                "UserPoolId": &plus,
                "RestoreTimestamp": unix_seconds(now - 5 * DAY),
            }),
            answer: Answer::Refusal {
                code: INVALID_PARAMETER,
                message: BEFORE_THE_POOL.to_string(),
            },
        },
        InitiationRow {
            case: "a well-formed id of a pool the account does not hold",
            body: json!({
                "UserPoolId": absent_pool,
                "RestoreTimestamp": unix_seconds(now - HOUR),
            }),
            answer: Answer::Refusal {
                code: RESOURCE_NOT_FOUND,
                message: format!("User pool {absent_pool} does not exist."),
            },
        },
        InitiationRow {
            case: "a pool id the member's own expression does not admit",
            body: json!({
                "UserPoolId": malformed_pool,
                "RestoreTimestamp": unix_seconds(now - HOUR),
            }),
            answer: Answer::Refusal {
                code: INVALID_PARAMETER,
                message: one_validation_error(&clause(
                    malformed_pool,
                    "userPoolId",
                    &must_match(POOL_ID_PATTERN),
                )),
            },
        },
        InitiationRow {
            case: "a request carrying no recovery point at all",
            body: json!({ "UserPoolId": &window }),
            answer: Answer::Refusal {
                code: INVALID_PARAMETER,
                message: one_validation_error(
                    "Value null at 'restoreTimestamp' failed to satisfy constraint: Member must \
                     not be null",
                ),
            },
        },
    ];

    let mut served_ids = Vec::new();
    for row in rows {
        let (status, payload) = call(&router, "InitiatePointInTimeRecovery", &row.body).await;
        match row.answer {
            Answer::Recovery => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {payload}",
                    row.case
                );
                let restoration = &payload["Restoration"];
                let restore_id = restoration["RestoreId"].as_str().unwrap_or_else(|| {
                    panic!("case {:?}: the answer carries a recovery id: {payload}", row.case)
                });
                let reported = restoration["RestoreStatus"].as_str().unwrap_or_default();
                assert!(
                    PREVIEW_STATUSES.contains(&reported),
                    "case {:?}: expected one of {PREVIEW_STATUSES:?}, got {reported:?} in \
                     {payload}",
                    row.case
                );
                // The recovery the call answered is a RESOURCE of the pool: the read
                // of one recovery reports the same record.
                let read = ok(
                    &router,
                    "DescribePointInTimeRecovery",
                    &json!({ "UserPoolId": &served, "RestoreId": restore_id }),
                )
                .await;
                assert_eq!(
                    read["Restoration"]["RestoreId"].as_str(),
                    Some(restore_id),
                    "case {:?}: the describe reports the recovery the initiation stored, got \
                     {read}",
                    row.case
                );
                assert_eq!(
                    read["Restoration"]["RestoreTimestamp"],
                    restoration["RestoreTimestamp"],
                    "case {:?}: the describe reports the recovery point the initiation stored, \
                     got {read}",
                    row.case
                );
                served_ids.push(restore_id.to_string());
            }
            Answer::Refusal { code, message } => {
                assert_eq!(
                    (status, error_code(&payload)),
                    (REFUSED, code),
                    "case {:?}: expected a {REFUSED} {code}, got {status} with {payload}",
                    row.case
                );
                assert_eq!(
                    error_message(&payload),
                    message,
                    "case {:?}: expected {message:?}, got {:?}",
                    row.case,
                    error_message(&payload)
                );
            }
        }
    }

    // Only the served request stored a recovery: the pool it addressed holds exactly
    // that one, and the pools whose every initiation was refused hold none.
    assert_eq!(
        listed_recoveries(&router, "the served pool", &served).await,
        served_ids,
        "the served pool holds exactly the recovery its initiation answered"
    );
    for (case, user_pool_id) in [
        ("the pool whose plan excludes the feature", &lite),
        ("the pool whose recovery points were all refused", &window),
        ("the pool whose recovery point predated it", &plus),
    ] {
        let listed = listed_recoveries(&router, case, user_pool_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused initiation stores no recovery, got {listed:?}"
        );
    }
}

/// The sentence an `InvalidParameterException` carries for a recovery point outside
/// the window the member's own documented requirement bounds
/// (`smithy_query(query="doc",shape="InitiatePointInTimeRecoveryRequest",member="RestoreTimestamp")`).
const OUTSIDE_THE_RECOVERY_PERIOD: &str =
    "The recovery point must be at least 15 minutes in the past and within the recovery period \
     of your user pool feature plan: up to 1 day in the past with the Essentials feature plan, \
     or up to 14 days in the past with the Plus feature plan.";

/// The sentence a `FeatureUnavailableInTierException` carries for a recovery point
/// further back than the pool's own feature plan recovers, which a dearer plan does:
/// "with the Essentials feature plan, you can recover your user pool to a point in time
/// up to 1 day in the past. With the Plus feature plan, you can recover up to 14 days in
/// the past" (`InitiatePointInTimeRecovery`).
const NEEDS_THE_PLUS_PLAN: &str =
    "Point-in-time recovery to a restore point older than 24 hours requires the PLUS pricing \
     tier.";

/// The sentence an `InvalidParameterException` carries for a recovery point before the
/// pool itself existed: "The recovery point ... can't be earlier than the creation time
/// of the user pool" (`InitiatePointInTimeRecovery`).
const BEFORE_THE_POOL: &str = "RestoreTimestamp cannot be earlier than the user pool creation time.";

/// One row of the app-client create table: the `ClientName` the create carries, and
/// either the refusal its own declared constraints earn or nothing, for a name they
/// admit.
struct ClientNameRow {
    case: &'static str,
    client_name: String,
    /// The whole sentence the refusal carries, or `None` for a name the member's
    /// constraints admit.
    refusal: Option<String>,
}

/// RULE: a `CreateUserPoolClient` whose `ClientName` the member's own declared
/// constraints refuse is answered as invalid input and stores no app client, so the
/// pool's client inventory lists exactly the clients the accepted creates made, in the
/// ascending `ClientId` order that listing states.
///
/// The rows differ along the constraint the name breaks and along the character set it
/// is written in: a name only the Unicode reading of a shorthand class admits, a name
/// carrying an ASCII character the class excludes, a name past the declared length
/// maximum, a name short of its minimum, the longest name the maximum admits, and a
/// name carrying each punctuation character the published class states. The refused
/// creates come FIRST, so a leaked one would take the first place in the listing.
#[tokio::test]
async fn every_app_client_create_is_answered_and_only_an_accepted_one_is_listed() {
    let (router, _engine) = router_and_engine();
    let created = ok(&router, "CreateUserPool", &json!({ "PoolName": "client-inventory" })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a created pool carries its id: {created}"))
        .to_string();

    let ideographs = "テスト用".to_string();
    let excluded_ascii = "bad/client*name!".to_string();
    let over_long = "c".repeat(CLIENT_NAME_MAX + 1);
    let longest_admitted = "c".repeat(CLIENT_NAME_MAX);
    let rows = vec![
        ClientNameRow {
            case: "a name of ideographs, which only the Unicode reading of `\\w` admits",
            client_name: ideographs.clone(),
            refusal: Some(one_validation_error(&clause(
                &ideographs,
                "clientName",
                &must_match(CLIENT_NAME_PATTERN),
            ))),
        },
        ClientNameRow {
            case: "a name carrying ASCII characters the published class excludes",
            client_name: excluded_ascii.clone(),
            refusal: Some(one_validation_error(&clause(
                &excluded_ascii,
                "clientName",
                &must_match(CLIENT_NAME_PATTERN),
            ))),
        },
        ClientNameRow {
            case: "a name one character past the declared length maximum",
            client_name: over_long.clone(),
            refusal: Some(one_validation_error(&clause(
                &over_long,
                "clientName",
                &at_most(CLIENT_NAME_MAX),
            ))),
        },
        ClientNameRow {
            // The empty string breaks BOTH of the member's constraints, so the
            // refusal states a clause for each — the floor the value falls short of
            // ahead of the expression it does not match
            // (`empty_value_constraint_clause.rs`).
            case: "a name short of the declared length minimum",
            client_name: String::new(),
            refusal: Some(validation_errors(&[
                clause("", "clientName", &at_least(1)),
                clause("", "clientName", &must_match(CLIENT_NAME_PATTERN)),
            ])),
        },
        ClientNameRow {
            case: "a name at the declared length maximum, which the bound admits",
            client_name: longest_admitted.clone(),
            refusal: None,
        },
        ClientNameRow {
            case: "a name carrying the punctuation the published class states",
            client_name: "My (App) a+b=c,d.e@f-g".to_string(),
            refusal: None,
        },
    ];

    let mut accepted = Vec::new();
    for row in &rows {
        let body = json!({ "UserPoolId": &user_pool_id, "ClientName": &row.client_name });
        let (status, payload) = call(&router, "CreateUserPoolClient", &body).await;
        match row.refusal.as_deref() {
            Some(message) => {
                assert_eq!(
                    (status, error_code(&payload)),
                    (REFUSED, INVALID_PARAMETER),
                    "case {:?}: expected a {REFUSED} {INVALID_PARAMETER}, got {status} with \
                     {payload}",
                    row.case
                );
                assert_eq!(
                    error_message(&payload),
                    message,
                    "case {:?}: expected {message:?}, got {:?}",
                    row.case,
                    error_message(&payload)
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {payload}",
                    row.case
                );
                let client_id = payload["UserPoolClient"]["ClientId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {:?}: a minted app client id: {payload}", row.case)
                    })
                    .to_string();
                // The app client the create answered is a RESOURCE of the pool: the
                // read of one app client reports the name it was created under.
                let read = ok(
                    &router,
                    "DescribeUserPoolClient",
                    &json!({ "UserPoolId": &user_pool_id, "ClientId": &client_id }),
                )
                .await;
                assert_eq!(
                    read["UserPoolClient"]["ClientName"].as_str(),
                    Some(row.client_name.as_str()),
                    "case {:?}: the stored app client carries the name it was created under, \
                     got {read}",
                    row.case
                );
                accepted.push((client_id, row.client_name.clone()));
            }
        }
    }

    // The inventory a reconciling caller reads: exactly the accepted names, in the
    // ascending `ClientId` order this listing states (`list_user_pool_clients.rs`), so
    // the client in first place is one an accepted create made.
    accepted.sort();
    let expected: Vec<String> = accepted
        .iter()
        .map(|(_, client_name)| client_name.clone())
        .collect();
    let listed = ok(
        &router,
        "ListUserPoolClients",
        &json!({ "UserPoolId": &user_pool_id, "MaxResults": 60 }),
    )
    .await;
    let names: Vec<String> = listed["UserPoolClients"]
        .as_array()
        .unwrap_or_else(|| panic!("the listing answers a collection: {listed}"))
        .iter()
        .map(|client| {
            client["ClientName"]
                .as_str()
                .unwrap_or_else(|| panic!("a listed app client carries its name: {client}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        names, expected,
        "the listing reports the app clients the accepted creates made and no others, got \
         {listed}"
    );
}
