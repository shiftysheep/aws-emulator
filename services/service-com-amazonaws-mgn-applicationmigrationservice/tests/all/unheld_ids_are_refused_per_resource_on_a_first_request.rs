// SPDX-License-Identifier: CC0-1.0

//! What an operation that ADDRESSES a resource by its typed id answers for an id the account
//! holds no such resource under, on a client's first request after its onboarding call — nothing
//! else called on the emulator ahead of it — end to end over HTTP.
//!
//! THE RULE UNDER TEST: an account an `InitializeService` call recorded an onboarding for is one
//! this service is initialized in, so the account precondition is NOT the answer for a
//! request acting on it; an operation that resolves a typed id against the account's records
//! answers an id the account holds no such resource under with the resource-not-found refusal
//! — HTTP 404, the shape `ResourceNotFoundException` in the `x-amzn-errortype` header and in
//! the body's `__type`, `resourceId` the id the request asked for, `resourceType` the kind the
//! API spells the resource as, and the sentence "<kind> with Id: '<id>' was not found" built
//! from those two. The account refusal (HTTP 400 `UninitializedAccountException`, the fixed
//! sentence `Account not initialized`) is the answer for an account this service holds no
//! initialization of, and for nothing else — the second test below holds the same requests
//! against that account to show the precondition is still evaluated, and the third shows the
//! refusals follow a LOOKUP by serving the same operations on ids the account does hold.
//!
//! The rows differ along what the rule generalises over: WHICH operation addresses the id (two
//! archival writes, two inventory-error reads, a launch-defaults read and its write, two
//! remote-source-action reads and a post-migration-action write), the resource KIND it
//! addresses (application, wave, export, import, source server, remote source action job), the
//! ALPHABET of the id asked for across each kind's modelled `[0-9a-zA-Z]{17}` body, and the FORM
//! of the request (its required members alone, or the optional members its model carries beside
//! them — the account named explicitly, a page size, a volume size, an action's description).
//!
//! What this suite adds to its siblings: `modeled_refusals_need_no_onboarding_call.rs` reads
//! part of this surface with the client's own `InitializeService` ahead of the request, and
//! `the_gated_surface_answers_a_first_request.rs` spans creates and listings; the rows here
//! address a resource by id on a first call across every family that does so. The served leg
//! for the export, import and job kinds — whose records no single call mints — is
//! `inventory_export.rs`, `inventory_import.rs` and `remote_source_action_jobs.rs`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the
//! account constants) is the one `application_lifecycle.rs` defines, and the source-server
//! seeding is `source_server_post_migration_actions.rs`'s.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::source_server_post_migration_actions::seed_source_servers;

/// The refusal for an id the account holds no resource under, and the status the model states
/// for it (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The refusal for an account this service holds no initialization of, its status
/// (`smithy_query(query="operation",operation="ArchiveApplication")`:
/// `UninitializedAccountException`, `httpError` 400) and the one fixed sentence this service
/// words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The status every operation here states for a served answer
/// (`smithy_query(query="operation",…)`: `http.code` 200), and the one a create states
/// (`http.code` 201).
const SERVED_STATUS: u16 = 200;
const CREATE_STATUS: u16 = 201;

/// The namespace this service's front end declares its shapes under, which the body's `__type`
/// discriminator carries ahead of the shape's name (see the crate's `service::wire`); the
/// `x-amzn-errortype` header carries the bare name.
const WIRE_NAMESPACE: &str = "com.amazon.mgn";

/// How this service names each addressed kind in `resourceType` and in the sentence: the API's
/// own spelling of the kind — one word where the model's resource shape is one
/// (`com.amazonaws.mgn#ApplicationResource`, `com.amazonaws.mgn#WaveResource`, the import and
/// export tasks of `smithy_query(query="operation",operation="ListImports,ListExports")`), and
/// the kind written out in words where the API words it that way
/// (`smithy_query(query="doc",shape="DeleteSourceServer")`: "Deletes a single source server by
/// ID"; the remote source action job of
/// `smithy_query(query="operation",operation="ListRemoteSourceActionJobs")`).
const APPLICATION_KIND: &str = "Application";
const WAVE_KIND: &str = "Wave";
const EXPORT_KIND: &str = "Export";
const IMPORT_KIND: &str = "Import";
const SOURCE_SERVER_KIND: &str = "Source server";
const JOB_KIND: &str = "Remote source action job";

