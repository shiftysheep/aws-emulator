// SPDX-License-Identifier: CC0-1.0

//! `PutAppInstanceUserExpirationSettings`, end to end over HTTP.
//!
//! Two RULES are pinned here. The first: a put of a user's expiration settings REPLACES
//! whatever that user carried with the settings in the request — and clears them when the
//! request carries none — answers 200 with the user's ARN and the settings now in effect,
//! and those settings are what every later read of the user reports.
//!
//! The second: those settings are the interval after which the user is AUTOMATICALLY
//! DELETED, so once `ExpirationDays` days have passed since the instant the criterion names
//! — and the window the service's background deletion runs in has closed — the user is one
//! the service no longer holds: every call addressed to it is answered as a call addressed
//! to a user this service does not hold, its parent stops listing it, and the id and the
//! tags it occupied are free again. Inside that window the expired user is still served and
//! its settings can still be updated, which the last two suites below pin.
//!
//! The tables span what the rules generalise over: the value of `ExpirationDays` (both
//! published bounds and values between them), every value `ExpirationCriterion` accepts,
//! whether the user was created with settings or without, how many puts in a row a user has
//! had (set, replaced, cleared, set again), and how old the user is relative to the period
//! it carries.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state::ComAmazonawsChimesdkidentityChimeidentityserviceState;

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The published bounds of `ExpirationDays`.
///
/// Source: `smithy_query(query="shape",shape="ExpirationDays")` — an integer with
/// `range { min: 1, max: 5475 }`.
const MIN_EXPIRATION_DAYS: i64 = 1;
const MAX_EXPIRATION_DAYS: i64 = 5475;

/// Every value `ExpirationCriterion` accepts on the wire.
///
/// Source: `smithy_query(query="shape",shape="ExpirationCriterion")` — an enum whose
/// only value is `CREATED_TIMESTAMP`.
const CRITERIA: &[&str] = &["CREATED_TIMESTAMP"];

/// `PUT` the expiration-settings route of one user. `settings` is the `ExpirationSettings`
/// member to send, or `None` to send a body that carries none — the way a caller clears
/// them.
///
/// Source: `smithy_query(query="operation",operation="PutAppInstanceUserExpirationSettings")`
/// — `PUT /app-instance-users/{AppInstanceUserArn}/expiration-settings`, answering 200.
async fn put_expiration(
    emulator: &Emulator,
    user_arn: &str,
    settings: Option<Value>,
) -> (u16, Value) {
    let mut body = json!({});
    if let Some(settings) = settings {
        body["ExpirationSettings"] = settings;
    }
    emulator
        .call(
            "PUT",
            &format!(
                "/app-instance-users/{}/expiration-settings",
                uri_encode(user_arn)
            ),
            Some(body),
        )
        .await
}

/// The `ExpirationSettings` member of a described user, or `Value::Null` when it carries
/// none.
async fn described_settings(emulator: &Emulator, user_arn: &str) -> (u16, Value) {
    let (status, body) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(user_arn)),
            None,
        )
        .await;
    let settings = body
        .get("AppInstanceUser")
        .and_then(|user| user.get("ExpirationSettings"))
        .cloned()
        .unwrap_or(Value::Null);
    (status, settings)
}

/// `ExpirationSettings` as the wire shape, from its two required members.
fn settings(days: i64, criterion: &str) -> Value {
    json!({ "ExpirationDays": days, "ExpirationCriterion": criterion })
}

/// Create a user, optionally with expiration settings already on it, and return its ARN.
async fn user_with(
    emulator: &Emulator,
    app_instance_arn: &str,
    user_id: &str,
    token: &str,
    initial: Option<Value>,
) -> String {
    let mut body = json!({
        "AppInstanceArn": app_instance_arn,
        "AppInstanceUserId": user_id,
        "Name": user_id,
        "ClientRequestToken": token,
    });
    if let Some(initial) = initial {
        body["ExpirationSettings"] = initial;
    }
    let (status, response) = emulator
        .call("POST", "/app-instance-users", Some(body))
        .await;
    assert_eq!(
        status, 201,
        "CreateAppInstanceUser({user_id}) answered: {response:?}"
    );
    response["AppInstanceUserArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateAppInstanceUser({user_id}) returned no ARN: {response:?}"))
        .to_string()
}

/// One row: the settings a user is created with, then the settings each successive put
/// writes (`None` being a put that clears them).
struct Case {
    label: &'static str,
    initial: Option<Value>,
    puts: Vec<Option<Value>>,
}

