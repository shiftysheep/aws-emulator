// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's LEADERBOARD slice: the `CreateLeaderboard` that
//! mints one and the `GetLeaderboard` that replays it.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * a create stores the leaderboard it was asked for and answers the ARN
//!   `arn:aws:sagemaker:<signed region>:<account>:leaderboard/<name>`, whatever the name's
//!   shape, whichever `LeaderboardType` the model declares and whichever Region the caller
//!   signed for, and a `GetLeaderboard` of that Region replays `Name`, `Type`, `Description`
//!   and `RequiredMetrics` exactly as stored, while a reader signing for another Region finds
//!   no leaderboard — "the leaderboard name must be unique in your account in the current
//!   Region";
//! * `GetLeaderboard` is a pure read: two reads of one leaderboard report the same
//!   `CreationTime`, which is the instant the store holds, and it reports no `Tags`
//!   ("GetLeaderboard doesn't return this field. To get the tags of a leaderboard, use
//!   ListTags");
//! * "if a leaderboard with the same name already exists, CreateLeaderboard returns a
//!   ResourceAlreadyExists error", and the leaderboard stored under that name survives the
//!   refusal — while the same name in another Region is free;
//! * a retried `ClientToken` answers the ARN the first call minted and adds no second
//!   leaderboard, and the same token asking for a different name is refused with the modelled
//!   `ConflictException` and stores nothing;
//! * the tag set a create carried is reachable through the tag path, which is where a
//!   leaderboard's tags are read, and an ARN this account holds no leaderboard under is
//!   refused there with the family's own not-found sentence.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`], so what these tests exercise is what a real SDK
//! client gets.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::LEADERBOARD_TYPE_VALUES;
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{
    epoch_seconds, error_code, message, str_field, Emulator, ACCOUNT,
};

/// The longest `Name` the modelled pattern admits: `LeaderboardName`'s length is 1..63
/// (smithy_query operation=CreateLeaderboard), so this row exercises the published maximum.
const LONGEST_NAME: &str = "leaderboard-with-the-longest-name-the-modelled-pattern-admits12";

/// `LeaderboardName`'s modelled maximum length, which [`LONGEST_NAME`] sits exactly at.
const NAME_MAX_LEN: usize = 63;

/// How close a reported timestamp has to be to the instant the store holds: one microsecond,
/// the precision an `awsJson` timestamp carries as a number. NOT a wall-clock budget — both
/// sides are the SAME stored instant, read two ways.
const TIMESTAMP_PRECISION: f64 = 1e-6;

/// One create this suite drives, with only the members it names sent.
struct Case {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The Region the caller signs for, which is the Region the ARN carries.
    region: &'static str,
    name: &'static str,
    description: Option<&'static str>,
    /// `RequiredMetrics` as `(CriterionName, MetricNames)` pairs, in request order.
    required_metrics: &'static [(&'static str, &'static [&'static str])],
    tags: &'static [(&'static str, &'static str)],
}

/// The table every round-trip case runs over: the rows differ in the shape of the name, the
/// Region signed for, whether a description is sent and what it holds, how many criteria the
/// required-metric list carries and how many metrics each of them names, and how many tags the
/// create applies.
const CASES: &[Case] = &[
    Case {
        case: "the shortest name, and none of the optional members",
        region: "us-east-1",
        name: "a",
        description: None,
        required_metrics: &[],
        tags: &[],
    },
    Case {
        case: "a described leaderboard with one criterion and one tag",
        region: "us-west-2",
        name: "team-alpha-eval-2026",
        description: Some("Ranks the alpha team's candidate models."),
        required_metrics: &[("accuracy", &["exact_match", "f1"])],
        tags: &[("owner", "alpha")],
    },
    Case {
        case: "the longest name, an empty description and several criteria",
        region: "eu-west-1",
        name: LONGEST_NAME,
        // `LeaderboardDescription`'s length is ..1024, so the empty string is a description
        // the model admits and must round-trip as sent rather than as a missing member.
        description: Some(""),
        required_metrics: &[
            ("safety", &["toxicity"]),
            ("quality", &["bleu", "rouge", "meteor"]),
        ],
        tags: &[("env", "prod"), ("team", "alpha")],
    },
    Case {
        case: "a name of digits only, punctuation in the description, no tags",
        region: "ap-southeast-2",
        name: "20261222",
        description: Some("Latency — p50/p90/p99 (ms), per the team's runbook."),
        required_metrics: &[("latency", &["p50", "p90", "p99"])],
        tags: &[],
    },
];

