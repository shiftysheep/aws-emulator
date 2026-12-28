// SPDX-License-Identifier: CC0-1.0

//! What a State Manager association WRITE refuses before it persists anything: the platform
//! of the managed nodes it was written for, the form the association it updates was created
//! in, the bucket its output location names, and the two versions a write resolves (the
//! association's and the document's).
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so a refusal that is not computed from persisted state
//! cannot pass.
//!
//! The rules under test, each asserted over a table whose rows differ along what the rule
//! generalises over — which document, which platform, which naming form, which write, which
//! bucket, and which version selector:
//!
//! * a write that binds a document to a managed node it NAMES is refused
//!   `UnsupportedPlatformType` when the platforms that document declares leave out the
//!   platform the node registered, and nothing is persisted;
//! * an association a create named a node for through the deprecated `InstanceId` member is
//!   not updatable at all: `UpdateAssociation` on it is refused `InvalidUpdate` and leaves it
//!   as its create wrote it;
//! * an output location has to name a bucket the object store really holds, and a location
//!   that names none leaves the association's previous version and previous location alone;
//! * the stale-`AssociationVersion` refusal names the version the call sent and the
//!   association it addressed;
//! * the unknown-`DocumentVersion` refusal names the version the call sent and the version
//!   the document holds last.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router_with_engine, REGION};
use crate::state_manager_associations::hold_bucket;

/// A command document Systems Manager publishes whose every parameter carries a default and
/// whose plugin restricts it to no platform, so it is served for a node of any platform
/// (`state::PUBLISHED_DOCUMENTS`).
const ANY_PLATFORM: &str = "AWS-UpdateSSMAgent";

/// A command document Systems Manager publishes for Windows nodes and no other platform
/// (`state::published_document_platform_types`), whose catalogue body declares no parameter.
const PUBLISHED_WINDOWS: &str = "AWS-InstallApplication";

/// A document of this account whose only schema 1.2 plugin is a Windows-only one, so the
/// platforms it declares are `["Windows"]` alone
/// (`state::document_platforms::plugin_platform_types`).
const WINDOWS_PLUGIN: &str = "WindowsOnlyPluginDocument";

/// A document of this account whose only schema 2.2 step runs through a Unix-like shell, so
/// the platforms it declares are `["Linux", "MacOS"]` (same reading).
const UNIX_STEPS: &str = "UnixOnlyStepsDocument";

/// A node registered running Windows.
const WINDOWS_NODE: &str = "i-0aaa1111";

/// A node registered running Linux.
const LINUX_NODE: &str = "i-0bbb2222";

/// A node registered running macOS, the third value the modelled `PlatformType` enum
/// declares.
const MACOS_NODE: &str = "i-0ccc3333";

/// A node that has registered without reporting a platform at all.
const SILENT_NODE: &str = "i-0ddd4444";

/// A node id this Region holds no node of.
const UNKNOWN_NODE: &str = "i-0eee5555";

/// A bucket the object store holds.
const HELD_BUCKET: &str = "association-output-held";

/// The sentence AWS refuses a document a named node's platform does not run with, spelled out
/// here rather than taken from the production formatter, so a change to its FIXED text fails
/// this suite and not only a change to the facts it interpolates.
fn unsupported_platform_sentence(instance_id: &str, platform: &str) -> String {
    format!("Cannot perform operation for instance id {instance_id} of platform type {platform}")
}

/// The sentence AWS refuses an update of an association created with an instance id with
/// (fixed text with no variable part). Spelled out for the same reason.
const UPDATE_NOT_SUPPORTED: &str =
    "Update not supported for the association that was created with instance id.";

/// The sentence AWS refuses a superseded `AssociationVersion` with, spelled out for the same
/// reason; the association id appears twice.
fn version_not_latest_sentence(version: &str, association_id: &str) -> String {
    format!(
        "Version {version} provided for association {association_id} is not latest. Please \
         provide the latest version to update association {association_id}"
    )
}

