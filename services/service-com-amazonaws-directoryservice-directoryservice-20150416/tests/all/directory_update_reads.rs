// SPDX-License-Identifier: CC0-1.0

//! The updates made to a directory's setup: MAKING them with `UpdateDirectorySetup` and
//! reading them back with `DescribeUpdateDirectory`, driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so nothing here reaches into the state struct
//! and a response that is not computed from persisted state cannot pass.
//!
//! The rules under test, each over a TABLE rather than one recorded call:
//!
//! * a report about a directory RESOLVES it: a `DirectoryId` that satisfies the modelled
//!   pattern and names no stored directory is refused HTTP 400
//!   `DirectoryDoesNotExistException`, with this service's shared sentence for a directory
//!   nothing is stored under and the request-id suffix carrying the id the same answer
//!   reports — whatever `UpdateType` the request asks about;
//! * the refusal is a RESOLUTION failure and comes after the boundary's own constraint
//!   walk, so an `UpdateType` outside the modelled value set is still refused
//!   `ValidationException` first, for a stored directory and an absent one alike;
//! * a directory that resolves is reported from what the store holds for it: a directory
//!   whose setup nobody has updated reports an empty `UpdateActivities` list and no
//!   `NextToken`, for every update type and whether or not a Region is named — and reading
//!   it changes nothing a later caller sees;
//! * an update of a directory's setup applies the settings block modelled for the
//!   `UpdateType` it names, records one activity per Region the directory is in, and is
//!   carried out by the clock: the activity answers in the transient `Updating`, the
//!   directory still reports the setup it had, and once the activity reports `Updated` the
//!   directory reports the value the update asked for;
//! * an update that asks for a setting the directory's TYPE does not carry, names no value
//!   to apply, names one that type does not admit, asks for the setup already in force, or
//!   reaches a directory that is not in service or is already applying an update, is
//!   refused — each with the modelled error for that failure, and leaving the directory's
//!   setup and its update history exactly as they were;
//! * a request that asks for a snapshot before the update gets one taken of the directory,
//!   and is refused once the per-directory manual snapshot quota is reached.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_lifecycle::{describe_one, minimal_create, PASSWORD, REGION};
use crate::harness::{
    call, ok, poll_until_absent, poll_until_in_service, poll_until_reported,
    poll_until_reported_stage, refused, reported_stage, service, string, POLL_DEADLINE,
};
use crate::microsoft_ad::{create_microsoft_ad, minimal_microsoft_ad};

/// Every value of the modelled `UpdateType` enum
/// (`smithy_query(query="shape",shape="UpdateType")` answers `["OS", "NETWORK", "SIZE"]`),
/// which is what this operation's required `UpdateType` member admits.
const UPDATE_TYPE_CATALOG: [&str; 3] = ["OS", "NETWORK", "SIZE"];

/// Wire values the modelled `UpdateType` does NOT admit: the same letters in another
/// casing, a value of another of this service's enums, and a value of no enum at all.
const UPDATE_TYPES_OUTSIDE_THE_SET: [&str; 4] = ["Os", "os", "Size", "ROTATE"];

/// `UpdateType`'s admissible values as a refusal of this service LISTS them: descending
/// order of the values themselves, which is neither the model's declaration order nor
/// ascending order (`crate::service::stated_enum_values`' rule, pinned for this very enum
/// by `tests/all/refusal_wording.rs`).
const STATED_UPDATE_TYPE_SET: &str = "SIZE, OS, NETWORK";

/// `DirectoryId`s that satisfy the modelled `^d-[0-9a-f]{10}$` and are created in no case
/// here, so the boundary admits them and the handler has to resolve them in the store.
const ABSENT_DIRECTORY_IDS: [&str; 3] = ["d-0123456789", "d-4b7c97286b", "d-ffffffffff"];

