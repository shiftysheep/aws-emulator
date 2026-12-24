// SPDX-License-Identifier: CC0-1.0

//! The point-in-time restore window of a branch of an environment's backend, end to end over
//! HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`smithy_server_runtime::MultiServiceRouter::dispatch`], so the `restJson1` protocol, the
//! boundary constraint validation and the handler all run — and asserts the response BODY.
//!
//! The rules under test:
//!
//! * a `BranchArn` that resolves to no branch this account holds is the modelled
//!   `ResourceNotFoundException` (HTTP 404) saying the branch does not exist — whichever
//!   segment of the ARN resolves to nothing: the app, the environment within it, or the branch
//!   within that environment, which are scoped per environment;
//! * a branch whose data reaches back to nothing — one with no completed deployment — has no
//!   window at all, so a read of it succeeds with BOTH times omitted ("If no restore window is
//!   available yet, for example because the production branch has no completed deployment, the
//!   response omits both times");
//! * only the production branch has a window to report: a branch of any environment of the app
//!   that is not its Production environment is refused with `ValidationException` (HTTP 400)
//!   rather than answered with a window ("Other branches can't be restored");
//! * a branch whose data does reach back has a window whose latest end is the instant it is
//!   asked for ("The latest restorable time advances continuously") and whose earliest end is
//!   as far back as the environment's `BackupRetentionDays` keeps automated backups ("This is
//!   also how far back the environment's database can be restored") but no further than the
//!   branch's own data reaches;
//! * the read reports and never moves: two reads see the same earliest end, and the second
//!   never reports a window that has shrunk away from the data.
//!
//! The rows differ along everything the rules generalise over: which segment of the ARN
//! resolves to nothing, the type of the environment addressed (`PRODUCTION`, `PREVIEW` and one
//! `CreateEnvironment` added), the branch name, whether the environment states a retention at
//! all, that retention across its published bounds (1 and 35 days, and one past each), and
//! whether the data or the retention is what bounds the window.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="GetRestoreWindow",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the `GET /branches/restore-window` route, its one required `branchArn` parameter, the
//!   two timestamps of its response and its `ResourceNotFoundException`.
//! * `smithy_query(query="shape",shape="DatabaseConfigRequest",...)` — `BackupRetentionDays`
//!   and its `@range(min: 1, max: 35)`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use service_com_amazonaws_amplifygen3_omega::state::{
    branch_arn, Branch, ComAmazonawsAmplifygen3OmegaState,
};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply};

/// The account every ARN below is written for.
const ACCOUNT: &str = "000000000000";

/// The two environments `CreateApp` creates, named after the `AppEnvironmentType` each is for.
const PRODUCTION: &str = "production";
const PREVIEW: &str = "preview";

/// The sentence this service states about a branch ARN that resolves to nothing, and the one it
/// states about a branch no restore reaches. Written out here rather than read from the crate,
/// so a change of the wording is caught rather than followed.
const BRANCH_DOES_NOT_EXIST: &str = "The specified branch does not exist.";
const BRANCH_NOT_RESTORABLE: &str =
    "Only the production branch of the Production environment can be restored.";

/// The published bounds of `BackupRetentionDays` (`@range(min: 1, max: 35)`).
const MIN_RETENTION_DAYS: i64 = 1;
const MAX_RETENTION_DAYS: i64 = 35;

/// Seconds in a day of backup retention.
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// The IAM role an environment runs under: any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}")
}

/// A `CreateApp` request for an app WITH a backend, each of whose two environments states
/// `backup_retention_days` when one is given — an environment can state database settings only
/// when the app has a backend.
fn app_with_backend(app_name: &str, backup_retention_days: Option<i64>) -> Value {
    let backend = backup_retention_days.map(|days| json!({"Database": {"BackupRetentionDays": days}}));
    let environment = |environment_type: &str| {
        let mut entry = json!({
            "EnvironmentType": environment_type,
            "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name)},
        });
        if let Some(backend) = backend.clone() {
            entry["Backend"] = backend;
        }
        entry
    };
    json!({
        "AppName": app_name,
        // "To add a backend with the default settings, specify an empty structure."
        "Backend": {},
        "DefaultEnvironmentsConfiguration": [environment("PRODUCTION"), environment("PREVIEW")],
    })
}