/// The sentence AWS refuses a `DocumentVersion` the document holds none of with, spelled out
/// for the same reason.
fn invalid_document_version_sentence(version: &str, latest: u64) -> String {
    format!("Document version: {version} is invalid, latest version is {latest}")
}

/// The body of [`WINDOWS_PLUGIN`].
fn windows_plugin_content() -> String {
    json!({
        "schemaVersion": "1.2",
        "description": "Install an application through the Windows-only plugin.",
        "runtimeConfig": {
            "aws:applications": {
                "properties": [{
                    "id": "0.aws:applications",
                    "action": "Install",
                    "source": "https://example.invalid/app.msi",
                }]
            }
        }
    })
    .to_string()
}

/// The body of [`UNIX_STEPS`].
fn unix_steps_content() -> String {
    json!({
        "schemaVersion": "2.2",
        "description": "Run a shell script.",
        "mainSteps": [{
            "action": "aws:runShellScript",
            "name": "runShell",
            "inputs": { "runCommand": ["echo hi"] },
        }]
    })
    .to_string()
}

/// A schema 2.2 command document body carrying `description`, so two versions of one
/// document differ in content without differing in anything else.
fn versioned_content(description: &str) -> String {
    json!({
        "schemaVersion": "2.2",
        "description": description,
        "mainSteps": [{
            "action": "aws:runShellScript",
            "name": "runShell",
            "inputs": { "runCommand": ["echo hi"] },
        }]
    })
    .to_string()
}

/// Register one online EC2 node of `platform` in [`REGION`], the way the node's own
/// registration would — a node enters the inventory only by registering, and no public
/// operation of this service registers one. `platform` is `None` for a node that has
/// reported no `PlatformType`.
fn register_node(engine: &Arc<engine::InMemoryEngine>, id: &str, platform: Option<&str>) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut record = ManagedNodeRecord::registering(id, RESOURCE_TYPE_EC2_INSTANCE, at);
    record.properties.platform_type = platform.map(str::to_string);
    record.properties.ping_status = Some("Online".to_string());
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(REGION, record),
        "a seeded node must carry the node id it is stored under"
    );
}

/// One call that must be served, answering with its parsed body.
async fn served(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served, got {status} with {parsed}"
    );
    parsed
}

/// The id of an association created with `body`.
async fn association_id(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    served(router, case, "CreateAssociation", body).await["AssociationDescription"]
        ["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create mints an association id"))
        .to_string()
}