/// The `Message` of a refusal body, whichever casing the envelope carries it in: a modelled
/// error of this service reports `Message`, the boundary's `ValidationException` reports
/// `message`.
fn message(parsed: &Value, case: &str) -> String {
    parsed["Message"]
        .as_str()
        .or_else(|| parsed["message"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected a message, got {parsed}"))
        .to_string()
}

/// The sentence this service states for a directory nothing is stored under, with the
/// request id the answer itself reported appended.
fn unknown_directory(directory_id: &str, request_id: &str) -> String {
    format!("Directory: '{directory_id}' does not exist. : RequestId: {request_id}")
}

/// A Managed Microsoft AD directory past the stage transition its create owes, so it is a
/// directory in service for the calls the cases make.
///
/// The CONDITION is what is waited for rather than a span of time, so no case's outcome
/// depends on how fast the host runs.
async fn directory_in_service(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let id = create_microsoft_ad(router, minimal_microsoft_ad(name), case).await;
    poll_until_in_service(router, &id, case).await;
    id
}

/// The `UpdateActivities` of one read, as a list.
fn activities(answer: &Value, case: &str) -> Vec<Value> {
    answer["UpdateActivities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected UpdateActivities, got {answer}"))
        .clone()
}

#[tokio::test]
async fn an_absent_directory_is_refused_for_every_update_type() {
    let router = service();

    // A directory the store really holds, so a refusal below is about the id the request
    // named rather than about an empty store.
    let stored = directory_in_service(&router, "updates-stored.example.com", "the fixture").await;

    for update_type in UPDATE_TYPE_CATALOG {
        for absent in ABSENT_DIRECTORY_IDS {
            for region in [None, Some(REGION)] {
                let case = format!("{update_type} on {absent} in region {region:?}");
                let mut body = json!({ "DirectoryId": absent, "UpdateType": update_type });
                if let Some(region) = region {
                    body["RegionName"] = json!(region);
                }
                let (status, parsed) = call(&router, "DescribeUpdateDirectory", body).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the absent directory to be refused, got {status} \
                     with {parsed}"
                );
                let wire_type = parsed["__type"].as_str().unwrap_or_default();
                assert!(
                    wire_type.contains("DirectoryDoesNotExistException"),
                    "case {case:?}: expected DirectoryDoesNotExistException, got {parsed}"
                );
                let reported = string(&parsed, "RequestId", &case);
                assert_eq!(
                    message(&parsed, &case),
                    unknown_directory(absent, &reported),
                    "case {case:?}: expected this service's unknown-directory sentence, got \
                     {parsed}"
                );
                assert!(
                    parsed["UpdateActivities"].is_null(),
                    "case {case:?}: expected no activities on a refusal, got {parsed}"
                );
            }
        }

        // The branch follows stored state: the id the store DOES hold is not refused by it.
        let case = format!("{update_type} on the stored directory");
        let answer = ok(
            &router,
            "DescribeUpdateDirectory",
            json!({ "DirectoryId": &stored, "UpdateType": update_type }),
            &case,
        )
        .await;
        assert!(
            answer["Message"].is_null(),
            "case {case:?}: expected no refusal diagnostic on a served read, got {answer}"
        );
    }
}