fn cases() -> Vec<Case> {
    let criterion = CRITERIA[0];
    vec![
        Case {
            label: "set at the lower bound on a user created without settings",
            initial: None,
            puts: vec![Some(settings(MIN_EXPIRATION_DAYS, criterion))],
        },
        Case {
            label: "set at the upper bound on a user created without settings",
            initial: None,
            puts: vec![Some(settings(MAX_EXPIRATION_DAYS, criterion))],
        },
        Case {
            label: "replace the settings a create persisted",
            initial: Some(settings(30, criterion)),
            puts: vec![Some(settings(90, criterion))],
        },
        Case {
            label: "clear the settings a create persisted",
            initial: Some(settings(365, criterion)),
            puts: vec![None],
        },
        Case {
            label: "clearing a user that never had settings is still a clear",
            initial: None,
            puts: vec![None],
        },
        Case {
            label: "set, replace twice, clear, set again",
            initial: None,
            puts: vec![
                Some(settings(7, criterion)),
                Some(settings(MAX_EXPIRATION_DAYS, criterion)),
                Some(settings(1234, criterion)),
                None,
                Some(settings(MIN_EXPIRATION_DAYS, criterion)),
            ],
        },
        Case {
            label: "the same settings written twice",
            initial: None,
            puts: vec![Some(settings(42, criterion)), Some(settings(42, criterion))],
        },
    ]
}

/// RULE: a put replaces the named user's expiration settings with the request's, clears
/// them when the request carries none, answers with the user's ARN and the settings now
/// in effect, and every later read of the user reports exactly those settings.
#[tokio::test]
async fn a_put_replaces_the_users_expiration_settings_and_a_read_reports_them() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-parent", "tok-exp-parent")
        .await;

    for (index, case) in cases().into_iter().enumerate() {
        let label = case.label;
        let user = user_with(
            &emulator,
            &instance,
            &format!("u{index}"),
            &format!("tok-exp-{index}"),
            case.initial.clone(),
        )
        .await;

        // What the create persisted is what the user reads back with, before any put.
        let (status, before) = described_settings(&emulator, &user).await;
        assert_eq!(
            (status, &before),
            (200, &case.initial.clone().unwrap_or(Value::Null)),
            "case {label:?}: expected the created user to carry the settings it was \
             created with, got {status} {before:?}"
        );

        for (step, written) in case.puts.iter().enumerate() {
            let (status, body) = put_expiration(&emulator, &user, written.clone()).await;
            assert_eq!(
                status, 200,
                "case {label:?} step {step}: expected the put to answer 200, got \
                 {status} {body:?}"
            );
            assert_eq!(
                body["AppInstanceUserArn"].as_str(),
                Some(user.as_str()),
                "case {label:?} step {step}: expected the put to answer with {user:?}, \
                 got {body:?}"
            );
            let answered = body.get("ExpirationSettings").cloned().unwrap_or(Value::Null);
            let expected = written.clone().unwrap_or(Value::Null);
            assert_eq!(
                answered, expected,
                "case {label:?} step {step}: expected the put to answer with the \
                 settings now in effect {expected:?}, got {answered:?}"
            );

            let (status, read_back) = described_settings(&emulator, &user).await;
            assert_eq!(
                (status, &read_back),
                (200, &expected),
                "case {label:?} step {step}: expected a read of the user to report \
                 {expected:?}, got {status} {read_back:?}"
            );
        }
    }
}