/// Every entry point this suite spans: the operation, the member it addresses a resource in,
/// and the kind that member's id names
/// (`smithy_query(query="operation",operation="ArchiveApplication,UnarchiveApplication,
/// ArchiveWave,ListExportErrors,ListImportErrors,GetLaunchConfigurationDefaults,
/// UpdateLaunchConfigurationDefaults,ListRemoteSourceActionInvocationResults,
/// ListRemoteSourceActionInvocations,PutSourceServerAction")`).
const ADDRESSING: &[(&str, &str, &str)] = &[
    ("ArchiveApplication", "applicationID", APPLICATION_KIND),
    ("UnarchiveApplication", "applicationID", APPLICATION_KIND),
    ("ArchiveWave", "waveID", WAVE_KIND),
    ("ListExportErrors", "exportID", EXPORT_KIND),
    ("ListImportErrors", "importID", IMPORT_KIND),
    (
        "GetLaunchConfigurationDefaults",
        "sourceServerID",
        SOURCE_SERVER_KIND,
    ),
    (
        "UpdateLaunchConfigurationDefaults",
        "sourceServerID",
        SOURCE_SERVER_KIND,
    ),
    (
        "ListRemoteSourceActionInvocationResults",
        "sourceServerID",
        SOURCE_SERVER_KIND,
    ),
    (
        "ListRemoteSourceActionInvocations",
        "remoteSourceActionJobID",
        JOB_KIND,
    ),
    ("PutSourceServerAction", "sourceServerID", SOURCE_SERVER_KIND),
];

/// The id bodies the modelled `[0-9a-zA-Z]{17}` alphabet spans — every id member above targets
/// a shape whose `@pattern` is `^<prefix>[0-9a-zA-Z]{17}$` — so what the rule is read over is
/// the id's shape rather than one spelling of it.
const ID_BODIES: &[(&str, &str)] = &[
    ("an all-digit id", "00000000000000000"),
    ("an all-letter id", "zzzzzzzzzzzzzzzzz"),
    ("a mixed-case id", "A1b2C3d4E5f6G7h8I"),
];

/// The prefix each addressed member's modelled id pattern begins with: `ApplicationID`
/// `^app-…`, `WaveID` `^wave-…`, `ExportID` `^export-…`, `ImportID` `^import-…`,
/// `SourceServerID` `^s-…`, `RemoteSourceActionJobID` `^rsajob-…`.
fn id_prefix(member: &str) -> &'static str {
    match member {
        "applicationID" => "app-",
        "waveID" => "wave-",
        "exportID" => "export-",
        "importID" => "import-",
        "sourceServerID" => "s-",
        "remoteSourceActionJobID" => "rsajob-",
        other => panic!("no modelled id prefix is known for the member {other:?}"),
    }
}

/// Which request form a row submits: the operation's required members alone, or those plus the
/// optional members its own model carries.
#[derive(Clone, Copy, Debug)]
enum Form {
    RequiredOnly,
    WithOptionalMembers,
}

/// One addressed-id request: the case, the operation, the body, the id it asks for and the kind
/// the refusal must name.
struct Addressed {
    case: String,
    operation: &'static str,
    body: Value,
    requested_id: String,
    kind: &'static str,
}