#[tokio::test]
async fn an_update_type_outside_the_value_set_is_refused_before_the_directory_is_resolved() {
    let router = service();
    let stored = directory_in_service(&router, "updates-ordering.example.com", "the fixture").await;

    for update_type in UPDATE_TYPES_OUTSIDE_THE_SET {
        // The same answer for a directory the store holds and for one it does not: the
        // boundary's constraint walk runs before anything is resolved, so the two legs
        // cannot be told apart by it.
        for (subject, directory_id) in [
            ("an absent directory", ABSENT_DIRECTORY_IDS[1].to_string()),
            ("a stored directory", stored.clone()),
        ] {
            let case = format!("{update_type:?} against {subject}");
            let (status, parsed) = call(
                &router,
                "DescribeUpdateDirectory",
                json!({ "DirectoryId": &directory_id, "UpdateType": update_type }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the wire value to be refused, got {status} with \
                 {parsed}"
            );
            assert_eq!(
                parsed["__type"],
                json!("ValidationException"),
                "case {case:?}: expected the boundary's validation envelope, got {parsed}"
            );
            assert_eq!(
                message(&parsed, &case),
                format!(
                    "1 validation error detected: Value '{update_type}' at 'updateType' failed \
                     to satisfy constraint: Member must satisfy enum value set: \
                     [{STATED_UPDATE_TYPE_SET}]"
                ),
                "case {case:?}: expected the enum clause rather than a resolution error, got \
                 {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn a_directory_reports_the_update_activities_it_holds() {
    let router = service();
    let directory = directory_in_service(&router, "updates-read.example.com", "the fixture").await;

    for update_type in UPDATE_TYPE_CATALOG {
        // The Region narrows the reads; a request naming none reads every Region the
        // directory is updated in. Neither can report an activity nothing recorded.
        for region in [None, Some(REGION), Some("eu-west-1")] {
            let case = format!("{update_type} in region {region:?}");
            let mut body = json!({ "DirectoryId": &directory, "UpdateType": update_type });
            if let Some(region) = region {
                body["RegionName"] = json!(region);
            }
            let answer = ok(&router, "DescribeUpdateDirectory", body, &case).await;
            assert!(
                activities(&answer, &case).is_empty(),
                "case {case:?}: expected no activity for a directory whose setup nobody has \
                 updated, got {answer}"
            );
            assert!(
                answer["NextToken"].is_null(),
                "case {case:?}: expected no page token on a final page, got {answer}"
            );
        }
    }

    // The read is a REPORT: it changes nothing a later caller sees, neither its own answer
    // nor the directory the stage transition already settled.
    let case = "a repeated read";
    let first = ok(
        &router,
        "DescribeUpdateDirectory",
        json!({ "DirectoryId": &directory, "UpdateType": "OS" }),
        case,
    )
    .await;
    let second = ok(
        &router,
        "DescribeUpdateDirectory",
        json!({ "DirectoryId": &directory, "UpdateType": "OS" }),
        case,
    )
    .await;
    assert_eq!(
        first, second,
        "case {case:?}: expected the second read to answer exactly as the first, got {first} \
         then {second}"
    );
    let described = ok(
        &router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [&directory] }),
        case,
    )
    .await;
    assert_eq!(
        described["DirectoryDescriptions"][0]["Stage"],
        json!(crate::directory_lifecycle::STAGE_ACTIVE),
        "case {case:?}: expected the reads to leave the directory as it was, got {described}"
    );
}

/// The modelled `UpdateStatus` an update that is still being applied carries
/// (`smithy_query(query="shape",shape="UpdateStatus")` answers `["Updated", "Updating",
/// "UpdateFailed"]`).
const STATUS_UPDATING: &str = "Updating";

/// The modelled `UpdateStatus` of an update the directory now carries.
const STATUS_UPDATED: &str = "Updated";

/// What `UpdateInfoEntry$InitiatedBy` reports for an update a caller asked for: the member
/// "specifies if the update was initiated by the customer or by the service team".
const INITIATED_BY_CUSTOMER: &str = "Customer";

/// Directory Service's default quota "Manual snapshots: 5" per directory, which the
/// snapshot a request asks for before its update draws on.
const MANUAL_SNAPSHOT_QUOTA: usize = 5;

/// The activities `DescribeUpdateDirectory` reports for one directory and one update type.
async fn activities_of(
    router: &MultiServiceRouter,
    directory_id: &str,
    update_type: &str,
    case: &str,
) -> Vec<Value> {
    let answer = ok(
        router,
        "DescribeUpdateDirectory",
        json!({ "DirectoryId": directory_id, "UpdateType": update_type }),
        case,
    )
    .await;
    activities(&answer, case)
}

/// The `Status` of the one activity reported for `update_type`, or `None` when none is.
async fn activity_status(
    router: &MultiServiceRouter,
    directory_id: &str,
    update_type: &str,
    case: &str,
) -> Option<String> {
    activities_of(router, directory_id, update_type, case)
        .await
        .last()
        .and_then(|activity| activity["Status"].as_str().map(str::to_string))
}

/// Wait until the update of `update_type` this directory is applying REPORTS itself applied,
/// by polling the reporting operation the way a client with a waiter does.
async fn poll_until_applied(
    router: &MultiServiceRouter,
    directory_id: &str,
    update_type: &str,
    case: &str,
) {
    poll_until_reported(
        case,
        &format!("the {update_type} update of {directory_id} to report itself applied"),
        POLL_DEADLINE,
        || activity_status(router, directory_id, update_type, case),
        |observed: &Option<String>| observed.as_deref() == Some(STATUS_UPDATED),
    )
    .await;
}

/// One row of the update table: a directory to create, the update to ask for, and the member
/// of `DirectoryDescription` that update moves — before the change falls due and after.
struct SetupUpdateCase {
    case: &'static str,
    operation: &'static str,
    create: Value,
    update_type: &'static str,
    /// The settings member this `UpdateType` is applied from, as the request carries it.
    settings: Value,
    member: &'static str,
    before: Value,
    after: Value,
    /// What `UpdateInfoEntry$NewValue` / `$PreviousValue` report: the modelled `UpdateValue`
    /// declares one member, `OSUpdateSettings`, so only an OS update has a value to report.
    new_value: Value,
    previous_value: Value,
}

/// The rows: one per modelled `UpdateType`, spanning the directory types that carry the
/// setting each type updates and the values the update moves it between.
fn update_rows() -> Vec<SetupUpdateCase> {
    let microsoft_ad = |name: &str, network_type: Option<&str>| -> Value {
        let mut body = minimal_microsoft_ad(name);
        if let Some(network_type) = network_type {
            body["NetworkType"] = json!(network_type);
        }
        body
    };
    vec![
        SetupUpdateCase {
            case: "the operating system of a Managed Microsoft AD",
            operation: "CreateMicrosoftAD",
            create: microsoft_ad("setup-os.example.com", None),
            update_type: "OS",
            settings: json!({ "OSUpdateSettings": { "OSVersion": "SERVER_2012" } }),
            member: "OsVersion",
            before: json!("SERVER_2019"),
            after: json!("SERVER_2012"),
            new_value: json!({ "OSUpdateSettings": { "OSVersion": "SERVER_2012" } }),
            previous_value: json!({ "OSUpdateSettings": { "OSVersion": "SERVER_2019" } }),
        },
        SetupUpdateCase {
            case: "the size of a Simple AD",
            operation: "CreateDirectory",
            create: minimal_create("setup-size.example.com"),
            update_type: "SIZE",
            settings: json!({ "DirectorySizeUpdateSettings": { "DirectorySize": "Large" } }),
            member: "Size",
            before: json!("Small"),
            after: json!("Large"),
            new_value: json!(null),
            previous_value: json!(null),
        },
        SetupUpdateCase {
            case: "the network of a Simple AD",
            operation: "CreateDirectory",
            create: json!({
                "Name": "setup-network-simple.example.com",
                "Password": PASSWORD,
                "Size": "Large",
                "NetworkType": "IPv4"
            }),
            update_type: "NETWORK",
            settings: json!({ "NetworkUpdateSettings": { "NetworkType": "Dual-stack" } }),
            member: "NetworkType",
            before: json!("IPv4"),
            after: json!("Dual-stack"),
            new_value: json!(null),
            previous_value: json!(null),
        },
        SetupUpdateCase {
            case: "the network of a Managed Microsoft AD",
            operation: "CreateMicrosoftAD",
            create: microsoft_ad("setup-network-managed.example.com", Some("IPv4")),
            update_type: "NETWORK",
            settings: json!({ "NetworkUpdateSettings": { "NetworkType": "IPv6" } }),
            member: "NetworkType",
            before: json!("IPv4"),
            after: json!("IPv6"),
            new_value: json!(null),
            previous_value: json!(null),
        },
        SetupUpdateCase {
            // The upgrade path a client takes: the create names no network type, so the
            // directory reports the default its placement decides, and the update is what
            // moves it to a network type of its own.
            case: "the network of a directory whose create named none",
            operation: "CreateMicrosoftAD",
            create: microsoft_ad("setup-network-default.example.com", None),
            update_type: "NETWORK",
            settings: json!({ "NetworkUpdateSettings": { "NetworkType": "Dual-stack" } }),
            member: "NetworkType",
            before: json!(null),
            after: json!("Dual-stack"),
            new_value: json!(null),
            previous_value: json!(null),
        },
    ]
}

/// RULE: an update of a directory's setup applies the settings block modelled for the
/// `UpdateType` it names and records one activity per Region the directory is in — and the
/// CLOCK is what carries it out, so the directory reports the setup it had until the
/// activity reports itself applied and the value the update asked for afterwards.
#[tokio::test]
async fn a_setup_update_is_recorded_and_then_applied_to_the_directory() {
    let router = service();

    // Every row's directory is created first and brought into service, so the updates below
    // are made against directories that are all equally ready for one.
    let rows = update_rows();
    let mut directories: Vec<String> = Vec::new();
    for row in &rows {
        let created = ok(&router, row.operation, row.create.clone(), row.case).await;
        directories.push(string(&created, "DirectoryId", row.case));
    }
    for (row, directory_id) in rows.iter().zip(&directories) {
        poll_until_in_service(&router, directory_id, row.case).await;
    }

    for (row, directory_id) in rows.iter().zip(&directories) {
        let case = row.case;
        let described = describe_one(&router, directory_id, case).await;
        assert_eq!(
            described[row.member], row.before,
            "case {case:?}: expected {member} {expected} before the update, got {described}",
            member = row.member,
            expected = row.before
        );

        let mut body = json!({ "DirectoryId": directory_id, "UpdateType": row.update_type });
        for (member, value) in row
            .settings
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the row's settings are an object"))
        {
            body[member] = value.clone();
        }
        let answer = ok(&router, "UpdateDirectorySetup", body, case).await;
        assert_eq!(
            answer,
            json!({}),
            "case {case:?}: expected the modelled empty result, got {answer}"
        );

        // The activity is reported from the instant the call answers, for the update type it
        // was asked for and for the Region the directory is in — and for no other type.
        let reported = activities_of(&router, directory_id, row.update_type, case).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected one activity for the update that was asked for, got \
             {reported:?}"
        );
        let activity = &reported[0];
        assert_eq!(
            activity["Region"],
            json!(REGION),
            "case {case:?}: expected the activity in the directory's own Region, got {activity}"
        );
        assert_eq!(
            activity["Status"],
            json!(STATUS_UPDATING),
            "case {case:?}: expected the update still being applied, got {activity}"
        );
        assert_eq!(
            activity["InitiatedBy"],
            json!(INITIATED_BY_CUSTOMER),
            "case {case:?}: expected the update to be reported as the caller's, got {activity}"
        );
        assert_eq!(
            activity["NewValue"], row.new_value,
            "case {case:?}: expected NewValue {expected}, got {activity}",
            expected = row.new_value
        );
        assert_eq!(
            activity["PreviousValue"], row.previous_value,
            "case {case:?}: expected PreviousValue {expected}, got {activity}",
            expected = row.previous_value
        );
        assert!(
            !activity["StartTime"].is_null() && !activity["LastUpdatedDateTime"].is_null(),
            "case {case:?}: expected the activity's two timestamps, got {activity}"
        );
        for other in UPDATE_TYPE_CATALOG
            .iter()
            .filter(|other| **other != row.update_type)
        {
            let none = activities_of(&router, directory_id, other, case).await;
            assert!(
                none.is_empty(),
                "case {case:?}: expected no activity for {other}, got {none:?}"
            );
        }

        // The change is owed by the clock, so the directory still reports the setup it had.
        let described = describe_one(&router, directory_id, case).await;
        assert_eq!(
            described[row.member], row.before,
            "case {case:?}: expected {member} to be unchanged while the update is still \
             being applied, got {described}",
            member = row.member
        );
    }

    for (row, directory_id) in rows.iter().zip(&directories) {
        poll_until_applied(&router, directory_id, row.update_type, row.case).await;
        let described = describe_one(&router, directory_id, row.case).await;
        assert_eq!(
            described[row.member], row.after,
            "case {case:?}: expected {member} {expected} once the update is applied, got \
             {described}",
            case = row.case,
            member = row.member,
            expected = row.after
        );
        // The activity the read reports is the same record the directory settled on: one
        // entry, now in its settled status, with the value the update asked for.
        let reported = activities_of(&router, directory_id, row.update_type, row.case).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the one activity to be kept rather than added to, got \
             {reported:?}",
            case = row.case
        );
        assert_eq!(
            reported[0]["NewValue"], row.new_value,
            "case {case:?}: expected the applied activity to keep its NewValue, got {activity}",
            case = row.case,
            activity = reported[0]
        );
    }
}