/// RULE: every value `ExpirationCriterion` accepts is persisted and reported back
/// verbatim, for any `ExpirationDays` inside the published range; a value outside that
/// range, or a criterion the enum does not accept, is refused with a 4xx and leaves the
/// stored settings exactly as they were.
#[tokio::test]
async fn the_modelled_value_space_is_served_and_anything_outside_it_is_refused() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-space", "tok-exp-space")
        .await;

    // Served: both published bounds, one day inside each, and a value between them —
    // crossed with every criterion the enum accepts.
    let served_days = [
        MIN_EXPIRATION_DAYS,
        MIN_EXPIRATION_DAYS + 1,
        730,
        MAX_EXPIRATION_DAYS - 1,
        MAX_EXPIRATION_DAYS,
    ];
    let user = user_with(&emulator, &instance, "spanned", "tok-exp-spanned", None).await;
    for criterion in CRITERIA {
        for days in served_days {
            let written = settings(days, criterion);
            let (status, body) = put_expiration(&emulator, &user, Some(written.clone())).await;
            assert_eq!(
                status, 200,
                "case {days} days / {criterion}: expected the put to be served, got \
                 {status} {body:?}"
            );
            let (status, read_back) = described_settings(&emulator, &user).await;
            assert_eq!(
                (status, &read_back),
                (200, &written),
                "case {days} days / {criterion}: expected the user to report \
                 {written:?}, got {status} {read_back:?}"
            );
        }
    }

    // The settings the user is left holding after the served rows: nothing refused below
    // may change them.
    let surviving = settings(MAX_EXPIRATION_DAYS, CRITERIA[0]);

    // Refused: one step past each published bound, and a criterion outside the enum.
    let refused: Vec<(String, Value)> = vec![
        (
            "one day below the lower bound".to_string(),
            settings(MIN_EXPIRATION_DAYS - 1, CRITERIA[0]),
        ),
        (
            "a negative number of days".to_string(),
            settings(-1, CRITERIA[0]),
        ),
        (
            "one day past the upper bound".to_string(),
            settings(MAX_EXPIRATION_DAYS + 1, CRITERIA[0]),
        ),
        (
            "a criterion the enum does not accept".to_string(),
            settings(30, "LAST_UPDATED_TIMESTAMP"),
        ),
        (
            "settings missing their required ExpirationDays".to_string(),
            json!({ "ExpirationCriterion": CRITERIA[0] }),
        ),
        (
            "settings missing their required ExpirationCriterion".to_string(),
            json!({ "ExpirationDays": 30 }),
        ),
    ];

    for (label, written) in refused {
        let (status, body) = put_expiration(&emulator, &user, Some(written.clone())).await;
        assert_eq!(
            status, 400,
            "case {label:?}: expected {written:?} to be refused with 400, got \
             {status} {body:?}"
        );
        let (status, read_back) = described_settings(&emulator, &user).await;
        assert_eq!(
            (status, &read_back),
            (200, &surviving),
            "case {label:?}: a refused put must leave {surviving:?} in place, got \
             {status} {read_back:?}"
        );
    }
}

/// RULE: a put keyed by an ARN this service does not hold writes nothing and is refused —
/// with the one permanent refusal where the ARN is spelled in an app instance's
/// `AppInstanceUser` space, which this service never says whether it holds, and with the
/// `NotFound` absence for an ARN of any other space.
#[tokio::test]
async fn putting_expiration_settings_on_an_arn_the_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-absent", "tok-exp-absent")
        .await;
    let user = user_with(&emulator, &instance, "present", "tok-exp-present", None).await;
    let deleted = user_with(&emulator, &instance, "deleted", "tok-exp-deleted", None).await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(&deleted)),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "DeleteAppInstanceUser answered: {status} {body:?}"
    );

    // Rows: an ARN of the right shape that names nothing, a user that has been deleted,
    // and the ARNs of resources of the OTHER kinds this service mints — none of them is
    // an `AppInstanceUser` this store holds. Each carries the `(status, Code)` the ARN's
    // own space earns.
    let rows: Vec<(&str, String, (u16, &str))> = vec![
        ("a user that never existed", format!("{user}x"), (403, "Forbidden")),
        ("a user that has been deleted", deleted.clone(), (403, "Forbidden")),
        (
            "an app instance ARN in the user space",
            instance.clone(),
            (400, "NotFound"),
        ),
    ];

    for (label, arn, expected) in rows {
        let (status, body) =
            put_expiration(&emulator, &arn, Some(settings(30, CRITERIA[0]))).await;
        assert_eq!(
            (status, body["Code"].as_str()),
            (expected.0, Some(expected.1)),
            "case {label:?}: expected {expected:?} for {arn:?}, got {status} {body:?}"
        );
    }

    // The live user the refusals never named still carries no settings at all.
    let (status, read_back) = described_settings(&emulator, &user).await;
    assert_eq!(
        (status, &read_back),
        (200, &Value::Null),
        "expected the refusals to write nothing, got {status} {read_back:?}"
    );
}