/// Assert `response` is a 400 of `code` carrying `expected`.
fn assert_refused(case: &str, status: u16, response: &Value, code: &str, expected: &str) {
    assert_eq!(
        (status, error_code(response).as_str()),
        (400, code),
        "case {case:?}: expected 400 {code}, got {status} with {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// How many associations [`REGION`] holds, read through the listing a client reads.
async fn association_count(router: &MultiServiceRouter, case: &str) -> usize {
    let listed = served(router, case, "ListAssociations", &json!({})).await;
    listed["Associations"]
        .as_array()
        .map_or(0, |associations| associations.len())
}

/// The association `association_id` names, as its reader reports it.
async fn described(router: &MultiServiceRouter, case: &str, association_id: &str) -> Value {
    served(
        router,
        case,
        "DescribeAssociation",
        &json!({ "AssociationId": association_id }),
    )
    .await["AssociationDescription"]
        .clone()
}

/// A router holding the four documents and the five nodes the platform rows are written
/// against, beside the engine it is mounted on.
async fn platform_harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = router_with_engine();
    for (name, content) in [
        (WINDOWS_PLUGIN, windows_plugin_content()),
        (UNIX_STEPS, unix_steps_content()),
    ] {
        served(
            &router,
            name,
            "CreateDocument",
            &json!({ "Name": name, "Content": content, "DocumentType": "Command" }),
        )
        .await;
    }
    for (node, platform) in [
        (WINDOWS_NODE, Some("Windows")),
        (LINUX_NODE, Some("Linux")),
        (MACOS_NODE, Some("MacOS")),
        (SILENT_NODE, None),
    ] {
        register_node(&engine, node, platform);
    }
    (router, engine)
}

/// One platform row: the document a write binds, the node it names it for, and the platform
/// the refusal names — or `None` for a write the service serves.
struct PlatformRow {
    case: &'static str,
    document: &'static str,
    node: &'static str,
    /// Whether the node is named through a target (`Key=InstanceIds`) rather than through the
    /// deprecated `InstanceId` member: the two spellings of the same selection.
    by_target: bool,
    refused_platform: Option<&'static str>,
}

/// The table: both naming forms, documents restricted to one platform, to two, and to none,
/// over every platform the modelled `PlatformType` enum declares, plus a node that reported
/// no platform and an id no node answers to.
fn platform_rows() -> Vec<PlatformRow> {
    vec![
        PlatformRow {
            case: "a Windows-only document named for a Linux node",
            document: WINDOWS_PLUGIN,
            node: LINUX_NODE,
            by_target: false,
            refused_platform: Some("Linux"),
        },
        PlatformRow {
            case: "a Windows-only document targeted at a Linux node",
            document: WINDOWS_PLUGIN,
            node: LINUX_NODE,
            by_target: true,
            refused_platform: Some("Linux"),
        },
        PlatformRow {
            case: "a Windows-only document named for a macOS node",
            document: WINDOWS_PLUGIN,
            node: MACOS_NODE,
            by_target: false,
            refused_platform: Some("MacOS"),
        },
        PlatformRow {
            case: "a Windows-only document named for a Windows node",
            document: WINDOWS_PLUGIN,
            node: WINDOWS_NODE,
            by_target: false,
            refused_platform: None,
        },
        PlatformRow {
            case: "a document Systems Manager publishes for Windows, on a Linux node",
            document: PUBLISHED_WINDOWS,
            node: LINUX_NODE,
            by_target: false,
            refused_platform: Some("Linux"),
        },
        PlatformRow {
            case: "a document Systems Manager publishes for Windows, on a Windows node",
            document: PUBLISHED_WINDOWS,
            node: WINDOWS_NODE,
            by_target: true,
            refused_platform: None,
        },
        PlatformRow {
            case: "a Unix-only document named for a Windows node",
            document: UNIX_STEPS,
            node: WINDOWS_NODE,
            by_target: false,
            refused_platform: Some("Windows"),
        },
        PlatformRow {
            case: "a Unix-only document named for one of the two platforms it declares",
            document: UNIX_STEPS,
            node: MACOS_NODE,
            by_target: false,
            refused_platform: None,
        },
        PlatformRow {
            case: "a document restricted to no platform, on a Linux node",
            document: ANY_PLATFORM,
            node: LINUX_NODE,
            by_target: false,
            refused_platform: None,
        },
        PlatformRow {
            case: "a document restricted to no platform, on a Windows node",
            document: ANY_PLATFORM,
            node: WINDOWS_NODE,
            by_target: false,
            refused_platform: None,
        },
        PlatformRow {
            case: "a Windows-only document named for a node that reported no platform",
            document: WINDOWS_PLUGIN,
            node: SILENT_NODE,
            by_target: false,
            refused_platform: None,
        },
        PlatformRow {
            case: "a Windows-only document named for an id no node answers to",
            document: WINDOWS_PLUGIN,
            node: UNKNOWN_NODE,
            by_target: false,
            refused_platform: None,
        },
    ]
}

/// The value [`PUBLISHED_WINDOWS`] requires for the one parameter its published body
/// declares without a default (`source`, "(Required) The URL of the .msi file to install.").
fn published_windows_parameters() -> Value {
    json!({ "source": ["https://example.invalid/app.msi"] })
}

/// The create one platform row asks for, in the naming form that row uses.
fn platform_request(row: &PlatformRow) -> Value {
    let mut request = if row.by_target {
        json!({
            "Name": row.document,
            "Targets": [{ "Key": "InstanceIds", "Values": [row.node] }],
        })
    } else {
        json!({ "Name": row.document, "InstanceId": row.node })
    };
    if row.document == PUBLISHED_WINDOWS {
        request["Parameters"] = published_windows_parameters();
    }
    request
}

/// RULE: a write that binds a document to a managed node it NAMES is refused
/// `UnsupportedPlatformType` — naming that node and the platform it registered — when the
/// platforms the document declares leave that platform out, and nothing is persisted.
#[tokio::test]
async fn an_association_write_refuses_the_platform_the_named_node_runs() {
    for row in platform_rows() {
        let expected = row
            .refused_platform
            .map(|platform| unsupported_platform_sentence(row.node, platform));
        let request = platform_request(&row);

        // The single create.
        let (router, _engine) = platform_harness().await;
        let (status, parsed) = call(&router, "CreateAssociation", &request).await;
        match &expected {
            Some(message) => {
                assert_refused(
                    row.case,
                    status,
                    &parsed,
                    "UnsupportedPlatformType",
                    message,
                );
                assert_eq!(
                    association_count(&router, row.case).await,
                    0,
                    "case {:?}: a refused create persists no association",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the create to be served, got {status} with {parsed}",
                    row.case
                );
                assert_eq!(
                    association_count(&router, row.case).await,
                    1,
                    "case {:?}: a served create persists the association",
                    row.case
                );
            }
        }

        // The BATCH is held to the same reading, and answers it as the OPERATION's error
        // rather than as one entry's `Failed` report.
        let (router, _engine) = platform_harness().await;
        let (status, parsed) = call(
            &router,
            "CreateAssociationBatch",
            &json!({ "Entries": [request] }),
        )
        .await;
        match &expected {
            Some(message) => {
                assert_refused(
                    row.case,
                    status,
                    &parsed,
                    "UnsupportedPlatformType",
                    message,
                );
                assert_eq!(
                    association_count(&router, row.case).await,
                    0,
                    "case {:?}: a refused batch persists no association",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the batch to be served, got {status} with {parsed}",
                    row.case
                );
                assert_eq!(
                    parsed["Failed"],
                    json!([]),
                    "case {:?}: expected no failed entry, got {parsed}",
                    row.case
                );
            }
        }
    }
}

/// RULE: an association a create named a node for through the deprecated `InstanceId` member
/// is not updatable — every `UpdateAssociation` on it is refused `InvalidUpdate` and leaves
/// it exactly as its create wrote it — while one created through targets IS updatable.
#[tokio::test]
async fn an_association_created_with_an_instance_id_cannot_be_updated() {
    let (router, engine) = router_with_engine();
    register_node(&engine, LINUX_NODE, Some("Linux"));
    register_node(&engine, MACOS_NODE, Some("MacOS"));

    // The same association in the two ways a create names a node for one: through the
    // deprecated member, and through an entry of a batch that names it the same way.
    let named = association_id(
        &router,
        "an association created with an instance id",
        &json!({ "Name": ANY_PLATFORM, "InstanceId": LINUX_NODE }),
    )
    .await;
    let batched = served(
        &router,
        "a batch entry created with an instance id",
        "CreateAssociationBatch",
        &json!({ "Entries": [{ "Name": ANY_PLATFORM, "InstanceId": MACOS_NODE }] }),
    )
    .await["Successful"][0]["AssociationId"]
        .as_str()
        .expect("the batch created the entry")
        .to_string();
    // An association whose nodes are named by CRITERIA, which an update does change.
    let targeted = association_id(
        &router,
        "an association created with targets",
        &json!({
            "Name": ANY_PLATFORM,
            "Targets": [{ "Key": "InstanceIds", "Values": [LINUX_NODE] }],
        }),
    )
    .await;

    // (case, the update) — the members an update may change, over both associations created
    // with an instance id.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a schedule for an instance-id association",
            json!({ "AssociationId": named, "ScheduleExpression": "rate(1 day)" }),
        ),
        (
            "a name for an instance-id association",
            json!({ "AssociationId": named, "AssociationName": "renamed" }),
        ),
        (
            "a document version for an instance-id association",
            json!({ "AssociationId": named, "DocumentVersion": "$LATEST" }),
        ),
        (
            "targets for an instance-id association",
            json!({
                "AssociationId": named,
                "Targets": [{ "Key": "InstanceIds", "Values": [MACOS_NODE] }],
            }),
        ),
        (
            "a call carrying nothing but the id",
            json!({ "AssociationId": named }),
        ),
        (
            "a schedule for an instance-id association a batch created",
            json!({ "AssociationId": batched, "ScheduleExpression": "rate(1 day)" }),
        ),
    ];
    for (case, body) in rows {
        let (status, parsed) = call(&router, "UpdateAssociation", &body).await;
        assert_refused(
            case,
            status,
            &parsed,
            "InvalidUpdate",
            UPDATE_NOT_SUPPORTED,
        );
    }

    // Neither association moved: each still holds the version its create minted and carries
    // no schedule.
    for (case, id) in [
        ("the association created with an instance id", &named),
        ("the one a batch created with an instance id", &batched),
    ] {
        let held = described(&router, case, id).await;
        assert_eq!(
            held["AssociationVersion"],
            json!("1"),
            "case {case:?}: a refused update mints no version, got {held}"
        );
        assert!(
            held["ScheduleExpression"].is_null(),
            "case {case:?}: a refused update stores no schedule, got {held}"
        );
    }

    // The association created through criteria takes the same update.
    let updated = served(
        &router,
        "an update of a targeted association",
        "UpdateAssociation",
        &json!({ "AssociationId": targeted, "ScheduleExpression": "rate(1 day)" }),
    )
    .await["AssociationDescription"]
        .clone();
    assert_eq!(
        (
            updated["AssociationVersion"].clone(),
            updated["ScheduleExpression"].clone()
        ),
        (json!("2"), json!("rate(1 day)")),
        "an association created with targets is updatable, got {updated}"
    );
}