/// One row of the refusal table: an update request, and the modelled error it is answered
/// with.
struct RefusalCase {
    case: String,
    body: Value,
    code: &'static str,
}

/// RULE: an update is refused when the directory does not exist, when its TYPE carries no
/// such setting, when the request names no value to apply or one that type does not admit,
/// and when the setup asked for is the one already in force — and a refusal records nothing.
#[tokio::test]
async fn a_setup_update_that_cannot_be_applied_is_refused_and_records_nothing() {
    let router = service();
    let managed = directory_in_service(&router, "setup-refusals.example.com", "the fixture").await;
    let simple = {
        let created = ok(
            &router,
            "CreateDirectory",
            json!({
                "Name": "setup-refusals-simple.example.com",
                "Password": PASSWORD,
                "Size": "Small",
                "NetworkType": "IPv4"
            }),
            "the Simple AD fixture",
        )
        .await;
        let id = string(&created, "DirectoryId", "the Simple AD fixture");
        poll_until_in_service(&router, &id, "the Simple AD fixture").await;
        id
    };

    let mut rows: Vec<RefusalCase> = Vec::new();
    // The directory is RESOLVED first: an id satisfying the modelled pattern that names no
    // stored directory is refused, whatever update type the request asks for.
    for update_type in UPDATE_TYPE_CATALOG {
        for absent in ABSENT_DIRECTORY_IDS {
            rows.push(RefusalCase {
                case: format!("{update_type} on the absent {absent}"),
                body: json!({
                    "DirectoryId": absent,
                    "UpdateType": update_type,
                    "OSUpdateSettings": { "OSVersion": "SERVER_2012" },
                    "DirectorySizeUpdateSettings": { "DirectorySize": "Large" },
                    "NetworkUpdateSettings": { "NetworkType": "IPv4" }
                }),
                code: "DirectoryDoesNotExistException",
            });
        }
    }
    for (case, directory_id, update_type, settings, code) in [
        (
            "the operating system a Managed Microsoft AD already runs",
            &managed,
            "OS",
            json!({ "OSUpdateSettings": { "OSVersion": "SERVER_2019" } }),
            "DirectoryInDesiredStateException",
        ),
        (
            "the network type a Simple AD already carries",
            &simple,
            "NETWORK",
            json!({ "NetworkUpdateSettings": { "NetworkType": "IPv4" } }),
            "DirectoryInDesiredStateException",
        ),
        (
            "a size update of a directory whose size follows from its edition",
            &managed,
            "SIZE",
            json!({ "DirectorySizeUpdateSettings": { "DirectorySize": "Large" } }),
            "UnsupportedOperationException",
        ),
        (
            "an operating-system update of a type Directory Service names none for",
            &simple,
            "OS",
            json!({ "OSUpdateSettings": { "OSVersion": "SERVER_2019" } }),
            "UnsupportedOperationException",
        ),
        (
            "an operating-system update naming no settings block",
            &managed,
            "OS",
            json!({}),
            "InvalidParameterException",
        ),
        (
            "an operating-system update naming no version",
            &managed,
            "OS",
            json!({ "OSUpdateSettings": {} }),
            "InvalidParameterException",
        ),
        (
            "a size update naming no size",
            &simple,
            "SIZE",
            json!({ "DirectorySizeUpdateSettings": {} }),
            "InvalidParameterException",
        ),
        (
            "a size update naming only another type's settings",
            &simple,
            "SIZE",
            json!({ "NetworkUpdateSettings": { "NetworkType": "Dual-stack" } }),
            "InvalidParameterException",
        ),
        (
            "a network update naming no settings block",
            &simple,
            "NETWORK",
            json!({}),
            "InvalidParameterException",
        ),
        (
            "a network update whose settings block names neither member",
            &simple,
            "NETWORK",
            json!({ "NetworkUpdateSettings": {} }),
            "InvalidParameterException",
        ),
        (
            "a network type a Simple AD does not support",
            &simple,
            "NETWORK",
            json!({ "NetworkUpdateSettings": { "NetworkType": "IPv6" } }),
            "InvalidParameterException",
        ),
        (
            "self-managed DNS servers for a directory that forwards to none",
            &managed,
            "NETWORK",
            json!({
                "NetworkUpdateSettings": {
                    "NetworkType": "IPv6",
                    "CustomerDnsIpsV6": ["2001:db8::1"]
                }
            }),
            "InvalidParameterException",
        ),
    ] {
        let mut request = json!({ "DirectoryId": directory_id, "UpdateType": update_type });
        for (member, value) in settings
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the row's settings are an object"))
        {
            request[member] = value.clone();
        }
        rows.push(RefusalCase {
            case: case.to_string(),
            body: request,
            code,
        });
    }

    for row in &rows {
        refused(
            &router,
            "UpdateDirectorySetup",
            row.body.clone(),
            row.code,
            &row.case,
        )
        .await;
    }

    // The refusal that the recorded corpus drives — an id naming no stored directory —
    // states this service's shared sentence for it, with the request id the answer itself
    // reported.
    for absent in ABSENT_DIRECTORY_IDS {
        let case = format!("the sentence for the absent {absent}");
        let (status, parsed) = call(
            &router,
            "UpdateDirectorySetup",
            json!({
                "DirectoryId": absent,
                "UpdateType": "NETWORK",
                "NetworkUpdateSettings": { "NetworkType": "IPv4" }
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the absent directory to be refused, got {status} with \
             {parsed}"
        );
        let reported = string(&parsed, "RequestId", &case);
        assert_eq!(
            message(&parsed, &case),
            unknown_directory(absent, &reported),
            "case {case:?}: expected this service's unknown-directory sentence, got {parsed}"
        );
    }

    // Nothing any of those refusals asked for was recorded: neither directory holds an
    // activity, and both report the setup they were created with.
    for (case, directory_id, member, expected) in [
        ("the Managed Microsoft AD", &managed, "OsVersion", json!("SERVER_2019")),
        ("the Simple AD", &simple, "Size", json!("Small")),
        ("the Simple AD's network", &simple, "NetworkType", json!("IPv4")),
    ] {
        for update_type in UPDATE_TYPE_CATALOG {
            let reported = activities_of(&router, directory_id, update_type, case).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected no {update_type} activity after the refusals, got \
                 {reported:?}"
            );
        }
        let described = describe_one(&router, directory_id, case).await;
        assert_eq!(
            described[member], expected,
            "case {case:?}: expected {member} to be left as it was, got {described}"
        );
    }
}

/// RULE: a directory takes one update of its setup at a time, and only once it is in
/// service: an update of a directory that is still being built is refused as unavailable,
/// and a second update while the first is still being applied is refused as the update
/// already in progress — then served once that update has been applied.
#[tokio::test]
async fn a_directory_takes_one_setup_update_at_a_time() {
    let router = service();
    let case = "a directory still being built";
    let directory = create_microsoft_ad(
        &router,
        minimal_microsoft_ad("setup-serialized.example.com"),
        case,
    )
    .await;

    // The create answers while the directory's servers are still coming up, so an update
    // that reaches it then is refused as unavailable rather than queued.
    refused(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "OS",
            "OSUpdateSettings": { "OSVersion": "SERVER_2012" }
        }),
        "DirectoryUnavailableException",
        case,
    )
    .await;

    poll_until_in_service(&router, &directory, case).await;
    let case = "the first update";
    ok(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "OS",
            "OSUpdateSettings": { "OSVersion": "SERVER_2012" }
        }),
        case,
    )
    .await;

    // A second change while the first is still being applied is refused, whatever part of
    // the setup it asks about, and records nothing of its own.
    let case = "a second update while the first is still being applied";
    refused(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "NETWORK",
            "NetworkUpdateSettings": { "NetworkType": "IPv6" }
        }),
        "ClientException",
        case,
    )
    .await;
    let reported = activities_of(&router, &directory, "NETWORK", case).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: expected the refused update to record nothing, got {reported:?}"
    );

    poll_until_applied(&router, &directory, "OS", "the first update").await;
    let case = "the second update, once the first has been applied";
    ok(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "NETWORK",
            "NetworkUpdateSettings": { "NetworkType": "IPv6" }
        }),
        case,
    )
    .await;
    let reported = activities_of(&router, &directory, "NETWORK", case).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the update to be recorded once the directory was free, got \
         {reported:?}"
    );
}

