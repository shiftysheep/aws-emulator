// SPDX-License-Identifier: CC0-1.0

//! What the SOURCE-ACTION and INVENTORY surfaces answer a client's first request after its
//! onboarding call — nothing else made on the emulator ahead of it — end to end over HTTP.
//!
//! THE RULE UNDER TEST: whether Application Migration Service is initialized in an account is a
//! fact about that ACCOUNT, and an `InitializeService` call that concluded is what records it
//! here; so every operation whose model
//! declares `UninitializedAccountException` answers a request acting on that account by the
//! operation's OWN contract from the client's first call after it — a create mints its record and
//! answers
//! the modelled success status with the members the request supplied, a `@paginated` read answers
//! HTTP 200 with `items` present as a list (the empty list while the account holds nothing the
//! request selects, and no `nextToken` after it), and a task starter answers the modelled 202 with
//! the task it started. That account refusal (HTTP 400, the shape in the `x-amzn-errortype` header
//! and in the body's `__type`, and the one fixed sentence) is the answer for an account this
//! service holds no initialization of: a linked account an `accountID` member names, and the
//! account the request is signed for while nothing recorded its onboarding.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (a create,
//! a `@paginated` read, the two inventory task starters), WHICH success status its model states
//! (201, 200, 202), both published bounds of the `timeoutSeconds` range and values between them
//! and none at all, every `RemoteSourceActionOperatingSystem` value including the one the answered
//! member cannot spell, the FORM of the request (a description, tags, a filter matching nothing,
//! an empty filter, a page size, the destination's owner, an idempotency token, the account named
//! explicitly or left to the signature).
//!
//! What this suite adds to its siblings: `remote_source_actions.rs` and `inventory_export.rs` /
//! `inventory_import.rs` drive these flows over longer sequences, and
//! `the_gated_surface_answers_a_first_request.rs` spans the application, source-server and
//! connector families; the rows here are the source-action and inventory surfaces read as ONE
//! table from the position every client of this emulator starts its work in. Every assertion goes through
//! the router's `dispatch`, so it exercises the same restJson1 deserialize → handle → serialize
//! path a client drives, and what a create or a task start wrote is read back through this
//! service's own listings. The harness (`Imports`, which mounts the object store beside this
//! service) is the one `inventory_import.rs` defines.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS;

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::inventory_export::is_export_id;
use crate::inventory_import::{is_import_id, Imports, BUCKET};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;

/// The refusal a request acting on the account this emulator serves must never be answered with,
/// the status the model states for it (`smithy_query(query="operation",
/// operation="CreateRemoteSourceAction,ListRemoteSourceActionJobs,StartExport,StartImport")`:
/// `UninitializedAccountException`, `httpError` 400) and the one fixed sentence this service
/// words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The published bounds of the script timeout
/// (`smithy_query(query="operation",operation="CreateRemoteSourceAction")`:
/// `RemoteSourceActionTimeoutSeconds`, range 60..5400).
const TIMEOUT_MIN: i64 = 60;
const TIMEOUT_MAX: i64 = 5400;

/// The key every inventory row points an import at. `.csv`, as the modelled `S3Key` pattern
/// (`^[^\x00]{1,1020}\.csv$`) requires of an import source.
const SHEET_KEY: &str = "inventory/first-request.csv";

/// The sheet staged under [`SHEET_KEY`], in the import template's own headings.
const SHEET: &str = "mgn:wave:name,mgn:app:name\ncutover-wave,billing\n";

/// One gated call of this surface: the case, the operation, the request, the status the
/// operation's own model states for a served answer, whether its answer carries a `@paginated`
/// page, and whether its model carries an `accountID` member at all — only such an operation can
/// be asked about an account other than the one the request is signed for.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    served_status: u16,
    pages: bool,
    addresses_an_account: bool,
}