/// The ARN form every leaderboard carries.
fn leaderboard_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:leaderboard/{name}")
}

/// The `RequiredMetrics` list `case` sends, as the wire shape.
fn required_metrics(case: &Case) -> Vec<Value> {
    case.required_metrics
        .iter()
        .map(|(criterion, metrics)| json!({ "CriterionName": criterion, "MetricNames": metrics }))
        .collect()
}

/// The `Tags` list `case` sends, as the wire shape.
fn tags(case: &Case) -> Vec<Value> {
    case.tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect()
}

/// The `CreateLeaderboard` body for `case` and `leaderboard_type`, carrying ONLY the members
/// the case names so an absent member is really absent on the wire.
fn create_body(case: &Case, leaderboard_type: &str) -> Value {
    let mut body = json!({ "Name": case.name, "Type": leaderboard_type });
    if let Some(description) = case.description {
        body["Description"] = json!(description);
    }
    if !case.required_metrics.is_empty() {
        body["RequiredMetrics"] = json!(required_metrics(case));
    }
    if !case.tags.is_empty() {
        body["Tags"] = json!(tags(case));
    }
    body
}

/// Call `target` in `region` and require a 200, returning the parsed output.
async fn ok_in(emulator: &Emulator, region: &str, target: &str, body: &Value) -> Value {
    let (status, parsed) = emulator.call_in(region, target, body).await;
    assert_eq!(
        status, 200,
        "case {region} {target} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// The instant the store holds as `arn`'s creation time, as the epoch seconds a wire
/// timestamp carries.
fn stored_creation_time(emulator: &Emulator, arn: &str) -> f64 {
    let store = state::service_state(&*emulator.engine)
        .expect("the service is mounted on the shared in-memory engine");
    let guard = store.lock();
    let leaderboard = guard
        .leaderboards
        .get(arn)
        .unwrap_or_else(|| panic!("the create stored a leaderboard under {arn}"));
    epoch_seconds(leaderboard.creation_time)
}

/// How many leaderboards the store holds.
fn stored_count(emulator: &Emulator) -> usize {
    let store = state::service_state(&*emulator.engine)
        .expect("the service is mounted on the shared in-memory engine");
    let count = store.lock().leaderboards.len();
    count
}

/// RULE: a create stores the leaderboard it was asked for under the ARN it answers, and
/// `GetLeaderboard` of the Region that minted it replays every member as stored — for every
/// `LeaderboardType` the model declares and every row of [`CASES`].
#[tokio::test]
async fn a_created_leaderboard_round_trips_through_get_for_every_request_shape() {
    assert_eq!(
        LONGEST_NAME.len(),
        NAME_MAX_LEN,
        "case the longest name: the row must sit at the modelled maximum, got {}",
        LONGEST_NAME.len()
    );
    for leaderboard_type in LEADERBOARD_TYPE_VALUES {
        // One emulator per type, so each row's name is free in its Region whichever type it
        // is created under.
        let emulator = Emulator::new();
        for case in CASES {
            let label = format!("{} as {leaderboard_type}", case.case);
            let created = ok_in(
                &emulator,
                case.region,
                "CreateLeaderboard",
                &create_body(case, leaderboard_type),
            )
            .await;
            let expected_arn = leaderboard_arn(case.region, case.name);
            assert_eq!(
                str_field(&created, "Arn"),
                expected_arn,
                "case {label:?}: expected the ARN {expected_arn}, got {created}"
            );

            let read = ok_in(
                &emulator,
                case.region,
                "GetLeaderboard",
                &json!({ "Arn": expected_arn }),
            )
            .await;
            assert_eq!(
                str_field(&read, "Arn"),
                expected_arn,
                "case {label:?}: expected the ARN {expected_arn} read back, got {read}"
            );
            assert_eq!(
                str_field(&read, "Name"),
                case.name,
                "case {label:?}: expected the name {:?}, got {read}",
                case.name
            );
            assert_eq!(
                str_field(&read, "Type"),
                *leaderboard_type,
                "case {label:?}: expected the type {leaderboard_type}, got {read}"
            );
            assert_eq!(
                read.get("Description").and_then(Value::as_str),
                case.description,
                "case {label:?}: expected the description {:?}, got {read}",
                case.description
            );
            let reported_metrics = read
                .get("RequiredMetrics")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                reported_metrics,
                required_metrics(case),
                "case {label:?}: expected the required metrics as sent, got {read}"
            );
            assert!(
                case.required_metrics.is_empty() == read.get("RequiredMetrics").is_none(),
                "case {label:?}: a create naming no required metrics must report no member at \
                 all, and one that named them must report them, got {read}"
            );
            // "GetLeaderboard doesn't return this field" (`GetLeaderboardResponse$Tags`).
            assert!(
                read.get("Tags").is_none(),
                "case {label:?}: GetLeaderboard must report no Tags member, got {read}"
            );
            // The reported creation instant is the one the store holds, so it is a property of
            // the leaderboard rather than of the read. Compared to the microsecond, which is
            // the precision a wire timestamp carries.
            let reported_creation = read
                .get("CreationTime")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("case {label:?}: expected a CreationTime in {read}"));
            let stored_creation = stored_creation_time(&emulator, &expected_arn);
            assert!(
                (reported_creation - stored_creation).abs() < TIMESTAMP_PRECISION,
                "case {label:?}: expected the stored creation instant {stored_creation}, got \
                 {reported_creation}"
            );

            // A read changes nothing a later caller sees: the second read answers the first.
            let again = ok_in(
                &emulator,
                case.region,
                "GetLeaderboard",
                &json!({ "Arn": expected_arn }),
            )
            .await;
            assert_eq!(
                again, read,
                "case {label:?}: a second read must answer exactly what the first did"
            );

            // The name is unique IN A REGION, and the ARN carries the Region: a reader signing
            // for another one holds no leaderboard under this ARN.
            let elsewhere = if case.region == "us-east-2" {
                "us-east-1"
            } else {
                "us-east-2"
            };
            let (status, body) = emulator
                .call_in(elsewhere, "GetLeaderboard", &json!({ "Arn": expected_arn }))
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFound"),
                "case {label:?}: a reader signing for {elsewhere} must find no leaderboard, got \
                 {status} with {body}"
            );
            assert_eq!(
                message(&body),
                format!("Leaderboard '{expected_arn}' does not exist."),
                "case {label:?}: the refusal must name the ARN the request carried"
            );
        }
    }
}