/// The manual snapshots `DescribeSnapshots` reports for one directory.
async fn snapshots_of(router: &MultiServiceRouter, directory_id: &str, case: &str) -> Vec<Value> {
    let answer = ok(
        router,
        "DescribeSnapshots",
        json!({ "DirectoryId": directory_id }),
        case,
    )
    .await;
    answer["Snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected Snapshots, got {answer}"))
        .clone()
}

/// RULE: `CreateSnapshotBeforeUpdate` "specifies whether to create a directory snapshot
/// before performing the update", so a request that asks for one gets a manual snapshot of
/// the directory taken and a request that does not asks for none — and once the directory's
/// manual snapshot quota is reached, the request is refused with nothing recorded.
#[tokio::test]
async fn a_snapshot_is_taken_before_the_update_only_when_the_request_asks_for_one() {
    let router = service();
    let case = "the fixture";
    let created = ok(
        &router,
        "CreateDirectory",
        json!({
            "Name": "setup-snapshots.example.com",
            "Password": PASSWORD,
            "Size": "Small"
        }),
        case,
    )
    .await;
    let directory = string(&created, "DirectoryId", case);
    poll_until_in_service(&router, &directory, case).await;
    assert!(
        snapshots_of(&router, &directory, case).await.is_empty(),
        "case {case:?}: expected a fresh directory to hold no snapshot"
    );

    // An update that does not ask for a snapshot takes none.
    let case = "an update that asks for no snapshot";
    ok(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "SIZE",
            "DirectorySizeUpdateSettings": { "DirectorySize": "Large" }
        }),
        case,
    )
    .await;
    assert!(
        snapshots_of(&router, &directory, case).await.is_empty(),
        "case {case:?}: expected no snapshot to have been taken"
    );
    poll_until_applied(&router, &directory, "SIZE", case).await;

    // One that does gets the directory snapshotted, as a manual snapshot of that directory.
    let case = "an update that asks for a snapshot";
    ok(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "SIZE",
            "DirectorySizeUpdateSettings": { "DirectorySize": "Small" },
            "CreateSnapshotBeforeUpdate": true
        }),
        case,
    )
    .await;
    let taken = snapshots_of(&router, &directory, case).await;
    assert_eq!(
        taken.len(),
        1,
        "case {case:?}: expected the snapshot the request asked for, got {taken:?}"
    );
    assert_eq!(
        taken[0]["DirectoryId"],
        json!(&directory),
        "case {case:?}: expected the snapshot to be of the directory being updated, got \
         {snapshot}",
        snapshot = taken[0]
    );
    assert_eq!(
        taken[0]["Type"],
        json!("Manual"),
        "case {case:?}: expected a manual snapshot, got {snapshot}",
        snapshot = taken[0]
    );
    poll_until_applied(&router, &directory, "SIZE", case).await;

    // The quota the modelled `SnapshotLimitExceededException` describes is the directory's
    // own: once it is reached, the update that would snapshot first is refused and neither
    // the snapshot nor the update is recorded.
    let case = "filling the directory's manual snapshot quota";
    while snapshots_of(&router, &directory, case).await.len() < MANUAL_SNAPSHOT_QUOTA {
        ok(
            &router,
            "CreateSnapshot",
            json!({ "DirectoryId": &directory }),
            case,
        )
        .await;
    }
    let case = "an update that asks for a snapshot past the quota";
    refused(
        &router,
        "UpdateDirectorySetup",
        json!({
            "DirectoryId": &directory,
            "UpdateType": "SIZE",
            "DirectorySizeUpdateSettings": { "DirectorySize": "Large" },
            "CreateSnapshotBeforeUpdate": true
        }),
        "SnapshotLimitExceededException",
        case,
    )
    .await;
    assert_eq!(
        snapshots_of(&router, &directory, case).await.len(),
        MANUAL_SNAPSHOT_QUOTA,
        "case {case:?}: expected the refusal to take no snapshot"
    );
    let reported = activities_of(&router, &directory, "SIZE", case).await;
    assert_eq!(
        reported.len(),
        2,
        "case {case:?}: expected only the two updates that were served to be recorded, got \
         {reported:?}"
    );
    let described = describe_one(&router, &directory, case).await;
    assert_eq!(
        described["Size"],
        json!("Small"),
        "case {case:?}: expected the refused update to leave the size as the last applied \
         one, got {described}"
    );
}