/// A request for `operation` addressing `id` in `member`, carrying the members the operation's
/// model requires beside it and — in [`Form::WithOptionalMembers`] — the optional ones it
/// carries, so what decides the answer is the id and never the form the request took.
fn request(operation: &str, member: &str, id: &str, form: Form) -> Value {
    let mut body = json!({ member: id });
    // `PutSourceServerAction` requires an action to write beside the server it writes it on
    // (`actionID`, `actionName`, `documentIdentifier`, `order`, with `OrderType` range
    // 1001..10000), so the request clears the boundary and reaches the handler.
    if operation == "PutSourceServerAction" {
        body["actionID"] = json!("validate-connectivity");
        body["actionName"] = json!("validate connectivity");
        body["documentIdentifier"] = json!("AWSMigration-ValidateNetworkConnectivity");
        body["order"] = json!(1001);
    }
    if matches!(form, Form::WithOptionalMembers) {
        // The account named explicitly, for every operation whose model carries an `accountID`
        // member: the account this emulator serves is the one its signature speaks for too.
        if !matches!(operation, "ListExportErrors" | "ListImportErrors") {
            body["accountID"] = json!(EMULATOR_ACCOUNT);
        }
        // A page size, for the `@paginated` reads (`MaxResultsType` range 1..1000).
        if matches!(
            operation,
            "ListExportErrors"
                | "ListImportErrors"
                | "ListRemoteSourceActionInvocationResults"
                | "ListRemoteSourceActionInvocations"
        ) {
            body["maxResults"] = json!(10);
        }
        // The configuration the launch-defaults write carries (`PositiveInteger`, range 0..).
        if operation == "UpdateLaunchConfigurationDefaults" {
            body["smallVolumeMaxSize"] = json!(10);
        }
        // The optional members of the action a post-migration write stores.
        if operation == "PutSourceServerAction" {
            body["description"] = json!("check the target can be reached");
            body["active"] = json!(true);
            body["timeoutSeconds"] = json!(60);
        }
    }
    body
}

/// Every row this suite spans: each entry point, each id alphabet, each request form.
fn addressed_rows() -> Vec<Addressed> {
    let mut rows = Vec::new();
    for (operation, member, kind) in ADDRESSING {
        for (alphabet, body) in ID_BODIES {
            for form in [Form::RequiredOnly, Form::WithOptionalMembers] {
                let requested_id = format!("{}{body}", id_prefix(member));
                rows.push(Addressed {
                    case: format!("{operation} with {alphabet} ({form:?})"),
                    operation,
                    body: request(operation, member, &requested_id, form),
                    requested_id,
                    kind,
                });
            }
        }
    }
    rows
}

/// The error SHAPE a refusal names: the bare name in the `x-amzn-errortype` header a client
/// resolves the shape from, and the same name fully qualified in the body's `__type`.
fn assert_error_shape(case: &str, error_type: Option<&str>, body: &Value, expected: &str) {
    assert_eq!(
        error_type,
        Some(expected),
        "case {case:?}: expected the x-amzn-errortype header to name {expected:?}, got \
         {error_type:?}"
    );
    let qualified = format!("{WIRE_NAMESPACE}#{expected}");
    assert_eq!(
        body["__type"].as_str(),
        Some(qualified.as_str()),
        "case {case:?}: expected the discriminator {qualified:?}, got {:?}",
        body["__type"]
    );
}

/// RULE: on an account whose onboarding this service holds a record of, an id the account holds
/// no such resource under is answered — with nothing but that onboarding called ahead of the
/// request — with the resource-not-found refusal naming the kind and quoting the id the request
/// asked for, never with the account precondition.
#[tokio::test]
async fn an_unheld_id_is_the_modeled_not_found_on_a_first_request() {
    for Addressed {
        case,
        operation,
        body,
        requested_id,
        kind,
    } in addressed_rows()
    {
        // A fresh emulator per row with nothing but the onboarding called on it: the answer
        // below is the one a client gets with its first request after that call.
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND} on a first request, got \
             {status} with {answer:?}"
        );
        assert_error_shape(&case, error_type.as_deref(), &answer, NOT_FOUND);
        let expected_message = format!("{kind} with Id: '{requested_id}' was not found");
        assert_eq!(
            answer["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str(),
            ),
            (Some(requested_id.as_str()), Some(kind)),
            "case {case:?}: the refusal must report the id asked for and the kind, got {answer:?}"
        );
    }
}

