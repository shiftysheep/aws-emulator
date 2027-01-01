// SPDX-License-Identifier: CC0-1.0

//! What the gated PAGES, the inventory TASK STARTERS and the source-action CREATE answer a
//! client's very first mgn call — nothing called on this service ahead of it, not even
//! `InitializeService` — end to end over HTTP, at each published bound of the members those
//! calls carry.
//!
//! THE RULE UNDER TEST: whether Application Migration Service is initialized is a fact about
//! the ACCOUNT, and the ONE account this emulator presents credentials for is initialized from
//! the moment the store comes up; so an operation whose model declares
//! `UninitializedAccountException` answers a request acting on that account by its OWN
//! contract — a `@paginated` read answers HTTP 200 with `items` PRESENT as a list (the EMPTY
//! list while the account holds nothing the request selects, and no `nextToken` after it), an
//! inventory task starter answers its modelled 202 with the task it recorded, and a create
//! answers its modelled 201 with the record it minted — whatever the request's members carry,
//! up to each member's published bound. The account refusal (HTTP 400 and the one fixed
//! sentence) is the answer only for an account this service holds no initialization of.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (four
//! `@paginated` reads across migration jobs, source servers, source-action jobs and
//! replication configuration templates; the two inventory task starters; a create), WHICH
//! success status its model states (200, 202, 201), the FORM of the request (no members, an
//! empty filter, a filter naming records nothing holds, a date window, the destination's
//! owner, an idempotency token, tags, the account named explicitly or left to the signature),
//! and the published BOUNDS of the members it carries — each id filter at its maximum count,
//! `maxResults` at both ends of its range, the destination key and the parameter name at their
//! maximum length, the script timeout at both ends of its range — with one value past each
//! bound refused by the request boundary instead.
//!
//! A call that MINTS a record is held to more than its status: the answer must carry the
//! record's minted id and the ARN naming it, and this service's own listing must report that
//! same record, so a success is checked against what the store holds.
//!
//! What this suite adds to its siblings: `the_gated_surface_answers_a_first_request.rs` and
//! `remote_source_action_and_inventory_on_a_first_request.rs` read this surface AFTER the
//! client's own onboarding call and with short, mid-range members; the rows here make NO call
//! at all ahead of the probe and push every member they carry to its published bound. That an
//! empty page is what the store HOLDS rather than a constant is the second test: the same
//! reads report the records once the account holds some.
//!
//! The harness (`Imports`, which mounts the object store beside this service, since an
//! inventory task reads and writes objects) is the one `inventory_import.rs` defines; the
//! account constants are `application_lifecycle.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::source_server_arn;

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::inventory_import::{Imports, BUCKET};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;

/// The refusal a request acting on the account this emulator serves must never be answered
/// with, the status the model states for it (`smithy_query(query="operation",
/// operation="DescribeJobs,DescribeSourceServers,ListRemoteSourceActionJobs,
/// DescribeReplicationConfigurationTemplates,StartExport,StartImport,
/// CreateRemoteSourceAction")`: `UninitializedAccountException`, `httpError` 400) and the one
/// fixed sentence this service words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The front end's refusal of a body that violates a modelled member constraint, and its
/// status — the answer a value PAST a published bound gets, ahead of any handler
/// (`request_body_validation.rs` holds that rule).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The published maximum count of the id filters of this surface
/// (`smithy_query(query="shape",shape="DescribeSourceServersRequestFilters,
/// ListRemoteSourceActionJobsRequestFilters,ReplicationConfigurationTemplateIDs")`: `@length`
/// 0..200), and of the `DescribeJobs` job-id filter, whose own bound is wider
/// (`…shape="DescribeJobsRequestFiltersJobIDs"`: `@length` 0..1000).
const ID_FILTER_MAX: usize = 200;
const JOB_ID_FILTER_MAX: usize = 1000;

/// Both published ends of the page size every read of this surface takes
/// (`MaxResultsType`, `@range` 1..1000).
const PAGE_SIZE_MIN: i64 = 1;
const PAGE_SIZE_MAX: i64 = 1000;