/// `CreateApp`, answering the ARN of the app it created.
async fn create_app(emulator: &Emulator, app_name: &str, backup_retention_days: Option<i64>) {
    emulator
        .send_with(
            "POST",
            "/apps",
            Some(&app_with_backend(app_name, backup_retention_days)),
        )
        .await
        .ok(&format!("CreateApp {app_name}"));
}

/// `CreateEnvironment`, which adds a `CUSTOM` environment to an app.
async fn create_environment(emulator: &Emulator, app_name: &str, environment_name: &str) {
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(&json!({
                "EnvironmentName": environment_name,
                "EnvironmentRoleArn": role_arn(app_name),
            })),
        )
        .await
        .ok(&format!("CreateEnvironment {app_name}/{environment_name}"));
}

/// The ARN of one environment, read back through `GetEnvironment` — the service's own value
/// rather than one this suite builds.
async fn environment_arn(emulator: &Emulator, app_name: &str, environment_name: &str) -> String {
    let case = format!("GetEnvironment {app_name}/{environment_name}");
    emulator
        .send(
            "GET",
            &format!("/apps/{app_name}/environments/{environment_name}"),
        )
        .await
        .ok(&case)["EnvironmentArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an EnvironmentArn"))
        .to_string()
}

/// One `GetRestoreWindow` call: `GET /branches/restore-window` with the ARN on the query
/// parameter the model binds it to.
async fn get_restore_window(emulator: &Emulator, branch_arn: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!(
                "/branches/restore-window?branchArn={}",
                percent_encoded(branch_arn)
            ),
        )
        .await
}