/// RULE: the account precondition is what an account this service holds NO initialization of is
/// answered with, ahead of the id lookup — so the same requests answer the modelled account
/// exception and its fixed sentence once the account's record is taken back out, and the
/// not-found verdict above is not the precondition being absent.
#[tokio::test]
async fn the_same_requests_are_the_account_refusal_once_no_record_is_held() {
    for Addressed {
        case,
        operation,
        body,
        ..
    } in addressed_rows()
    {
        let mgn = Mgn::new();
        // The served account comes up initialized, so the position this rule is about is
        // reached by taking that record back out.
        mgn.withdraw_initialization();
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {case:?}: an account holding no initialization must be refused about the \
             account, got {status} with {answer:?}"
        );
        assert_error_shape(&case, error_type.as_deref(), &answer, UNINITIALIZED);
        assert_eq!(
            answer["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {case:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            answer["message"]
        );
    }
}

/// RULE: an id the account DOES hold is served by the operation's own contract on the same
/// freshly onboarded emulator — so the refusals above follow the id LOOKUP rather than refusing
/// every id of their kind, and the records they resolve against are the ones this service's own
/// calls minted.
#[tokio::test]
async fn an_id_the_account_holds_is_served_on_a_first_request() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // The application and the wave come from this service's own creates, which are themselves
    // account-gated calls answered because the onboarding above is recorded.
    let (status, application) = mgn
        .call("CreateApplication", &json!({"name": "billing-app"}))
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "CreateApplication: expected {CREATE_STATUS} on a first request, got {status} with \
         {application:?}"
    );
    let application_id = application["applicationID"]
        .as_str()
        .unwrap_or_else(|| panic!("no applicationID in {application:?}"))
        .to_string();
    let (status, wave) = mgn
        .call("CreateWave", &json!({"name": "cutover-wave"}))
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "CreateWave: expected {CREATE_STATUS} on a first request, got {status} with {wave:?}"
    );
    let wave_id = wave["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("no waveID in {wave:?}"))
        .to_string();
    // Nothing in this API registers a source server — in AWS the replication agent does — so
    // the one the source-server rows address is seeded, as the sibling suites seed theirs.
    let source_server = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");

    // `UnarchiveApplication` acts on an ARCHIVED application, so it follows the archival of the
    // same record; every other row addresses a record held from the start.
    for (case, operation, body) in [
        (
            "ArchiveApplication on the application the account holds",
            "ArchiveApplication",
            json!({"applicationID": application_id.clone()}),
        ),
        (
            "UnarchiveApplication on that same, now archived, application",
            "UnarchiveApplication",
            json!({"applicationID": application_id.clone()}),
        ),
        (
            "ArchiveWave on the wave the account holds",
            "ArchiveWave",
            json!({"waveID": wave_id}),
        ),
        (
            "GetLaunchConfigurationDefaults on the source server the account holds",
            "GetLaunchConfigurationDefaults",
            json!({"sourceServerID": source_server.clone()}),
        ),
        (
            "UpdateLaunchConfigurationDefaults on the same source server",
            "UpdateLaunchConfigurationDefaults",
            json!({"sourceServerID": source_server.clone(), "smallVolumeMaxSize": 10}),
        ),
        (
            "ListRemoteSourceActionInvocationResults on the same source server",
            "ListRemoteSourceActionInvocationResults",
            json!({"sourceServerID": source_server.clone()}),
        ),
        (
            "PutSourceServerAction on the same source server",
            "PutSourceServerAction",
            request(
                "PutSourceServerAction",
                "sourceServerID",
                &source_server,
                Form::RequiredOnly,
            ),
        ),
    ] {
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            status, SERVED_STATUS,
            "case {case:?}: expected {SERVED_STATUS}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type, None,
            "case {case:?}: a served answer carries no error-type header, got {error_type:?}"
        );
    }

    // What the archival rows wrote is what this service's own listing reports: the application
    // the archive-then-unarchive pair acted on is back out of the archive.
    let (status, applications) = mgn.call("ListApplications", &json!({})).await;
    let archival: Vec<(&str, bool)> = applications["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((item["applicationID"].as_str()?, item["isArchived"].as_bool()?))
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, archival.as_slice()),
        (SERVED_STATUS, [(application_id.as_str(), false)].as_slice()),
        "the listing must report the application the archival rows left unarchived, got {status} \
         with {applications:?}"
    );
}