/// The published maximum length of a source action's parameter name
/// (`SsmParameterStoreParameterName`, `@length` 1..1011).
const SSM_PARAMETER_NAME_MAX: usize = 1011;

/// The published maximum of the part of an inventory destination key that precedes its
/// required suffix (`S3Key`, `@pattern ^[^\x00]{1,1020}\.csv$`: up to 1020 characters, then
/// `.csv`).
const S3_KEY_BODY_MAX: usize = 1020;

/// Both published ends of a source action's script timeout
/// (`RemoteSourceActionTimeoutSeconds`, `@range` 60..5400).
const TIMEOUT_MIN: i64 = 60;
const TIMEOUT_MAX: i64 = 5400;

/// A window inside the modelled `ISO8601DatetimeString` pattern for the `DescribeJobs` date
/// filter — wide enough to select every job a store could hold.
const WINDOW_START: &str = "2020-01-01T00:00:00Z";
const WINDOW_END: &str = "2999-12-31T23:59:59Z";

/// The key the inventory rows point an import at. `.csv`, as the modelled `S3Key` pattern
/// requires of an import source.
const SHEET_KEY: &str = "inventory/first-call.csv";

/// The sheet staged under [`SHEET_KEY`], in the import template's own headings.
const SHEET: &str = "mgn:wave:name,mgn:app:name\ncutover-wave,billing\n";

/// The source server the second test registers, in the modelled `^s-[0-9a-zA-Z]{17}$` shape:
/// all nines, so no id filter built by [`ids`] — which zero-pads small ordinals — ever names
/// it.
const HELD_SERVER: &str = "s-99999999999999999";

/// `count` well-formed ids under `prefix`, zero-padded to the 17-character body every id
/// shape of this service carries (`^mgnjob-[0-9a-zA-Z]{17}$`, `^s-…`, `^rsajob-…`, `^rct-…`):
/// ids the account holds no record under, so a filter naming them selects nothing.
fn ids(prefix: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|ordinal| format!("{prefix}{ordinal:017}"))
        .collect()
}

/// One gated call: the case, the operation, the request, the status the operation's own model
/// states for a served answer, whether that answer carries a `@paginated` page, what record it
/// mints when it mints one, and whether its model carries an `accountID` member at all — only
/// such an operation can be asked about an account other than the one the request is signed
/// for.
struct FirstCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    served_status: u16,
    pages: bool,
    mints: Option<Minted>,
    addresses_an_account: bool,
}

/// The record a call mints: the member of the answer it sits under (empty when the answer IS
/// the record), the member carrying its id, and the listing of this service that reports it —
/// so a success is checked against what the store holds rather than against the answer alone.
#[derive(Clone, Copy)]
struct Minted {
    record: &'static str,
    id_member: &'static str,
    ledger: &'static str,
}

/// The records the writes of this surface mint, and the listing of this service that reports
/// each: the two inventory task ledgers (`ListExports`, `ListImports`) and the source-action
/// listing (`ListRemoteSourceActions`), with the id member the model names in each
/// (`smithy_query(query="operation",operation="StartExport,StartImport,
/// CreateRemoteSourceAction")`).
const EXPORT_TASK: Minted = Minted {
    record: "exportTask",
    id_member: "exportID",
    ledger: "ListExports",
};
const IMPORT_TASK: Minted = Minted {
    record: "importTask",
    id_member: "importID",
    ledger: "ListImports",
};
/// The create's answer IS the record, so it sits under no member of its own.
const REMOTE_SOURCE_ACTION: Minted = Minted {
    record: "",
    id_member: "remoteSourceActionID",
    ledger: "ListRemoteSourceActions",
};

/// A parameter name under the prefix the service manages, filled out to `length` characters
/// with the allowed character class — `length` equal to the member's published maximum is the
/// longest name a source action can point at.
fn managed_parameter_name(length: usize) -> String {
    format!(
        "{MANAGED_PREFIX}{}",
        "p".repeat(length.saturating_sub(MANAGED_PREFIX.len()))
    )
}