/// RULE: an association's output location has to name a bucket the object store really
/// holds; one that names none is refused `InvalidOutputLocation` — the error code alone,
/// since the modelled shape carries no message member — and the association keeps the
/// version and the location it already had.
#[tokio::test]
async fn an_association_output_location_has_to_name_a_bucket_that_is_there() {
    let (router, engine) = router_with_engine();
    hold_bucket(&engine, HELD_BUCKET);
    let held = association_id(
        &router,
        "an association with an output location",
        &json!({
            "Name": ANY_PLATFORM,
            "OutputLocation": { "S3Location": {
                "OutputS3BucketName": HELD_BUCKET,
                "OutputS3KeyPrefix": "first",
            }},
        }),
    )
    .await;

    // (case, the location) — a bucket nothing answers to, in two spellings, and a location
    // naming no bucket at all.
    let refused: Vec<(&str, Value)> = vec![
        (
            "a bucket the object store does not hold",
            json!({ "S3Location": {
                "OutputS3BucketName": "no-such-association-bucket",
                "OutputS3KeyPrefix": "second",
            }}),
        ),
        (
            "another bucket nothing answers to",
            json!({ "S3Location": { "OutputS3BucketName": "absent-output-bucket" }}),
        ),
        (
            "a location naming no bucket at all",
            json!({ "S3Location": { "OutputS3KeyPrefix": "second" }}),
        ),
    ];
    for (case, location) in &refused {
        // The UPDATE of an association that already has a location.
        let (status, parsed) = call(
            &router,
            "UpdateAssociation",
            &json!({ "AssociationId": held, "OutputLocation": location }),
        )
        .await;
        assert_refused(case, status, &parsed, "InvalidOutputLocation", "");
        // The CREATE is held to the same reading.
        let (status, parsed) = call(
            &router,
            "CreateAssociation",
            &json!({ "Name": ANY_PLATFORM, "OutputLocation": location }),
        )
        .await;
        assert_refused(case, status, &parsed, "InvalidOutputLocation", "");
        // And an entry of a batch is a fault of the REQUEST, so the call is refused in whole
        // with the same modelled error.
        let (status, parsed) = call(
            &router,
            "CreateAssociationBatch",
            &json!({
                "Entries": [{ "Name": ANY_PLATFORM, "OutputLocation": location }],
            }),
        )
        .await;
        assert_refused(case, status, &parsed, "InvalidOutputLocation", "");
    }

    // Nothing the refusals above carried reached the store: the association still holds the
    // version and the location its create wrote.
    let kept = described(&router, "the association after the refusals", &held).await;
    assert_eq!(
        (
            kept["AssociationVersion"].clone(),
            kept["OutputLocation"].clone()
        ),
        (
            json!("1"),
            json!({ "S3Location": {
                "OutputS3BucketName": HELD_BUCKET,
                "OutputS3KeyPrefix": "first",
            }})
        ),
        "a refused update leaves the association alone, got {kept}"
    );
    assert_eq!(
        association_count(&router, "after the refused creates").await,
        1,
        "a refused create persists no association"
    );

    // A location naming the bucket that IS there is applied.
    let applied = served(
        &router,
        "an output location naming a bucket that is there",
        "UpdateAssociation",
        &json!({
            "AssociationId": held,
            "OutputLocation": { "S3Location": {
                "OutputS3BucketName": HELD_BUCKET,
                "OutputS3KeyPrefix": "second",
            }},
        }),
    )
    .await["AssociationDescription"]
        .clone();
    assert_eq!(
        (
            applied["AssociationVersion"].clone(),
            applied["OutputLocation"]["S3Location"]["OutputS3KeyPrefix"].clone()
        ),
        (json!("2"), json!("second")),
        "the location naming a held bucket is stored, got {applied}"
    );
}