/// RULE: "if a leaderboard with the same name already exists, CreateLeaderboard returns a
/// ResourceAlreadyExists error" — the stored leaderboard survives the refusal, and the same
/// name in another Region is free, because the name is unique per account IN A REGION.
#[tokio::test]
async fn a_name_already_held_in_the_region_is_refused_and_the_stored_leaderboard_survives() {
    let emulator = Emulator::new();
    for case in CASES {
        let label = case.case;
        let first = ok_in(
            &emulator,
            case.region,
            "CreateLeaderboard",
            &create_body(case, LEADERBOARD_TYPE_VALUES[0]),
        )
        .await;
        let arn = str_field(&first, "Arn");

        // A second create of that name, asking for something else: refused, and nothing it
        // asked for replaces what is stored.
        let mut second = create_body(case, LEADERBOARD_TYPE_VALUES[0]);
        second["Description"] = json!("a description the refused create asked for");
        let (status, body) = emulator
            .call_in(case.region, "CreateLeaderboard", &second)
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceAlreadyExists"),
            "case {label:?}: expected a 400 ResourceAlreadyExists, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!("A leaderboard named {} already exists.", case.name),
            "case {label:?}: the refusal must name the leaderboard the request asked for"
        );
        let read = ok_in(&emulator, case.region, "GetLeaderboard", &json!({ "Arn": arn })).await;
        assert_eq!(
            read.get("Description").and_then(Value::as_str),
            case.description,
            "case {label:?}: the stored leaderboard must survive the refusal, got {read}"
        );

        // The SAME name in another Region names another leaderboard, with its own ARN.
        let elsewhere = "ca-central-1";
        let other = ok_in(
            &emulator,
            elsewhere,
            "CreateLeaderboard",
            &create_body(case, LEADERBOARD_TYPE_VALUES[0]),
        )
        .await;
        assert_eq!(
            str_field(&other, "Arn"),
            leaderboard_arn(elsewhere, case.name),
            "case {label:?}: the same name in {elsewhere} must mint that Region's ARN, got \
             {other}"
        );
    }
}