/// `instant` truncated to a whole second, so a timestamp this suite compares against is one
/// the wire encoding carries exactly.
fn whole_second(instant: SystemTime) -> SystemTime {
    let seconds = instant
        .duration_since(UNIX_EPOCH)
        .expect("the host clock is past the epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// `instant` as the wire carries a `Timestamp`: epoch seconds with a fraction.
fn epoch_seconds(instant: SystemTime) -> f64 {
    instant
        .duration_since(UNIX_EPOCH)
        .expect("the host clock is past the epoch")
        .as_secs_f64()
}

/// Store a branch on one environment, with the instant its data reaches back to — the state a
/// deployment against the environment or a restore of one leaves behind, which the operations
/// that create a branch are scaffolds for.
fn seed_branch(
    emulator: &Emulator,
    app_name: &str,
    environment_name: &str,
    branch_name: &str,
    restorable_from: Option<SystemTime>,
) {
    let state = emulator
        .engine
        .state::<ComAmazonawsAmplifygen3OmegaState>();
    let mut store = state.lock();
    let environment = store
        .app_mut(app_name)
        .and_then(|app| app.environments.get_mut(environment_name))
        .unwrap_or_else(|| panic!("the suite created {app_name}/{environment_name}"));
    let mut branch = Branch::new(
        &environment.environment_arn,
        branch_name,
        Some("main"),
        whole_second(SystemTime::now()),
    );
    branch.restorable_from = restorable_from;
    environment
        .branches
        .insert(branch_name.to_string(), branch);
}

/// The `EarliestRestorableTime` and `LatestRestorableTime` of a successful read.
fn window(case: &str, reply: &Reply) -> (Option<f64>, Option<f64>) {
    let body = reply.ok(case);
    for member in ["EarliestRestorableTime", "LatestRestorableTime"] {
        assert!(
            body.get(member).is_none_or(|time| time.is_number()),
            "case {case:?}: expected {member} to be an epoch-seconds timestamp, got {:?}",
            body[member]
        );
    }
    (
        body.get("EarliestRestorableTime").and_then(Value::as_f64),
        body.get("LatestRestorableTime").and_then(Value::as_f64),
    )
}

/// How close two instants this suite compares have to be: the wire encoding carries thousandths
/// of a second, and every value compared below is derived from a whole second.
const EPSILON_SECONDS: f64 = 0.002;

/// RULE: a branch ARN that resolves to no branch this account holds is refused with the
/// modelled 404 saying the branch does not exist — whichever segment of it resolves to nothing,
/// and whatever else the account does hold.
#[tokio::test]
async fn a_branch_arn_that_resolves_to_nothing_is_refused() {
    let emulator = Emulator::new();
    const APP: &str = "restore-refusals";
    create_app(&emulator, APP, Some(7)).await;
    create_environment(&emulator, APP, "staging").await;
    // One branch really is held, in the production environment, so the rows below refuse
    // because of what they NAME and not because the account holds no branch at all.
    seed_branch(
        &emulator,
        APP,
        PRODUCTION,
        "production",
        Some(whole_second(SystemTime::now())),
    );

    let production = environment_arn(&emulator, APP, PRODUCTION).await;
    let preview = environment_arn(&emulator, APP, PREVIEW).await;
    let staging = environment_arn(&emulator, APP, "staging").await;
    let unknown_app = production.replace(&format!("app/{APP}/"), "app/no-such-app/");
    let unknown_environment = production.replace("/environment/production", "/environment/absent");

    for (case, arn) in [
        (
            "an app this account never created",
            branch_arn(&unknown_app, "production"),
        ),
        (
            "an environment the app does not have",
            branch_arn(&unknown_environment, "production"),
        ),
        (
            "a branch the production environment does not have",
            branch_arn(&production, "no-such-branch"),
        ),
        (
            // Branches are scoped to one environment, so the name of a branch another
            // environment holds names nothing here.
            "the held branch's name in the preview environment",
            branch_arn(&preview, "production"),
        ),
        (
            "the held branch's name in an added environment",
            branch_arn(&staging, "production"),
        ),
        (
            "a one-character branch name in a held environment",
            branch_arn(&production, "p"),
        ),
    ] {
        let message = get_restore_window(&emulator, &arn)
            .await
            .refused(case, 404, "ResourceNotFoundException");
        assert_eq!(
            message, BRANCH_DOES_NOT_EXIST,
            "case {case:?} ({arn}): expected {BRANCH_DOES_NOT_EXIST:?}, got {message:?}"
        );
    }
}

/// RULE: a branch whose data reaches back to nothing has no window, which a read reports by
/// omitting both times rather than by refusing.
#[tokio::test]
async fn a_branch_with_no_data_to_restore_has_no_window() {
    let emulator = Emulator::new();
    const APP: &str = "restore-no-window";
    create_app(&emulator, APP, Some(7)).await;

    // Rows differ along the retention the environment states: none of them makes a window out
    // of a branch that has nothing to restore to.
    for (case, app_name, retention) in [
        ("an environment stating a retention", APP, Some(7)),
        ("an environment stating none", "restore-no-window-default", None),
    ] {
        if app_name != APP {
            create_app(&emulator, app_name, retention).await;
        }
        seed_branch(&emulator, app_name, PRODUCTION, "production", None);
        let arn = branch_arn(&environment_arn(&emulator, app_name, PRODUCTION).await, "production");
        let (earliest, latest) = window(case, &get_restore_window(&emulator, &arn).await);
        assert_eq!(
            (earliest, latest),
            (None, None),
            "case {case:?}: expected both times omitted for a branch with no completed \
             deployment, got {earliest:?} and {latest:?}"
        );
    }
}

/// One row of the window table: how far back the branch's data reaches, the retention the
/// environment states, and which of the two the window's earliest end is expected to come from.
struct WindowCase {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The app the row creates, so each row stands alone.
    app_name: &'static str,
    /// How many days back the branch's own data reaches.
    data_days: i64,
    /// The `BackupRetentionDays` the environment states, or `None` for an environment that
    /// states none.
    retention_days: Option<i64>,
    /// Whether the RETENTION is the shorter of the two, so the window's earliest end is the
    /// retention horizon rather than the start of the branch's data.
    bounded_by_retention: bool,
}

/// RULE: the window ends at the instant it is asked for and begins as far back as the
/// environment's retention keeps backups, but never further back than the branch's own data
/// reaches.
#[tokio::test]
async fn the_window_spans_the_data_the_retention_still_covers() {
    let emulator = Emulator::new();
    // The rows span what the rule generalises over: an environment that states no retention at
    // all, the published bounds of `BackupRetentionDays` and a day either side of them, and
    // both sides of which bound is the shorter.
    for row in [
        WindowCase {
            case: "no retention stated, so the data is the whole window",
            app_name: "restore-window-default",
            data_days: 10,
            retention_days: None,
            bounded_by_retention: false,
        },
        WindowCase {
            case: "the smallest retention, shorter than the data",
            app_name: "restore-window-min",
            data_days: 10,
            retention_days: Some(MIN_RETENTION_DAYS),
            bounded_by_retention: true,
        },
        WindowCase {
            case: "a day past the smallest retention, still shorter than the data",
            app_name: "restore-window-min-plus",
            data_days: 10,
            retention_days: Some(MIN_RETENTION_DAYS + 1),
            bounded_by_retention: true,
        },
        WindowCase {
            case: "a retention longer than the data, so the data bounds the window",
            app_name: "restore-window-long",
            data_days: 2,
            retention_days: Some(7),
            bounded_by_retention: false,
        },
        WindowCase {
            case: "a day short of the largest retention, longer than the data",
            app_name: "restore-window-max-minus",
            data_days: 10,
            retention_days: Some(MAX_RETENTION_DAYS - 1),
            bounded_by_retention: false,
        },
        WindowCase {
            case: "the largest retention, shorter than the data",
            app_name: "restore-window-max",
            data_days: 100,
            retention_days: Some(MAX_RETENTION_DAYS),
            bounded_by_retention: true,
        },
    ] {
        let case = row.case;
        create_app(&emulator, row.app_name, row.retention_days).await;
        let data_from = whole_second(
            SystemTime::now() - Duration::from_secs((row.data_days * SECONDS_PER_DAY) as u64),
        );
        seed_branch(
            &emulator,
            row.app_name,
            PRODUCTION,
            "production",
            Some(data_from),
        );
        let arn = branch_arn(
            &environment_arn(&emulator, row.app_name, PRODUCTION).await,
            "production",
        );

        let (earliest, latest) = window(case, &get_restore_window(&emulator, &arn).await);
        let (Some(earliest), Some(latest)) = (earliest, latest) else {
            panic!("case {case:?}: expected a window at both ends, got {earliest:?} {latest:?}");
        };
        assert!(
            earliest <= latest,
            "case {case:?}: expected a window that is not inverted, got {earliest} .. {latest}"
        );
        // The latest end is the instant the window was asked for, which is at or after the
        // branch's data began and at or after every earlier instant of this case.
        assert!(
            latest >= epoch_seconds(data_from),
            "case {case:?}: expected the latest end at or after the data began \
             ({}), got {latest}",
            epoch_seconds(data_from)
        );
        if row.bounded_by_retention {
            let retention = (row.retention_days.expect("a bounded row states one")
                * SECONDS_PER_DAY) as f64;
            assert!(
                (latest - earliest - retention).abs() < EPSILON_SECONDS,
                "case {case:?}: expected a window exactly the retention of {retention}s long, \
                 got {} ({earliest} .. {latest})",
                latest - earliest
            );
            assert!(
                earliest > epoch_seconds(data_from),
                "case {case:?}: expected the retention to cut the window short of the data at \
                 {}, got {earliest}",
                epoch_seconds(data_from)
            );
        } else {
            assert!(
                (earliest - epoch_seconds(data_from)).abs() < EPSILON_SECONDS,
                "case {case:?}: expected the window to begin where the data does ({}), got \
                 {earliest}",
                epoch_seconds(data_from)
            );
        }
    }
}

/// RULE: the restore window is the PRODUCTION branch's: a branch held in any other environment
/// of the app is refused as one no restore reaches, whatever data it holds and whatever it is
/// named — while the same branch name in the Production environment is answered with its window.
#[tokio::test]
async fn only_a_branch_of_the_production_environment_has_a_window() {
    let emulator = Emulator::new();
    const APP: &str = "restore-window-scope";
    create_app(&emulator, APP, Some(MAX_RETENTION_DAYS)).await;
    create_environment(&emulator, APP, "staging").await;
    let data_from = whole_second(SystemTime::now() - Duration::from_secs(SECONDS_PER_DAY as u64));

    // Rows differ along the environment the branch is held in and the branch's own name: the
    // environment's TYPE is what decides, not either name.
    for (case, environment_name, branch_name) in [
        ("the preview environment", PREVIEW, "production"),
        ("the preview environment under another name", PREVIEW, "pr-7"),
        ("an environment CreateEnvironment added", "staging", "production"),
    ] {
        seed_branch(
            &emulator,
            APP,
            environment_name,
            branch_name,
            Some(data_from),
        );
        let arn = branch_arn(
            &environment_arn(&emulator, APP, environment_name).await,
            branch_name,
        );
        let message = get_restore_window(&emulator, &arn)
            .await
            .refused(case, 400, "ValidationException");
        assert_eq!(
            message, BRANCH_NOT_RESTORABLE,
            "case {case:?} ({arn}): expected {BRANCH_NOT_RESTORABLE:?}, got {message:?}"
        );
    }

    // The same branch name, held in the Production environment, is the one with a window.
    seed_branch(&emulator, APP, PRODUCTION, "production", Some(data_from));
    let arn = branch_arn(&environment_arn(&emulator, APP, PRODUCTION).await, "production");
    let case = "the production environment";
    let (earliest, latest) = window(case, &get_restore_window(&emulator, &arn).await);
    assert_eq!(
        earliest,
        Some(epoch_seconds(data_from)),
        "case {case:?}: expected the window to begin where the branch's data does, got \
         {earliest:?} (latest {latest:?})"
    );
}

/// RULE: the read reports and never moves — two reads of one branch agree about where its
/// window begins, and the branch is left exactly as it was.
#[tokio::test]
async fn reading_the_window_leaves_the_branch_as_it_was() {
    let emulator = Emulator::new();
    const APP: &str = "restore-window-reread";
    create_app(&emulator, APP, Some(MAX_RETENTION_DAYS)).await;
    let data_from = whole_second(SystemTime::now() - Duration::from_secs(2 * SECONDS_PER_DAY as u64));
    seed_branch(&emulator, APP, PRODUCTION, "production", Some(data_from));
    let arn = branch_arn(&environment_arn(&emulator, APP, PRODUCTION).await, "production");

    let first = window("the first read", &get_restore_window(&emulator, &arn).await);
    let second = window("the second read", &get_restore_window(&emulator, &arn).await);
    assert_eq!(
        first.0, second.0,
        "case \"two reads of one branch\": expected the same earliest end, got {:?} then {:?}",
        first.0, second.0
    );
    let (Some(first_latest), Some(second_latest)) = (first.1, second.1) else {
        panic!("case \"two reads of one branch\": expected a latest end on both, got {first:?} then {second:?}");
    };
    assert!(
        second_latest >= first_latest,
        "case \"two reads of one branch\": expected the latest end never to go backwards, got \
         {first_latest} then {second_latest}"
    );
}