/// The source-action creates this suite spans, as (case, request without its account member):
/// both published bounds of the timeout range, values between them and no timeout at all, every
/// `RemoteSourceActionOperatingSystem` value and none, a description at both ends of its modelled
/// length, and the tag count (none, one, several).
///
/// Every `ssmParameterName` is under the prefix the service manages
/// (`remote_source_action_parameter_prefix.rs` holds that rule), so what decides the answer is the
/// account's record and the operation's own contract and nothing else.
fn creates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "windows at the upper bound of the timeout range",
            json!({
                "name": "patch level check",
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn.patch-level_check"),
                "timeoutSeconds": TIMEOUT_MAX,
                "operatingSystem": "windows",
            }),
        ),
        (
            "linux at the lower bound of the timeout range, with a description",
            json!({
                "name": "collect-inventory",
                "description": "collects the source environment inventory",
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
                "timeoutSeconds": TIMEOUT_MIN,
                "operatingSystem": "linux",
            }),
        ),
        (
            "linux inside the range, with tags and an empty description",
            json!({
                "name": "a",
                "description": "",
                "ssmParameterName": MANAGED_PREFIX,
                "timeoutSeconds": 300,
                "operatingSystem": "linux",
                "tags": {"env": "prod", "team": "migration"},
            }),
        ),
        (
            "no operating system and a timeout inside the range",
            json!({
                "name": "n".repeat(256),
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-second-script"),
                "timeoutSeconds": 1800,
            }),
        ),
        (
            "both operating systems — the value the answered member cannot spell — and no \
             timeout at all",
            json!({
                "name": "run  everywhere",
                "description": "d".repeat(600),
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-everywhere"),
                "operatingSystem": "all",
                "tags": {"env": "dev"},
            }),
        ),
    ]
}