/// RULE: the stale-`AssociationVersion` refusal names the version the call submitted and the
/// association it addressed, and the association stays on the version it holds.
#[tokio::test]
async fn the_stale_association_version_refusal_names_the_version_and_the_association() {
    let (router, _engine) = router_with_engine();
    let held = association_id(
        &router,
        "the association to update",
        &json!({ "Name": ANY_PLATFORM }),
    )
    .await;

    // (case, the selector, whether it is refused, the version the association holds
    // afterwards): `$LATEST` and an omitted member are served, and every other spelling is
    // refused — including a version the association has never minted.
    let rows: Vec<(&str, Option<&str>, bool, &str)> = vec![
        ("the version in force", Some("1"), false, "2"),
        ("$LATEST", Some("$LATEST"), false, "3"),
        ("no selector at all", None, false, "4"),
        ("the version the first update superseded", Some("1"), true, "4"),
        ("the version the second update superseded", Some("2"), true, "4"),
        ("a version the association has never minted", Some("9"), true, "4"),
    ];
    for (case, selector, refused, afterwards) in rows {
        let mut body = json!({ "AssociationId": held });
        if let Some(selector) = selector {
            body["AssociationVersion"] = json!(selector);
        }
        let (status, parsed) = call(&router, "UpdateAssociation", &body).await;
        if refused {
            assert_refused(
                case,
                status,
                &parsed,
                "InvalidAssociationVersion",
                &version_not_latest_sentence(selector.unwrap_or_default(), &held),
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {parsed}"
            );
        }
        // A refused update leaves the association on the version it held; a served one moves
        // it to the version it appended.
        let in_force = described(&router, case, &held).await["AssociationVersion"].clone();
        assert_eq!(
            in_force,
            json!(afterwards),
            "case {case:?}: expected the association to hold version {afterwards}, got \
             {in_force}"
        );
    }
}