// ---------------------------------------------------------------------------
// RULE: a read that resolves ONE directory by id answers the not-found refusal it models
// for an id whose directory the account no longer holds — from the instant `DeleteDirectory`
// takes it out of service, through every stage of the teardown and on past the record
// leaving the store. `DescribeDirectories`, the listing a delete-and-wait client reads its
// own teardown off, is the one read that still reports the record and the stage it has
// reached.
// ---------------------------------------------------------------------------

/// One read of the table below: the operation, the members it needs beside `DirectoryId`,
/// and the modelled error code it refuses an unresolvable directory with — each read's own,
/// from its handler's modelled error set.
struct DirectoryRead {
    operation: &'static str,
    members: Value,
    refusal: &'static str,
}

/// Every read of this service that resolves ONE directory by id and reports something about
/// it, with the not-found error each one models
/// (`smithy_query(query="operation", operation="DescribeUpdateDirectory,DescribeSettings,\
/// DescribeRegions,DescribeDomainControllers,DescribeConditionalForwarders,ListIpRoutes,\
/// ListCertificates,DescribeDirectoryDataAccess,DescribeCAEnrollmentPolicy")`).
fn directory_reads() -> Vec<DirectoryRead> {
    vec![
        DirectoryRead {
            operation: "DescribeUpdateDirectory",
            members: json!({ "UpdateType": "OS" }),
            refusal: "DirectoryDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeSettings",
            members: json!({}),
            refusal: "DirectoryDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeRegions",
            members: json!({}),
            refusal: "DirectoryDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeDomainControllers",
            members: json!({}),
            refusal: "EntityDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeConditionalForwarders",
            members: json!({}),
            refusal: "EntityDoesNotExistException",
        },
        DirectoryRead {
            operation: "ListIpRoutes",
            members: json!({}),
            refusal: "EntityDoesNotExistException",
        },
        DirectoryRead {
            operation: "ListCertificates",
            members: json!({}),
            refusal: "DirectoryDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeDirectoryDataAccess",
            members: json!({}),
            refusal: "DirectoryDoesNotExistException",
        },
        DirectoryRead {
            operation: "DescribeCAEnrollmentPolicy",
            members: json!({}),
            refusal: "DirectoryDoesNotExistException",
        },
    ]
}