/// Every gated call of this surface, with `account` named in the `accountID` member of each
/// operation that models one.
fn gated_calls(account: Option<&str>) -> Vec<GatedCall> {
    let scoped = |mut body: Value, addresses_an_account: bool| -> Value {
        if let (Some(account), true) = (account, addresses_an_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    let mut rows: Vec<GatedCall> = creates()
        .into_iter()
        .map(|(case, body)| GatedCall {
            case,
            operation: "CreateRemoteSourceAction",
            body: scoped(body, true),
            served_status: 201,
            pages: false,
            addresses_an_account: true,
        })
        .collect();
    rows.extend([
        GatedCall {
            case: "ListRemoteSourceActionJobs, no members",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(json!({}), true),
            served_status: 200,
            pages: true,
            addresses_an_account: true,
        },
        GatedCall {
            // The filter member is the model's
            // (`smithy_query(query="shape",shape="ListRemoteSourceActionJobsRequestFilters")`:
            // `remoteSourceActionJobIDs`); a filter matching no job is not an error.
            case: "ListRemoteSourceActionJobs, a filter naming a job nothing holds",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(
                json!({"filters": {"remoteSourceActionJobIDs": ["rsajob-00000000000000000"]}}),
                true,
            ),
            served_status: 200,
            pages: true,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListRemoteSourceActionJobs, an empty filter and a page size",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(
                json!({"filters": {"remoteSourceActionJobIDs": []}, "maxResults": 5}),
                true,
            ),
            served_status: 200,
            pages: true,
            addresses_an_account: true,
        },
        GatedCall {
            // `StartExport` models no `accountID` member, so it acts on the account the request
            // is signed for.
            case: "StartExport, a destination key only",
            operation: "StartExport",
            body: json!({"s3Bucket": BUCKET, "s3Key": "exports/plan.csv"}),
            served_status: 202,
            pages: false,
            addresses_an_account: false,
        },
        GatedCall {
            case: "StartExport, the caller's own account as the destination's owner, with tags",
            operation: "StartExport",
            body: json!({
                "s3Bucket": BUCKET,
                "s3Key": "exports/owned.csv",
                "s3BucketOwner": EMULATOR_ACCOUNT,
                "tags": {"env": "prod"},
            }),
            served_status: 202,
            pages: false,
            addresses_an_account: false,
        },
        GatedCall {
            case: "StartImport, the staged sheet and no optional members",
            operation: "StartImport",
            body: json!({"s3BucketSource": {"s3Bucket": BUCKET, "s3Key": SHEET_KEY}}),
            served_status: 202,
            pages: false,
            addresses_an_account: false,
        },
        GatedCall {
            case: "StartImport, an idempotency token and tags",
            operation: "StartImport",
            body: json!({
                "s3BucketSource": {
                    "s3Bucket": BUCKET,
                    "s3Key": SHEET_KEY,
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                },
                "clientToken": "the-very-first-call",
                "tags": {"team": "migration"},
            }),
            served_status: 202,
            pages: false,
            addresses_an_account: false,
        },
    ]);
    rows
}

/// A freshly started emulator with the sheet the inventory rows point at staged in it and with
/// nothing but the client's own onboarding call made on this service, so what it answers is what
/// a client's first request after that call is answered with.
async fn first_request_emulator() -> Imports {
    let emulator = Imports::fresh().await;
    emulator.stage(SHEET_KEY, SHEET).await;
    emulator.initialize().await;
    emulator
}

/// `^rsa-[0-9a-zA-Z]{17}$` — the model's `RemoteSourceActionID` pattern (`@length` 21..21).
fn is_remote_source_action_id(value: &str) -> bool {
    value.len() == 21
        && value.starts_with("rsa-")
        && value[4..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// The `operatingSystem` an answer must report for `request`: the value it named, except that the
/// value running the script on BOTH operating systems is the absence the answered member's
/// narrower type gives it (`smithy_query(query="operation",
/// operation="CreateRemoteSourceAction")`: input `^(linux|windows|all)$`, output
/// `^(linux|windows)$`).
fn reported_operating_system(request: &Value) -> Option<Value> {
    match request["operatingSystem"].as_str() {
        None | Some("all") => None,
        Some(named) => Some(json!(named)),
    }
}

/// RULE: every gated call of the source-action and inventory surfaces answers a client's first
/// request after its onboarding call by the operation's own contract — the status its model
/// states, an `items` list for a page — and never with the account refusal, because the account
/// that onboarding recorded is one the service is initialized in.
#[tokio::test]
async fn this_surface_answers_a_first_request_by_its_own_contract() {
    // The account the request names explicitly, and the account it leaves to the signature: both
    // are the account this emulator serves, so both read the same record.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for row in gated_calls(account) {
            // A fresh emulator per row with nothing called on this service: the answer below is
            // the one a client gets with its first request.
            let emulator = first_request_emulator().await;
            let (status, answer) = emulator.call(row.operation, &row.body).await;
            assert_eq!(
                status, row.served_status,
                "case {:?} / {} (accountID {account:?}): expected {} on a first request, got \
                 {status} with {answer:?}",
                row.case, row.operation, row.served_status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} / {} (accountID {account:?}): the served account must never be told to \
                 initialize itself, got {answer:?}",
                row.case,
                row.operation
            );
            if row.pages {
                assert_eq!(
                    answer["items"].as_array().map(Vec::len),
                    Some(0),
                    "case {:?} / {} (accountID {account:?}): a read whose filter matches nothing \
                     reports the empty list, got {answer:?}",
                    row.case,
                    row.operation
                );
                assert!(
                    answer["nextToken"].is_null(),
                    "case {:?} / {} (accountID {account:?}): an empty page has nothing following \
                     it, got {:?}",
                    row.case,
                    row.operation,
                    answer["nextToken"]
                );
            }
        }
    }
}