/// RULE: writing a user's expiration settings writes the user, so its last-updated
/// instant moves to at or after the instant before the write while its created instant
/// never moves; a refused put moves neither.
#[tokio::test]
async fn a_put_stamps_the_user_and_a_refused_put_does_not() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-stamp", "tok-exp-stamp")
        .await;
    let user = user_with(&emulator, &instance, "stamped", "tok-exp-stamped", None).await;

    async fn instants(emulator: &Emulator, arn: &str) -> (Option<f64>, Option<f64>) {
        let (status, body) = emulator
            .call(
                "GET",
                &format!("/app-instance-users/{}", uri_encode(arn)),
                None,
            )
            .await;
        assert_eq!(status, 200, "DescribeAppInstanceUser answered: {body:?}");
        let user = &body["AppInstanceUser"];
        (
            user["CreatedTimestamp"].as_f64(),
            user["LastUpdatedTimestamp"].as_f64(),
        )
    }

    let (created, mut stamped) = instants(&emulator, &user).await;
    assert!(
        created.is_some() && stamped.is_some(),
        "expected the created user to report both instants, got {created:?} / {stamped:?}"
    );

    // Each served put — setting, replacing and clearing — stamps the user again.
    for (step, written) in [
        Some(settings(10, CRITERIA[0])),
        Some(settings(20, CRITERIA[0])),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let (status, body) = put_expiration(&emulator, &user, written.clone()).await;
        assert_eq!(
            status, 200,
            "case step {step}: expected the put to answer 200, got {status} {body:?}"
        );
        let (now_created, now_stamped) = instants(&emulator, &user).await;
        assert_eq!(
            now_created, created,
            "case step {step}: a put must not move the created instant {created:?}, got \
             {now_created:?}"
        );
        assert!(
            now_stamped.is_some_and(|after| stamped.is_some_and(|before| after >= before)),
            "case step {step}: expected the last-updated instant to move to at or after \
             {stamped:?}, got {now_stamped:?}"
        );
        stamped = now_stamped;
    }

    // A refused put stamps nothing.
    let (status, body) =
        put_expiration(&emulator, &user, Some(settings(MAX_EXPIRATION_DAYS + 1, CRITERIA[0]))).await;
    assert_eq!(
        status, 400,
        "expected a put past the upper bound to be refused, got {status} {body:?}"
    );
    let (now_created, now_stamped) = instants(&emulator, &user).await;
    assert_eq!(
        (now_created, now_stamped),
        (created, stamped),
        "expected a refused put to move neither instant, got {now_created:?} / \
         {now_stamped:?}"
    );
}

/// How long a day is, since `ExpirationDays` is a period in DAYS.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

fn days(count: u64) -> Duration {
    Duration::from_secs(count * SECONDS_PER_DAY)
}

/// Move a user's CREATED instant `age` into the past.
///
/// The interval the settings name is the one AWS documents, measured in days, so the only
/// way to put a user on the far side of it inside a test is to age the instant the service
/// measures from — which is what the passage of time would do, and the one thing a request
/// cannot. Nothing else about the record is touched.
fn age_user(emulator: &Emulator, user_arn: &str, age: Duration) {
    let state = emulator
        .engine()
        .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
    let mut store = state.lock();
    let record = store
        .user_mut(user_arn)
        .unwrap_or_else(|| panic!("the store holds no user {user_arn}"));
    record.created_timestamp -= age;
}