/// The request body one read of `directory_id` carries.
fn read_body(read: &DirectoryRead, directory_id: &str) -> Value {
    let mut body = read.members.clone();
    body["DirectoryId"] = json!(directory_id);
    body
}

#[tokio::test]
async fn a_deleted_directory_is_refused_by_every_read_that_resolves_one() {
    let router = service();
    let directory = directory_in_service(&router, "updates-deleted.example.com", "the fixture").await;

    // The control: while the account holds the directory, every one of these reads answers
    // for it, so the refusals below come from the delete and not from the read.
    for read in directory_reads() {
        let case = format!("{} on a directory in service", read.operation);
        ok(&router, read.operation, read_body(&read, &directory), &case).await;
    }

    ok(
        &router,
        "DeleteDirectory",
        json!({ "DirectoryId": &directory }),
        "the delete",
    )
    .await;

    // The three conditions the rule spans, in the order the clock reaches them: the record
    // reporting each stage of the teardown, and then the record gone from the store
    // altogether. Each is waited for as a CONDITION, so no case depends on how fast the host
    // runs.
    for condition in ["Deleting", "Deleted", "gone from the store"] {
        match condition {
            "gone from the store" => {
                poll_until_absent(&router, &directory, condition).await;
            }
            stage => {
                poll_until_reported_stage(&router, &directory, stage, condition).await;
                // The contrast: the listing a delete-and-wait client polls still reports the
                // record, which is the whole reason the record outlives the delete.
                assert_eq!(
                    reported_stage(&router, &directory, condition).await.as_deref(),
                    Some(stage),
                    "case {condition:?}: expected DescribeDirectories to report the teardown \
                     stage"
                );
            }
        }

        for read in directory_reads() {
            let case = format!("{} once the directory is {condition}", read.operation);
            let (status, parsed) = call(&router, read.operation, read_body(&read, &directory)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the deleted directory to be refused, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default();
            assert!(
                wire_type.contains(read.refusal),
                "case {case:?}: expected {}, got {parsed}",
                read.refusal
            );
            let reported = string(&parsed, "RequestId", &case);
            assert_eq!(
                message(&parsed, &case),
                unknown_directory(&directory, &reported),
                "case {case:?}: expected this service's unknown-directory sentence, got \
                 {parsed}"
            );
        }
    }
}