/// RULE: a source action created on a first request is BACKED BY STATE — the answer carries a
/// minted id of the modelled shape and the action's ARN, the members the request supplied (and
/// the service's own default script timeout where it supplied none), and the record this
/// service's own listing reports afterwards is that same action.
#[tokio::test]
async fn a_source_action_created_on_a_first_request_is_backed_by_state() {
    // The default the service establishes is a time the modelled member can carry.
    assert!(
        (TIMEOUT_MIN..=TIMEOUT_MAX).contains(&i64::from(
            DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS
        )),
        "the default script timeout must lie inside the modelled range {TIMEOUT_MIN}..{TIMEOUT_MAX}, \
         got {DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS}"
    );
    for (case, request) in creates() {
        let emulator = first_request_emulator().await;
        let (status, created) = emulator.call("CreateRemoteSourceAction", &request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: a create on a first request must mint its record, got {status} with \
             {created:?}"
        );

        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_remote_source_action_id(&id),
            "case {case:?}: expected a remoteSourceActionID matching ^rsa-[0-9a-zA-Z]{{17}}$, got \
             {id:?}"
        );
        assert_eq!(
            created["arn"].as_str(),
            Some(
                format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:remote-source-action/{id}")
                    .as_str()
            ),
            "case {case:?}: the ARN must name this Region, the serving account and the minted id, \
             got {:?}",
            created["arn"]
        );
        for echoed in ["name", "description", "ssmParameterName"] {
            assert_eq!(
                created.get(echoed).cloned(),
                request.get(echoed).cloned(),
                "case {case:?}: {echoed} must be the value the request supplied, got {:?}",
                created.get(echoed)
            );
        }
        let expected_timeout = request["timeoutSeconds"]
            .as_i64()
            .unwrap_or(i64::from(DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS));
        assert_eq!(
            created["timeoutSeconds"].as_i64(),
            Some(expected_timeout),
            "case {case:?}: expected timeoutSeconds {expected_timeout}, got {:?}",
            created["timeoutSeconds"]
        );
        assert_eq!(
            created.get("operatingSystem").cloned(),
            reported_operating_system(&request),
            "case {case:?}: operatingSystem must be reported in the answered member's narrower \
             type, got {:?}",
            created.get("operatingSystem")
        );
        // The create states the tags it was asked for, so one that asked for none carries no
        // `tags` member at all.
        assert_eq!(
            created.get("tags").cloned(),
            request.get("tags").cloned(),
            "case {case:?}: tags must be the tags the request asked for, got {:?}",
            created.get("tags")
        );

        // The listing reports that same action — with the stored action's tag container, the
        // empty map for an action carrying none.
        let (status, listed) = emulator
            .call("ListRemoteSourceActions", &json!({}))
            .await;
        let mut expected = created.clone();
        expected["tags"] = request.get("tags").cloned().unwrap_or_else(|| json!({}));
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::as_slice)),
            (200, Some([expected].as_slice())),
            "case {case:?}: the listing must report the action the create minted, got {status} \
             with {listed:?}"
        );
    }
}