/// `GET /app-instance-users?app-instance-arn=…`, as the ARNs of the users it reports.
async fn listed_users(emulator: &Emulator, app_instance_arn: &str) -> Vec<String> {
    let (status, body) = emulator
        .call(
            "GET",
            &format!(
                "/app-instance-users?app-instance-arn={}",
                uri_encode(app_instance_arn)
            ),
            None,
        )
        .await;
    assert_eq!(status, 200, "ListAppInstanceUsers answered: {body:?}");
    body["AppInstanceUsers"]
        .as_array()
        .map(|users| {
            users
                .iter()
                .filter_map(|user| user["AppInstanceUserArn"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The `(status, Code)` a read of `user_arn` answers with.
async fn read_answer(emulator: &Emulator, user_arn: &str) -> (u16, Option<String>) {
    let (status, body) = emulator
        .call(
            "GET",
            &format!("/app-instance-users/{}", uri_encode(user_arn)),
            None,
        )
        .await;
    (
        status,
        body["Code"].as_str().map(str::to_string),
    )
}

/// RULE: a user a day past the end of the period its `ExpirationDays` name, measured from
/// the instant its `ExpirationCriterion` names, has been deleted by the service — every
/// later call addressed to it is answered exactly as a call addressed to a user this service
/// does not hold, and its parent stops listing it — while a user of the same period whose
/// days have NOT elapsed is untouched.
#[tokio::test]
async fn a_user_is_deleted_once_the_period_its_settings_name_has_elapsed() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-elapsed", "tok-exp-elapsed")
        .await;

    // The answer a user this service does not hold earns is READ from one deleted through
    // `DeleteAppInstanceUser`, rather than restated here: an expired user is gone for the
    // same reason, so it must answer the same way.
    let deleted = user_with(&emulator, &instance, "deleted", "tok-exp-gone", None).await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(&deleted)),
            None,
        )
        .await;
    assert_eq!(status, 204, "DeleteAppInstanceUser answered: {body:?}");
    let absent = read_answer(&emulator, &deleted).await;

    // Rows: every period a user can carry — both published bounds, one step inside each,
    // and values between them.
    let periods: [i64; 6] = [
        MIN_EXPIRATION_DAYS,
        MIN_EXPIRATION_DAYS + 1,
        30,
        365,
        MAX_EXPIRATION_DAYS - 1,
        MAX_EXPIRATION_DAYS,
    ];

    let mut survivors = Vec::new();
    for (index, period) in periods.into_iter().enumerate() {
        let elapsed = u64::try_from(period).expect("a positive period");
        let criterion = CRITERIA[index % CRITERIA.len()];

        // One user a day past its period, and one an hour short of it.
        let expired = user_with(
            &emulator,
            &instance,
            &format!("elapsed{index}"),
            &format!("tok-exp-elapsed-{index}"),
            Some(settings(period, criterion)),
        )
        .await;
        let young = user_with(
            &emulator,
            &instance,
            &format!("young{index}"),
            &format!("tok-exp-young-{index}"),
            Some(settings(period, criterion)),
        )
        .await;
        age_user(&emulator, &expired, days(elapsed) + days(1));
        age_user(
            &emulator,
            &young,
            days(elapsed) - Duration::from_secs(60 * 60),
        );

        let answered = read_answer(&emulator, &expired).await;
        assert_eq!(
            answered, absent,
            "case {period} days / {criterion}: expected a user past its period to be \
             answered as one this service does not hold {absent:?}, got {answered:?}"
        );

        let (status, read_back) = described_settings(&emulator, &young).await;
        assert_eq!(
            (status, &read_back),
            (200, &settings(period, criterion)),
            "case {period} days / {criterion}: expected a user an hour short of its \
             period to be served unchanged, got {status} {read_back:?}"
        );

        // Every other route to the user agrees it is gone: the put of its settings, its
        // delete, and the listing of its endpoints.
        let (status, body) = put_expiration(&emulator, &expired, Some(settings(period, criterion))).await;
        assert_eq!(
            (status, body["Code"].as_str()),
            (absent.0, absent.1.as_deref()),
            "case {period} days / {criterion}: expected a put addressed to the expired \
             user to be refused as one this service does not hold, got {status} {body:?}"
        );
        let (status, body) = emulator
            .call(
                "DELETE",
                &format!("/app-instance-users/{}", uri_encode(&expired)),
                None,
            )
            .await;
        assert_eq!(
            (status, body["Code"].as_str()),
            (absent.0, absent.1.as_deref()),
            "case {period} days / {criterion}: expected a delete of the expired user to \
             be refused as one this service does not hold, got {status} {body:?}"
        );
        let (status, body) = emulator
            .call(
                "GET",
                &format!("/app-instance-users/{}/endpoints", uri_encode(&expired)),
                None,
            )
            .await;
        assert_eq!(
            (status, body["Code"].as_str()),
            (absent.0, absent.1.as_deref()),
            "case {period} days / {criterion}: expected the endpoint listing of the \
             expired user to be refused as one this service does not hold, got \
             {status} {body:?}"
        );

        survivors.push(young);
    }

    // The parent lists exactly the users that are still inside their period.
    let listed = listed_users(&emulator, &instance).await;
    let mut expected = survivors.clone();
    expected.sort();
    let mut actual = listed.clone();
    actual.sort();
    assert_eq!(
        actual, expected,
        "expected the parent to list exactly the users inside their period {expected:?}, \
         got {listed:?}"
    );
}

/// RULE: the settings IN EFFECT are what decides the deletion, so a put that lengthens a
/// user's period keeps it, a put that shortens the period past the user's age makes it due,
/// and a put that clears the settings leaves a user that never expires however old it gets.
#[tokio::test]
async fn the_settings_in_effect_are_the_ones_the_deletion_honours() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-honoured", "tok-exp-honoured")
        .await;

    /// One row: the settings the user is created with, the put that replaces them, the age
    /// the user is then given, and whether the service should still hold it.
    struct Row {
        label: &'static str,
        initial: Option<Value>,
        written: Option<Value>,
        age: Duration,
        held: bool,
    }

    let rows = vec![
        Row {
            label: "a period lengthened past the user's age keeps it",
            initial: Some(settings(MIN_EXPIRATION_DAYS, CRITERIA[0])),
            written: Some(settings(MAX_EXPIRATION_DAYS, CRITERIA[0])),
            age: days(100),
            held: true,
        },
        Row {
            label: "a period shortened inside the user's age deletes it",
            initial: Some(settings(MAX_EXPIRATION_DAYS, CRITERIA[0])),
            written: Some(settings(MIN_EXPIRATION_DAYS, CRITERIA[0])),
            age: days(100),
            held: false,
        },
        Row {
            label: "settings cleared leave a user that never expires",
            initial: Some(settings(MIN_EXPIRATION_DAYS, CRITERIA[0])),
            written: None,
            age: days(u64::try_from(MAX_EXPIRATION_DAYS).unwrap_or(1) + 1),
            held: true,
        },
        Row {
            label: "settings written onto a user created without any delete it",
            initial: None,
            written: Some(settings(30, CRITERIA[0])),
            age: days(31),
            held: false,
        },
        Row {
            label: "a user nobody gave settings to never expires",
            initial: None,
            written: None,
            age: days(u64::try_from(MAX_EXPIRATION_DAYS).unwrap_or(1) + 1),
            held: true,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let label = row.label;
        let user = user_with(
            &emulator,
            &instance,
            &format!("honoured{index}"),
            &format!("tok-exp-honoured-{index}"),
            row.initial.clone(),
        )
        .await;
        let (status, body) = put_expiration(&emulator, &user, row.written.clone()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the put to answer 200, got {status} {body:?}"
        );

        age_user(&emulator, &user, row.age);

        let (status, read_back) = described_settings(&emulator, &user).await;
        if row.held {
            let expected = row.written.clone().unwrap_or(Value::Null);
            assert_eq!(
                (status, &read_back),
                (200, &expected),
                "case {label:?}: expected the user to be held and to report {expected:?}, \
                 got {status} {read_back:?}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {label:?}: expected the user to have been deleted, got \
                 {status} {read_back:?}"
            );
        }
        let listed = listed_users(&emulator, &instance).await;
        assert_eq!(
            listed.contains(&user),
            row.held,
            "case {label:?}: expected the parent to list it: {}, got {listed:?}",
            row.held
        );
    }
}

/// RULE: an expired user is deleted with everything it owned — the id it occupied under its
/// parent is free for another create, and the tags its ARN carried are gone, exactly as for
/// a user deleted through `DeleteAppInstanceUser`.
#[tokio::test]
async fn an_expired_user_frees_its_id_and_leaves_no_tags_behind() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-recycled", "tok-exp-recycled")
        .await;

    // Rows: the period each recycled user carries, so the rule is not read off one value.
    for (index, period) in [MIN_EXPIRATION_DAYS, 7, MAX_EXPIRATION_DAYS]
        .into_iter()
        .enumerate()
    {
        let user_id = format!("recycled{index}");
        let user = user_with(
            &emulator,
            &instance,
            &user_id,
            &format!("tok-exp-recycled-{index}"),
            Some(settings(period, CRITERIA[0])),
        )
        .await;
        let (status, body) = emulator
            .call(
                "POST",
                "/tags?operation=tag-resource",
                Some(json!({
                    "ResourceARN": user,
                    "Tags": [{ "Key": "owner", "Value": user_id }],
                })),
            )
            .await;
        assert_eq!(
            status, 204,
            "case {period} days: TagResource answered: {status} {body:?}"
        );

        age_user(
            &emulator,
            &user,
            days(u64::try_from(period).expect("a positive period") + 1),
        );

        // The ARN is gone, and so are the tags that hung off it.
        let (status, _) = read_answer(&emulator, &user).await;
        assert_eq!(
            status, 403,
            "case {period} days: expected the expired user to be gone, got {status}"
        );
        let (status, body) = emulator
            .call("GET", &format!("/tags?arn={}", uri_encode(&user)), None)
            .await;
        assert_eq!(
            status, 400,
            "case {period} days: expected the tags of the expired user to be gone, got \
             {status} {body:?}"
        );

        // The id it occupied is free: the same `AppInstanceUserId` can be created again,
        // and what comes back is a FRESH user carrying no settings at all.
        let again = user_with(
            &emulator,
            &instance,
            &user_id,
            &format!("tok-exp-recreated-{index}"),
            None,
        )
        .await;
        assert_eq!(
            again, user,
            "case {period} days: expected the recreated user to carry the same ARN"
        );
        let (status, read_back) = described_settings(&emulator, &again).await;
        assert_eq!(
            (status, &read_back),
            (200, &Value::Null),
            "case {period} days: expected the recreated user to carry no settings, got \
             {status} {read_back:?}"
        );
        let (status, body) = emulator
            .call("GET", &format!("/tags?arn={}", uri_encode(&again)), None)
            .await;
        let tags = body["Tags"].as_array().map(Vec::len).unwrap_or_default();
        assert_eq!(
            (status, tags),
            (200, 0),
            "case {period} days: expected the recreated user to carry no tags, got \
             {status} {body:?}"
        );
    }
}

/// How long after a user's period has elapsed its automatic deletion falls due.
///
/// Source: `smithy_query(query="doc",shape="PutAppInstanceUserExpirationSettings")` — "A
/// background process deletes expired AppInstanceUsers within 6 hours of expiration. Actual
/// deletion times may vary. Expired AppInstanceUsers that have not yet been deleted appear
/// as active, and you can update their expiration settings. The system honors the new
/// settings."
const DELETION_WINDOW: Duration = Duration::from_secs(6 * 60 * 60);

/// RULE: a user whose period has elapsed is not gone at that instant — for as long as the
/// window its deletion falls due in is open it is served exactly as an active user, its
/// parent lists it, and a put of its expiration settings reaches it and is honoured, so a
/// put that lengthens or clears them retains the user and one that shortens them past the
/// window makes it due.
#[tokio::test]
async fn an_expired_user_is_served_and_its_settings_can_still_be_updated() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-pending", "tok-exp-pending")
        .await;

    // The answer a user this service does not hold earns is READ from one deleted through
    // `DeleteAppInstanceUser` rather than restated here.
    let deleted = user_with(&emulator, &instance, "gone", "tok-exp-pending-gone", None).await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(&deleted)),
            None,
        )
        .await;
    assert_eq!(status, 204, "DeleteAppInstanceUser answered: {body:?}");
    let absent = read_answer(&emulator, &deleted).await;

    /// One row: the period the user is created with, how far past the end of that period
    /// the user is put, the settings the put writes, and whether the service still holds the
    /// user once those settings are in effect.
    struct Row {
        label: &'static str,
        period: i64,
        past_period: Duration,
        written: Option<Value>,
        held_after: bool,
    }

    // Rows span the period carried, how far into the deletion window the user is, and what
    // the put does to the settings — lengthen, clear, rewrite unchanged, shorten.
    let rows = vec![
        Row {
            label: "a period lengthened to the upper bound retains an expired user",
            period: MIN_EXPIRATION_DAYS,
            past_period: Duration::from_secs(60 * 60),
            written: Some(settings(MAX_EXPIRATION_DAYS, CRITERIA[0])),
            held_after: true,
        },
        Row {
            label: "settings cleared retain an expired user",
            period: 30,
            past_period: DELETION_WINDOW / 2,
            written: None,
            held_after: true,
        },
        Row {
            label: "the same period written again leaves the window where it was",
            period: 365,
            past_period: DELETION_WINDOW - Duration::from_secs(60 * 60),
            written: Some(settings(365, CRITERIA[0])),
            held_after: true,
        },
        Row {
            label: "a period lengthened past the user's age un-expires it",
            period: 7,
            past_period: Duration::from_secs(2 * 60 * 60),
            written: Some(settings(8, CRITERIA[0])),
            held_after: true,
        },
        Row {
            label: "a period shortened past the window makes the deletion due",
            period: MAX_EXPIRATION_DAYS,
            past_period: Duration::from_secs(60 * 60),
            written: Some(settings(MIN_EXPIRATION_DAYS, CRITERIA[0])),
            held_after: false,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let label = row.label;
        let created = settings(row.period, CRITERIA[0]);
        let user = user_with(
            &emulator,
            &instance,
            &format!("pending{index}"),
            &format!("tok-exp-pending-{index}"),
            Some(created.clone()),
        )
        .await;
        age_user(
            &emulator,
            &user,
            days(u64::try_from(row.period).expect("a positive period")) + row.past_period,
        );

        // Expired, and still served exactly as an active user.
        let (status, read_back) = described_settings(&emulator, &user).await;
        assert_eq!(
            (status, &read_back),
            (200, &created),
            "case {label:?}: expected the expired user to be served with {created:?}, got \
             {status} {read_back:?}"
        );
        let listed = listed_users(&emulator, &instance).await;
        assert!(
            listed.contains(&user),
            "case {label:?}: expected the parent to list the expired user, got {listed:?}"
        );

        // The put reaches it, and answers with the settings now in effect.
        let (status, body) = put_expiration(&emulator, &user, row.written.clone()).await;
        let expected = row.written.clone().unwrap_or(Value::Null);
        assert_eq!(
            status, 200,
            "case {label:?}: expected the put on the expired user to answer 200, got \
             {status} {body:?}"
        );
        let answered = body.get("ExpirationSettings").cloned().unwrap_or(Value::Null);
        assert_eq!(
            (body["AppInstanceUserArn"].as_str(), &answered),
            (Some(user.as_str()), &expected),
            "case {label:?}: expected the put to answer with {user:?} and {expected:?}, got \
             {body:?}"
        );

        // The system honours the new settings: they decide whether the user is retained.
        let (status, read_back) = described_settings(&emulator, &user).await;
        if row.held_after {
            assert_eq!(
                (status, &read_back),
                (200, &expected),
                "case {label:?}: expected the retained user to report {expected:?}, got \
                 {status} {read_back:?}"
            );
        } else {
            let answered = read_answer(&emulator, &user).await;
            assert_eq!(
                answered, absent,
                "case {label:?}: expected the user whose shortened window has closed to be \
                 answered as one this service does not hold {absent:?}, got {answered:?}"
            );
        }
        let listed = listed_users(&emulator, &instance).await;
        assert_eq!(
            listed.contains(&user),
            row.held_after,
            "case {label:?}: expected the parent to list it: {}, got {listed:?}",
            row.held_after
        );
    }
}