/// RULE: an idempotency token identifies one CALL, so a retry presenting it answers the ARN
/// that call minted and adds no second leaderboard, while the same token asking for a
/// different name is a different request — refused with the modelled `ConflictException`, with
/// nothing stored for it.
#[tokio::test]
async fn a_retried_client_token_answers_the_first_arn_and_mints_nothing_further() {
    let emulator = Emulator::new();
    // The rows differ in what the retry CHANGES beside the token: nothing at all, a member the
    // record does not key on, and the name itself.
    let token = "client-token-1";
    let mut body = create_body(&CASES[1], LEADERBOARD_TYPE_VALUES[0]);
    body["ClientToken"] = json!(token);
    let first = ok_in(&emulator, CASES[1].region, "CreateLeaderboard", &body).await;
    let minted = str_field(&first, "Arn");
    let after_first = stored_count(&emulator);

    for (case, retry) in [
        ("a retry of the same request", body.clone()),
        ("a retry that adds a tag", {
            let mut retried = body.clone();
            retried["Tags"] = json!([{ "Key": "added", "Value": "on-the-retry" }]);
            retried
        }),
    ] {
        let retried = ok_in(&emulator, CASES[1].region, "CreateLeaderboard", &retry).await;
        assert_eq!(
            str_field(&retried, "Arn"),
            minted,
            "case {case:?}: expected the ARN the first call minted, got {retried}"
        );
        assert_eq!(
            stored_count(&emulator),
            after_first,
            "case {case:?}: a retry must add no second leaderboard"
        );
    }

    // The same token for another name asks for something else, so it conflicts.
    let mut renamed = body.clone();
    renamed["Name"] = json!("another-leaderboard");
    let (status, refusal) = emulator
        .call_in(CASES[1].region, "CreateLeaderboard", &renamed)
        .await;
    assert_eq!(
        (status, error_code(&refusal).as_str()),
        (400, "ConflictException"),
        "case a token spent on another leaderboard: expected a 400 ConflictException, got \
         {status} with {refusal}"
    );
    assert!(
        message(&refusal).contains("different request parameters"),
        "case a token spent on another leaderboard: the refusal must state the rule, got {:?}",
        message(&refusal)
    );
    let (missing_status, missing) = emulator
        .call_in(
            CASES[1].region,
            "GetLeaderboard",
            &json!({ "Arn": leaderboard_arn(CASES[1].region, "another-leaderboard") }),
        )
        .await;
    assert_eq!(
        (missing_status, error_code(&missing).as_str()),
        (400, "ResourceNotFound"),
        "case a token spent on another leaderboard: the refused create must store nothing, got \
         {missing}"
    );
    assert_eq!(
        stored_count(&emulator),
        after_first,
        "case a token spent on another leaderboard: nothing further may be stored"
    );
}

/// RULE: a leaderboard's tags are read through the tag path ("to get the tags of a
/// leaderboard, use ListTags"), so the set a create carried is what `ListTags` reports for its
/// ARN — and an ARN this account holds no leaderboard under is refused there with the family's
/// own not-found sentence.
#[tokio::test]
async fn the_tag_path_reaches_a_leaderboards_tags() {
    let emulator = Emulator::new();
    for case in CASES {
        let label = case.case;
        let created = ok_in(
            &emulator,
            case.region,
            "CreateLeaderboard",
            &create_body(case, LEADERBOARD_TYPE_VALUES[0]),
        )
        .await;
        let arn = str_field(&created, "Arn");
        let listed = ok_in(
            &emulator,
            case.region,
            "ListTags",
            &json!({ "ResourceArn": arn }),
        )
        .await;
        assert_eq!(
            listed
                .get("Tags")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            tags(case),
            "case {label:?}: expected the tag set the create carried, got {listed}"
        );
    }

    // An ARN of the family that names no leaderboard of this account: the tag path answers the
    // family's own sentence over the ARN the request carried.
    let unheld = leaderboard_arn("us-east-1", "no-such-leaderboard");
    let (status, body) = emulator
        .call_in("us-east-1", "ListTags", &json!({ "ResourceArn": unheld }))
        .await;
    assert_eq!(
        status, 400,
        "case an untaken leaderboard ARN: expected a 400, got {status} with {body}"
    );
    assert_eq!(
        message(&body),
        format!("Leaderboard '{unheld}' does not exist."),
        "case an untaken leaderboard ARN: the tag path must answer the family's own sentence"
    );
}