/// A destination key whose leading part is `body_length` characters long, ending in the
/// suffix the modelled `S3Key` pattern requires.
fn destination_key(body_length: usize) -> String {
    format!("{}.csv", "k".repeat(body_length))
}

/// The source-action creates this suite spans, as (case, request without its account member):
/// the parameter name at the member's published maximum length and at the shortest name the
/// managed prefix allows, the timeout at both published ends of its range and absent
/// altogether, and the tag count (none, several).
fn creates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "an ssmParameterName at its published maximum length and the timeout at its upper \
             bound",
            json!({
                "name": "collect-inventory",
                "ssmParameterName": managed_parameter_name(SSM_PARAMETER_NAME_MAX),
                "timeoutSeconds": TIMEOUT_MAX,
                "tags": {"env": "prod", "team": "migration"},
            }),
        ),
        (
            "the bare managed prefix and the timeout at its lower bound",
            json!({
                "name": "patch level check",
                "ssmParameterName": MANAGED_PREFIX,
                "timeoutSeconds": TIMEOUT_MIN,
                "operatingSystem": "windows",
            }),
        ),
        (
            "a parameter name under the prefix and no timeout at all",
            json!({
                "name": "run-everywhere",
                "description": "runs on every source server",
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn.patch-level_check-4"),
            }),
        ),
    ]
}