/// RULE: the deletion of an expired user falls due one deletion window after its period
/// ends — until then every read is served, and from then on every call addressed to it is
/// answered as a call addressed to a user this service does not hold.
#[tokio::test]
async fn an_expired_user_is_deleted_once_the_window_it_is_deleted_in_has_closed() {
    let emulator = Emulator::new();
    let instance = emulator
        .app_instance("expiration-window", "tok-exp-window")
        .await;

    let deleted = user_with(&emulator, &instance, "gone", "tok-exp-window-gone", None).await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/app-instance-users/{}", uri_encode(&deleted)),
            None,
        )
        .await;
    assert_eq!(status, 204, "DeleteAppInstanceUser answered: {body:?}");
    let absent = read_answer(&emulator, &deleted).await;

    let hour = Duration::from_secs(60 * 60);
    // Rows span the period carried and how far past the end of that period the user is:
    // inside the window on both sides of its middle, at its end, and past it.
    let rows: Vec<(&str, i64, Duration, bool)> = vec![
        ("an hour past a one-day period", MIN_EXPIRATION_DAYS, hour, true),
        (
            "an hour short of the window's end",
            MIN_EXPIRATION_DAYS,
            DELETION_WINDOW - hour,
            true,
        ),
        (
            "at the window's end",
            MIN_EXPIRATION_DAYS,
            DELETION_WINDOW,
            false,
        ),
        (
            "a day past the window's end",
            MIN_EXPIRATION_DAYS,
            DELETION_WINDOW + days(1),
            false,
        ),
        ("halfway through the window", 30, DELETION_WINDOW / 2, true),
        ("an hour past the window", 30, DELETION_WINDOW + hour, false),
        (
            "an hour short of the window's end on the longest period",
            MAX_EXPIRATION_DAYS,
            DELETION_WINDOW - hour,
            true,
        ),
        (
            "a day past the window on the longest period",
            MAX_EXPIRATION_DAYS,
            DELETION_WINDOW + days(1),
            false,
        ),
    ];

    for (index, (label, period, past_period, held)) in rows.into_iter().enumerate() {
        let created = settings(period, CRITERIA[0]);
        let user = user_with(
            &emulator,
            &instance,
            &format!("window{index}"),
            &format!("tok-exp-window-{index}"),
            Some(created.clone()),
        )
        .await;
        age_user(
            &emulator,
            &user,
            days(u64::try_from(period).expect("a positive period")) + past_period,
        );

        if held {
            let (status, read_back) = described_settings(&emulator, &user).await;
            assert_eq!(
                (status, &read_back),
                (200, &created),
                "case {label:?}: expected the expired user still inside its window to be \
                 served with {created:?}, got {status} {read_back:?}"
            );
        } else {
            let answered = read_answer(&emulator, &user).await;
            assert_eq!(
                answered, absent,
                "case {label:?}: expected the user past its window to be answered as one \
                 this service does not hold {absent:?}, got {answered:?}"
            );
        }
        let listed = listed_users(&emulator, &instance).await;
        assert_eq!(
            listed.contains(&user),
            held,
            "case {label:?}: expected the parent to list it: {held}, got {listed:?}"
        );
    }
}