/// RULE: an inventory task started on a first request is BACKED BY STATE — the answer carries a
/// task with a minted id of the modelled shape, the destination or the source the request pointed
/// it at, a status and a progress reading, and the service's own ledger reports that same task
/// under that same id.
#[tokio::test]
async fn an_inventory_task_started_on_a_first_request_is_backed_by_state() {
    // (the case, the request, the member the answer carries the task under, the ledger that
    //  reports it, the member its items carry the id under)
    let rows: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "StartExport, a destination key only",
            json!({"s3Bucket": BUCKET, "s3Key": "exports/plan.csv"}),
            "exportTask",
            "ListExports",
            "exportID",
        ),
        (
            "StartExport, the caller's own account as the destination's owner, with tags",
            json!({
                "s3Bucket": BUCKET,
                "s3Key": "exports/owned.csv",
                "s3BucketOwner": EMULATOR_ACCOUNT,
                "tags": {"env": "prod"},
            }),
            "exportTask",
            "ListExports",
            "exportID",
        ),
        (
            "StartImport, the staged sheet",
            json!({"s3BucketSource": {"s3Bucket": BUCKET, "s3Key": SHEET_KEY}}),
            "importTask",
            "ListImports",
            "importID",
        ),
        (
            "StartImport, an idempotency token and tags",
            json!({
                "s3BucketSource": {
                    "s3Bucket": BUCKET,
                    "s3Key": SHEET_KEY,
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                },
                "clientToken": "the-very-first-call",
                "tags": {"team": "migration"},
            }),
            "importTask",
            "ListImports",
            "importID",
        ),
    ];
    for (case, request, task_member, ledger, id_member) in rows {
        let emulator = first_request_emulator().await;
        let operation = if task_member == "exportTask" {
            "StartExport"
        } else {
            "StartImport"
        };
        let (status, answer) = emulator.call(operation, &request).await;
        assert_eq!(
            status, 202,
            "case {case:?}: a task start on a first request must be accepted, got {status} with \
             {answer:?}"
        );
        let task = answer[task_member].clone();
        let id = task[id_member].as_str().unwrap_or_default().to_string();
        let well_formed = if id_member == "exportID" {
            is_export_id(&id)
        } else {
            is_import_id(&id)
        };
        assert!(
            well_formed,
            "case {case:?}: expected a minted {id_member} of the modelled form, got {id:?}"
        );
        assert!(
            task["arn"].as_str().is_some_and(|arn| arn.contains(&id)),
            "case {case:?}: the task's ARN must name the minted id, got {:?}",
            task["arn"]
        );
        assert!(
            task["status"].as_str().is_some() && task["progressPercentage"].as_f64().is_some(),
            "case {case:?}: a started task reports its status and its progress, got {task:?}"
        );
        // What the request pointed the task at is what the task reports.
        if task_member == "exportTask" {
            for echoed in ["s3Bucket", "s3Key"] {
                assert_eq!(
                    task.get(echoed).cloned(),
                    request.get(echoed).cloned(),
                    "case {case:?}: {echoed} must be what the request pointed the export at, got \
                     {:?}",
                    task.get(echoed)
                );
            }
            // The destination's owner is the account the request named, or the caller's own
            // account where it named none — the account whose bucket a destination without an
            // owner is read as.
            assert_eq!(
                task["s3BucketOwner"].as_str(),
                Some(
                    request["s3BucketOwner"]
                        .as_str()
                        .unwrap_or(EMULATOR_ACCOUNT)
                ),
                "case {case:?}: s3BucketOwner must be the owner the request named, or the \
                 caller's own account where it named none, got {:?}",
                task["s3BucketOwner"]
            );
        } else {
            assert_eq!(
                task.get("s3BucketSource").cloned(),
                request.get("s3BucketSource").cloned(),
                "case {case:?}: s3BucketSource must be the source the request named, got {:?}",
                task.get("s3BucketSource")
            );
        }
        // A task's `tags` is its tag CONTAINER (`TagsMap`, `@length` 0..50, whose lower bound is
        // a map with no entry): the pairs the start named, and the empty map where it named none.
        assert_eq!(
            task["tags"],
            request.get("tags").cloned().unwrap_or_else(|| json!({})),
            "case {case:?}: tags must be the pairs the start named, and the empty map where it \
             named none, got {:?}",
            task["tags"]
        );

        // The ledger reports that same task under that same id.
        let (status, listed) = emulator.call(ledger, &json!({})).await;
        let reported: Vec<&str> = listed["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item[id_member].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            (status, reported.as_slice()),
            (200, [id.as_str()].as_slice()),
            "case {case:?}: {ledger} must report the task the start recorded, got {status} with \
             {listed:?}"
        );
    }
}

/// RULE: the account refusal stays answerable — an account this service holds no initialization
/// of is refused with the modelled shape, the status and the fixed sentence, on every call of
/// this surface: the account the request is signed for while nothing recorded its onboarding, and
/// the linked account an `accountID` member names.
#[tokio::test]
async fn an_account_this_service_holds_no_initialization_of_is_refused() {
    // (the case, the account the request names, whether the served account's record is withdrawn)
    for (case, account, withdrawn) in [
        ("the served account with its record withdrawn", None, true),
        (
            "the served account named explicitly, with its record withdrawn",
            Some(EMULATOR_ACCOUNT),
            true,
        ),
        (
            "a linked account this emulator presents no credentials for",
            Some(OTHER_ACCOUNT),
            false,
        ),
    ] {
        for row in gated_calls(account) {
            if account == Some(OTHER_ACCOUNT) && !row.addresses_an_account {
                // Only an operation whose model carries an `accountID` member can be asked about
                // an account other than the one the request is signed for.
                continue;
            }
            let emulator = first_request_emulator().await;
            if withdrawn {
                emulator.withdraw_initialization();
            }
            let (status, refused) = emulator.call(row.operation, &row.body).await;
            assert_eq!(
                (status, error_code(&refused)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?} / {:?} / {}: an account holding no initialization must be refused \
                 about the account, got {status} with {refused:?}",
                row.case,
                row.operation
            );
            assert_eq!(
                refused["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {case:?} / {:?} / {}: expected the fixed sentence \
                 {UNINITIALIZED_MESSAGE:?}, got {:?}",
                row.case,
                row.operation,
                refused["message"]
            );
        }
    }
}