/// Every gated call this suite spans, with `account` named in the `accountID` member of each
/// operation whose model carries one.
fn first_calls(account: Option<&str>) -> Vec<FirstCall> {
    let scoped = |mut body: Value, addresses_an_account: bool| -> Value {
        if let (Some(account), true) = (account, addresses_an_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    let mut rows = vec![
        FirstCall {
            case: "DescribeJobs, no members",
            operation: "DescribeJobs",
            body: scoped(json!({}), true),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "DescribeJobs, a jobIDs filter at its published maximum count naming jobs \
                   nothing holds",
            operation: "DescribeJobs",
            body: scoped(
                json!({
                    "filters": {"jobIDs": ids("mgnjob-", JOB_ID_FILTER_MAX)},
                    "maxResults": PAGE_SIZE_MAX,
                }),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "DescribeJobs, a date window, an empty filter and the page size at its lower \
                   bound",
            operation: "DescribeJobs",
            body: scoped(
                json!({
                    "filters": {"jobIDs": [], "fromDate": WINDOW_START, "toDate": WINDOW_END},
                    "maxResults": PAGE_SIZE_MIN,
                }),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "DescribeSourceServers, no members",
            operation: "DescribeSourceServers",
            body: scoped(json!({}), true),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "DescribeSourceServers, every filter member, the id filter at its published \
                   maximum count",
            operation: "DescribeSourceServers",
            body: scoped(
                json!({
                    "filters": {
                        "sourceServerIDs": ids("s-", ID_FILTER_MAX),
                        "applicationIDs": ids("app-", ID_FILTER_MAX),
                        "isArchived": false,
                        "lifeCycleStates": [],
                    },
                    "maxResults": PAGE_SIZE_MAX,
                }),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "DescribeSourceServers, an empty filter and the page size at its lower bound",
            operation: "DescribeSourceServers",
            body: scoped(
                json!({"filters": {"sourceServerIDs": []}, "maxResults": PAGE_SIZE_MIN}),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "ListRemoteSourceActionJobs, no members",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(json!({}), true),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "ListRemoteSourceActionJobs, a filter at its published maximum count naming \
                   jobs nothing holds",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(
                json!({
                    "filters": {"remoteSourceActionJobIDs": ids("rsajob-", ID_FILTER_MAX)},
                    "maxResults": PAGE_SIZE_MAX,
                }),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            case: "ListRemoteSourceActionJobs, an empty filter and the page size at its lower \
                   bound",
            operation: "ListRemoteSourceActionJobs",
            body: scoped(
                json!({
                    "filters": {"remoteSourceActionJobIDs": []},
                    "maxResults": PAGE_SIZE_MIN,
                }),
                true,
            ),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: true,
        },
        FirstCall {
            // This read models no `accountID` member, so it reports the templates of the
            // account the request is signed for.
            case: "DescribeReplicationConfigurationTemplates, no members",
            operation: "DescribeReplicationConfigurationTemplates",
            body: json!({}),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: false,
        },
        FirstCall {
            case: "DescribeReplicationConfigurationTemplates, an id list at its published \
                   maximum count naming templates nothing holds",
            operation: "DescribeReplicationConfigurationTemplates",
            body: json!({
                "replicationConfigurationTemplateIDs": ids("rct-", ID_FILTER_MAX),
                "maxResults": PAGE_SIZE_MAX,
            }),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: false,
        },
        FirstCall {
            case: "DescribeReplicationConfigurationTemplates, an empty id list and the page \
                   size at its lower bound",
            operation: "DescribeReplicationConfigurationTemplates",
            body: json!({
                "replicationConfigurationTemplateIDs": [],
                "maxResults": PAGE_SIZE_MIN,
            }),
            served_status: 200,
            pages: true,
            mints: None,
            addresses_an_account: false,
        },
        FirstCall {
            case: "StartExport, a destination key only",
            operation: "StartExport",
            body: json!({"s3Bucket": BUCKET, "s3Key": "exports/plan.csv"}),
            served_status: 202,
            pages: false,
            mints: Some(EXPORT_TASK),
            addresses_an_account: false,
        },
        FirstCall {
            case: "StartExport, a destination key at its published maximum length, the \
                   caller's own account as the destination's owner, with tags",
            operation: "StartExport",
            body: json!({
                "s3Bucket": BUCKET,
                "s3Key": destination_key(S3_KEY_BODY_MAX),
                "s3BucketOwner": EMULATOR_ACCOUNT,
                "tags": {"env": "prod"},
            }),
            served_status: 202,
            pages: false,
            mints: Some(EXPORT_TASK),
            addresses_an_account: false,
        },
        FirstCall {
            case: "StartImport, the staged sheet and no optional members",
            operation: "StartImport",
            body: json!({"s3BucketSource": {"s3Bucket": BUCKET, "s3Key": SHEET_KEY}}),
            served_status: 202,
            pages: false,
            mints: Some(IMPORT_TASK),
            addresses_an_account: false,
        },
        FirstCall {
            case: "StartImport, the source's owner, an idempotency token and tags",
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
            mints: Some(IMPORT_TASK),
            addresses_an_account: false,
        },
    ];
    rows.extend(creates().into_iter().map(|(case, body)| FirstCall {
        case,
        operation: "CreateRemoteSourceAction",
        body: scoped(body, true),
        served_status: 201,
        pages: false,
        mints: Some(REMOTE_SOURCE_ACTION),
        addresses_an_account: true,
    }));
    rows
}

/// A freshly started emulator with the sheet the inventory rows point at staged in it and
/// NOTHING called on this service — no onboarding call either — so what it answers is what a
/// client's very first call is answered with.
async fn first_call_emulator() -> Imports {
    let emulator = Imports::fresh().await;
    emulator.stage(SHEET_KEY, SHEET).await;
    emulator
}

/// The `items` of a page, as the ids its records carry under `id_member`.
fn reported_ids(page: &Value, id_member: &str) -> Vec<String> {
    page["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| Some(item[id_member].as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every gated page, task starter and create of this surface answers a client's VERY
/// FIRST call by the operation's own contract — the status its model states and, for a read,
/// `items` present as the empty list with nothing following it — and never with the account
/// refusal, because the account this emulator serves is one the service is initialized in
/// from the moment the store comes up.
#[tokio::test]
async fn a_first_call_is_answered_by_the_operations_own_contract() {
    // The account the request names explicitly, and the account it leaves to the signature:
    // both are the account this emulator serves, so both read the same record.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for row in first_calls(account) {
            // A fresh emulator per row, with nothing called on this service ahead of the
            // probe.
            let emulator = first_call_emulator().await;
            let (status, answer) = emulator.call(row.operation, &row.body).await;
            assert_eq!(
                status, row.served_status,
                "case {:?} / {} (accountID {account:?}): expected {} on a first call, got \
                 {status} with {answer:?}",
                row.case, row.operation, row.served_status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} / {} (accountID {account:?}): the served account must never be told \
                 to initialize itself, got {answer:?}",
                row.case,
                row.operation
            );
            if row.pages {
                assert_eq!(
                    answer["items"].as_array().map(Vec::len),
                    Some(0),
                    "case {:?} / {} (accountID {account:?}): a read whose selection matches \
                     nothing reports items as the empty list, got {answer:?}",
                    row.case,
                    row.operation
                );
                assert!(
                    answer["nextToken"].is_null(),
                    "case {:?} / {} (accountID {account:?}): an empty page has nothing \
                     following it, got {:?}",
                    row.case,
                    row.operation,
                    answer["nextToken"]
                );
            }
            if let Some(minted) = row.mints {
                // The answer carries the record the call minted — its id and the ARN naming
                // that id — and this service's own listing reports that same record, so the
                // success is backed by what the store holds rather than by the answer alone.
                let record = if minted.record.is_empty() {
                    answer.clone()
                } else {
                    answer[minted.record].clone()
                };
                let id = record[minted.id_member]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !id.is_empty()
                        && record["arn"].as_str().is_some_and(|arn| arn.ends_with(&id)),
                    "case {:?} / {} (accountID {account:?}): expected a minted \
                     {} and an ARN naming it, got {record:?}",
                    row.case,
                    row.operation,
                    minted.id_member
                );
                let (status, listed) = emulator.call(minted.ledger, &json!({})).await;
                assert_eq!(
                    (status, reported_ids(&listed, minted.id_member).as_slice()),
                    (200, [id].as_slice()),
                    "case {:?} / {} (accountID {account:?}): {} must report the record the \
                     call minted, got {status} with {listed:?}",
                    row.case,
                    row.operation,
                    minted.ledger
                );
            }
        }
    }
}

/// RULE: the empty page a first call gets is what the account HOLDS and not a constant — the
/// same reads report the records once the account holds some, and an id filter naming other
/// records still reports the empty list.
#[tokio::test]
async fn an_empty_page_is_what_the_account_holds_not_a_constant() {
    let emulator = first_call_emulator().await;

    // Nothing in this API registers a source server (in AWS the replication agent does), so
    // the one this account holds is registered straight into the store.
    emulator.register_source_server(HELD_SERVER);
    let (status, servers) = emulator.call("DescribeSourceServers", &json!({})).await;
    assert_eq!(
        (status, reported_ids(&servers, "sourceServerID").as_slice()),
        (200, [HELD_SERVER.to_string()].as_slice()),
        "DescribeSourceServers must report the registered server, got {status} with {servers:?}"
    );
    let (status, none) = emulator
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": ids("s-", ID_FILTER_MAX)}}),
        )
        .await;
    assert_eq!(
        (status, none["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "DescribeSourceServers must report the empty list for a filter naming other servers, \
         got {status} with {none:?}"
    );

    // A test launch records a migration job against that server, which the job page reports.
    let (status, started) = emulator
        .call("StartTest", &json!({"sourceServerIDs": [HELD_SERVER]}))
        .await;
    assert_eq!(
        status, 202,
        "StartTest must be accepted, got {status} with {started:?}"
    );
    let job_id = started["job"]["jobID"]
        .as_str()
        .unwrap_or_else(|| panic!("StartTest answered no jobID: {started:?}"))
        .to_string();
    let (status, jobs) = emulator.call("DescribeJobs", &json!({})).await;
    assert_eq!(
        (status, reported_ids(&jobs, "jobID").as_slice()),
        (200, [job_id.clone()].as_slice()),
        "DescribeJobs must report the job the launch recorded, got {status} with {jobs:?}"
    );
    let (status, none) = emulator
        .call(
            "DescribeJobs",
            &json!({"filters": {"jobIDs": ids("mgnjob-", JOB_ID_FILTER_MAX)}}),
        )
        .await;
    assert_eq!(
        (status, none["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "DescribeJobs must report the empty list for a filter naming other jobs, got {status} \
         with {none:?}"
    );

    // A created replication configuration template is what the template page reports, and an
    // id list naming it selects it.
    let (status, template) = emulator
        .call(
            "CreateReplicationConfigurationTemplate",
            &json!({
                "stagingAreaSubnetId": "subnet-0123456789abcdef",
                "associateDefaultSecurityGroup": true,
                "replicationServersSecurityGroupsIDs": ["sg-00000000000000001"],
                "replicationServerInstanceType": "t3.small",
                "useDedicatedReplicationServer": false,
                "defaultLargeStagingDiskType": "GP2",
                "ebsEncryption": "DEFAULT",
                "bandwidthThrottling": 0,
                "dataPlaneRouting": "PRIVATE_IP",
                "createPublicIP": false,
                "stagingAreaTags": {},
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateReplicationConfigurationTemplate must mint its record, got {status} with \
         {template:?}"
    );
    let template_id = template["replicationConfigurationTemplateID"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answered no template id: {template:?}"))
        .to_string();
    for (case, request) in [
        ("no id list", json!({})),
        (
            "the template's own id",
            json!({"replicationConfigurationTemplateIDs": [template_id.clone()]}),
        ),
    ] {
        let (status, page) = emulator
            .call("DescribeReplicationConfigurationTemplates", &request)
            .await;
        assert_eq!(
            (
                status,
                reported_ids(&page, "replicationConfigurationTemplateID").as_slice()
            ),
            (200, [template_id.clone()].as_slice()),
            "case {case:?}: the template page must report the created template, got {status} \
             with {page:?}"
        );
    }
    let (status, none) = emulator
        .call(
            "DescribeReplicationConfigurationTemplates",
            &json!({"replicationConfigurationTemplateIDs": ids("rct-", ID_FILTER_MAX)}),
        )
        .await;
    assert_eq!(
        (status, none["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the template page must report the empty list for an id list naming other templates, \
         got {status} with {none:?}"
    );

    // A source-action job started on the registered server is what the source-action job page
    // reports.
    let (status, connector) = emulator
        .call(
            "CreateConnector",
            &json!({"name": "migration-connector", "ssmInstanceID": "i-0123456789abcdefg"}),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateConnector must mint its record, got {status} with {connector:?}"
    );
    let (status, action) = emulator
        .call(
            "CreateRemoteSourceAction",
            &json!({
                "name": "collect-inventory",
                "ssmParameterName": managed_parameter_name(SSM_PARAMETER_NAME_MAX),
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "CreateRemoteSourceAction must mint its record, got {status} with {action:?}"
    );
    let (status, job) = emulator
        .call(
            "StartRemoteSourceActionJob",
            &json!({
                "remoteSourceActionArns": [action["arn"].clone()],
                "connectorArn": connector["arn"].clone(),
                "sourceServerArns": [source_server_arn(REGION, HELD_SERVER)],
            }),
        )
        .await;
    assert_eq!(
        status, 202,
        "StartRemoteSourceActionJob must be accepted, got {status} with {job:?}"
    );
    let action_job_id = job["remoteSourceActionJob"]["remoteSourceActionJobID"]
        .as_str()
        .unwrap_or_else(|| panic!("the start answered no job id: {job:?}"))
        .to_string();
    let (status, page) = emulator
        .call("ListRemoteSourceActionJobs", &json!({}))
        .await;
    assert_eq!(
        (
            status,
            reported_ids(&page, "remoteSourceActionJobID").as_slice()
        ),
        (200, [action_job_id].as_slice()),
        "ListRemoteSourceActionJobs must report the job the start recorded, got {status} with \
         {page:?}"
    );
    let (status, none) = emulator
        .call(
            "ListRemoteSourceActionJobs",
            &json!({"filters": {"remoteSourceActionJobIDs": ids("rsajob-", ID_FILTER_MAX)}}),
        )
        .await;
    assert_eq!(
        (status, none["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "ListRemoteSourceActionJobs must report the empty list for a filter naming other jobs, \
         got {status} with {none:?}"
    );
}

/// RULE: a member PAST its published bound is refused by the request boundary — the front
/// end's HTTP 400 `BadRequestException` — rather than being served or answered about the
/// account.
#[tokio::test]
async fn a_member_past_its_published_bound_is_refused_by_the_boundary() {
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "DescribeJobs, a jobIDs filter one past its maximum count",
            "DescribeJobs",
            json!({"filters": {"jobIDs": ids("mgnjob-", JOB_ID_FILTER_MAX + 1)}}),
        ),
        (
            "DescribeJobs, a page size one past the range's upper bound",
            "DescribeJobs",
            json!({"maxResults": PAGE_SIZE_MAX + 1}),
        ),
        (
            "DescribeSourceServers, an id filter one past its maximum count",
            "DescribeSourceServers",
            json!({"filters": {"sourceServerIDs": ids("s-", ID_FILTER_MAX + 1)}}),
        ),
        (
            "DescribeSourceServers, a page size one below the range's lower bound",
            "DescribeSourceServers",
            json!({"maxResults": PAGE_SIZE_MIN - 1}),
        ),
        (
            "ListRemoteSourceActionJobs, a filter one past its maximum count",
            "ListRemoteSourceActionJobs",
            json!({"filters": {"remoteSourceActionJobIDs": ids("rsajob-", ID_FILTER_MAX + 1)}}),
        ),
        (
            "DescribeReplicationConfigurationTemplates, an id list one past its maximum count",
            "DescribeReplicationConfigurationTemplates",
            json!({"replicationConfigurationTemplateIDs": ids("rct-", ID_FILTER_MAX + 1)}),
        ),
        (
            "CreateRemoteSourceAction, an ssmParameterName one past its maximum length",
            "CreateRemoteSourceAction",
            json!({
                "name": "collect-inventory",
                "ssmParameterName": managed_parameter_name(SSM_PARAMETER_NAME_MAX + 1),
            }),
        ),
        (
            "CreateRemoteSourceAction, a timeout one past the range's upper bound",
            "CreateRemoteSourceAction",
            json!({
                "name": "collect-inventory",
                "ssmParameterName": MANAGED_PREFIX,
                "timeoutSeconds": TIMEOUT_MAX + 1,
            }),
        ),
        (
            "StartExport, a destination key one past its maximum length",
            "StartExport",
            json!({"s3Bucket": BUCKET, "s3Key": destination_key(S3_KEY_BODY_MAX + 1)}),
        ),
    ];
    for (case, operation, body) in rows {
        let emulator = first_call_emulator().await;
        let (status, refused) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused)),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?}: expected {BAD_REQUEST_STATUS} {BAD_REQUEST} from the request \
             boundary, got {status} with {refused:?}"
        );
    }
}

/// RULE: the account refusal stays answerable — an account this service holds NO
/// initialization of is refused with the modelled shape, its status and the one fixed
/// sentence, on every call of this surface: the account the request is signed for once its
/// record is taken back out, and the linked account an `accountID` member names.
#[tokio::test]
async fn an_account_this_service_holds_no_initialization_of_is_refused() {
    // (the case, the account the request names, whether the served account's record is taken
    //  back out)
    for (case, account, withdrawn) in [
        ("the served account with its record taken back out", None, true),
        (
            "the served account named explicitly, with its record taken back out",
            Some(EMULATOR_ACCOUNT),
            true,
        ),
        (
            "a linked account this emulator presents no credentials for",
            Some(OTHER_ACCOUNT),
            false,
        ),
    ] {
        for row in first_calls(account) {
            if account == Some(OTHER_ACCOUNT) && !row.addresses_an_account {
                // Only an operation whose model carries an `accountID` member can be asked
                // about an account other than the one the request is signed for.
                continue;
            }
            let emulator = first_call_emulator().await;
            if withdrawn {
                emulator.withdraw_initialization();
            }
            let (status, refused) = emulator.call(row.operation, &row.body).await;
            assert_eq!(
                (status, error_code(&refused)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?} / {:?} / {}: an account holding no initialization must be \
                 refused about the account, got {status} with {refused:?}",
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