/// RULE: pinning an association to a `DocumentVersion` the document holds no version of is
/// refused `InvalidDocumentVersion`, naming the version the call sent and the version that
/// document holds last.
#[tokio::test]
async fn the_unknown_document_version_refusal_names_the_latest_version() {
    let (router, _engine) = router_with_engine();
    // Two documents of this account: one left at the version its create minted, and one an
    // update appended a second version to.
    let single = "SingleVersionDocument";
    let appended = "TwoVersionDocument";
    for name in [single, appended] {
        served(
            &router,
            name,
            "CreateDocument",
            &json!({
                "Name": name,
                "Content": versioned_content("version one"),
                "DocumentType": "Command",
            }),
        )
        .await;
    }
    served(
        &router,
        appended,
        "UpdateDocument",
        &json!({ "Name": appended, "Content": versioned_content("version two") }),
    )
    .await;
    let held = association_id(
        &router,
        "the association to re-pin",
        &json!({ "Name": appended }),
    )
    .await;

    // (case, the document, the selector, the version that document holds last, or `None` for
    // a selector the document does hold).
    let rows: Vec<(&str, &str, &str, Option<u64>)> = vec![
        (
            "one past the versions a two-version document holds",
            appended,
            "3",
            Some(2),
        ),
        (
            "far past them",
            appended,
            "99",
            Some(2),
        ),
        (
            "one past the single version a document holds",
            single,
            "2",
            Some(1),
        ),
        ("the version a document was created with", appended, "1", None),
        ("the version an update appended", appended, "2", None),
        ("the newest version, by selector", appended, "$LATEST", None),
        ("the default version, by selector", appended, "$DEFAULT", None),
    ];
    for (case, document, selector, latest) in rows {
        let expected = latest.map(|latest| invalid_document_version_sentence(selector, latest));
        // The CREATE, the entry of a BATCH and the UPDATE are held to one reading, so each
        // row is sent through all three. The update re-pins the association to a version of
        // the document it already applies.
        let writes: Vec<(&str, &str, Value)> = vec![
            (
                "create",
                "CreateAssociation",
                json!({ "Name": document, "DocumentVersion": selector }),
            ),
            (
                "update",
                "UpdateAssociation",
                json!({
                    "AssociationId": held,
                    "Name": document,
                    "DocumentVersion": selector,
                }),
            ),
        ];
        for (write, operation, body) in writes {
            // Only the version of the document the association ALREADY applies can be
            // re-pinned by an update, so a served row of the other document is left to the
            // create.
            if write == "update" && expected.is_none() && document != appended {
                continue;
            }
            let case = format!("{case} ({write})");
            let (status, parsed) = call(&router, operation, &body).await;
            match &expected {
                Some(message) => {
                    assert_refused(
                        &case,
                        status,
                        &parsed,
                        "InvalidDocumentVersion",
                        message,
                    );
                }
                None => assert_eq!(
                    status, 200,
                    "case {case:?}: expected the write to be served, got {status} with \
                     {parsed}"
                ),
            }
        }
        // The batch states the same sentence for the entry it could not create — as the
        // operation's own refusal, because a version the document does not carry is a fault
        // of the REQUEST.
        let (status, parsed) = call(
            &router,
            "CreateAssociationBatch",
            &json!({
                "Entries": [{ "Name": document, "DocumentVersion": selector }],
            }),
        )
        .await;
        match &expected {
            Some(message) => assert_refused(
                case,
                status,
                &parsed,
                "InvalidDocumentVersion",
                message.as_str(),
            ),
            None => assert_eq!(
                parsed["Failed"],
                json!([]),
                "case {case:?}: expected no failed entry, got {parsed}"
            ),
        }
    }
}
