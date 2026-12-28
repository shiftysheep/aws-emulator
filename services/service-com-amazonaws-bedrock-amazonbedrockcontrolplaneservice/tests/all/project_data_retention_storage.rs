// SPDX-License-Identifier: CC0-1.0

//! A project's retention storage record end to end: `PutProjectDataRetentionStorage`,
//! `GetProjectDataRetentionStorage` and `DeleteProjectDataRetentionStorage` over HTTP, through
//! the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A write stores the COMPLETE retention storage record of one project for one model
//! provider — "The request replaces the complete stored configuration. The last successful
//! write wins" (`smithy_query(query="doc",shape="PutProjectDataRetentionStorage")`) — and
//! reports back exactly the record it stored, which is the record every later read of that
//! (project, provider) pair reports: the scope addressed (`project`), the provider, the
//! destination, the configuration and the two destination statuses for a `customer_managed`
//! record and none of the three for an `amazon_managed` one, the instant of the write, and
//! the ARN of the project addressed — whichever spelling of a `ProjectIdentifier` named it.
//!
//! The refusals, in the order they are answered:
//!
//! * the two members that decide each other are read from the REQUEST alone, so a
//!   `customer_managed` destination carrying no `storageConfiguration` and an
//!   `amazon_managed` one carrying a configuration are refused `ValidationException` whatever
//!   project the request addresses — an active one, an archived one, or one this account does
//!   not hold at all;
//! * the account's DEFAULT project is a scope the account-level operations serve rather than
//!   this one ("The default project is not supported; use the account-level retention storage
//!   operations instead"), in either spelling it is named by;
//! * an ARN of another account, Region or partition names a project no request to this
//!   endpoint can address, and an identifier naming no project of this endpoint is reported
//!   absent — `ResourceNotFoundException`, since "a missing or unowned project returns
//!   ResourceNotFoundException"; a READ of a project that DOES resolve and holds no record
//!   for the provider asked about reports that configuration absent instead, under the same
//!   error class and status;
//! * an ARCHIVED project is refused `ValidationException`, and its stored record stays
//!   READABLE ("You can read the archived project's stored configuration until Amazon Bedrock
//!   purges the project");
//! * last, the PROVIDER's permission: a write "requires applicable project, account, or
//!   organization approval for a storage-capable trusted access program of the provider, with
//!   no applicable revocation. Otherwise, the operation returns ConflictException", while a
//!   DELETE needs none ("you do not need to participate in the program to delete the
//!   configuration").
//!
//! Every refusal stores nothing, so the record a project held before one is the record it
//! holds after.
//!
//! A DELETE takes the record of one (project, provider) pair out of the store — so the read of
//! that pair reports it absent afterwards and every other pair is untouched — and answers a
//! body with no members. It is held to the same questions about the project the identifier
//! names as the write is, in the same order, and "deleting an absent configuration on an
//! active project succeeds" (`smithy_query(query="doc",
//! shape="DeleteProjectDataRetentionStorage")`), so a pair holding no record is answered the
//! same success as one whose record it removed.
//!
//! # What the tables below generalise over
//!
//! [`every_written_record_is_what_a_later_read_reports`] drives one row per combination of
//! the provider (every value `DataRetentionStorageModelProvider` publishes) and the
//! destination (every value `DataRetentionStorageDestination` publishes, each with the
//! configuration its own rule asks for), and reads each one back through BOTH spellings of
//! the project's identifier.
//! [`a_request_whose_destination_and_configuration_disagree_is_refused_before_the_project_is_judged`]
//! drives the two ways those members can disagree against an active project, an archived one
//! and an identifier naming no project at all.
//! [`the_state_of_a_configured_destination_is_the_one_its_own_service_answers`] drives the
//! bucket and the key over the three answers their services can give: resources those
//! services hold, resources they answer they hold none of, and no such service mounted to
//! ask at all.
//! [`a_write_needs_the_providers_approval_and_a_delete_does_not`] drives the approvals a scope
//! can hold against the provider a write addresses — none, one for the other provider, one
//! granted to another project, and one granted at a scope that reaches this project.
//! [`the_destination_configuration_refusal_sentence_carries_no_part_of_the_request`] drives
//! both halves of that first rule over both providers, both spellings of the project's
//! identifier and the per-run bucket, key and bucket owner a rejected configuration can name,
//! so a sentence that carried any of them — or that dropped a member name the
//! `customer_managed` half enumerates — fails there.

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{
    emulator, emulator_with_objects_and_keys, label, wall_clock_seconds, Emulator, Reply, ACCOUNT,
    REGION,
};

/// Every value `DataRetentionStorageModelProvider` publishes
/// (`smithy_query(query="shape",shape="DataRetentionStorageModelProvider")`), which is the set
/// a `modelProvider` path label can name.
const MODEL_PROVIDERS: &[&str] = &["anthropic", "openai"];

/// `DataRetentionStorageDestination` — "Retained data uses Amazon-managed storage. Do not
/// provide `storageConfiguration`".
const AMAZON_MANAGED: &str = "amazon_managed";

/// `DataRetentionStorageDestination` — "Stores retained data in the Amazon S3 bucket you
/// specify and encrypts it with the AWS KMS key you specify. You must provide
/// `storageConfiguration`".
const CUSTOMER_MANAGED: &str = "customer_managed";

/// `DataRetentionStorageScope` — the scope the project-scoped operations address.
const SCOPE_PROJECT: &str = "project";

/// The sentence a `customer_managed` write carrying no `storageConfiguration` is refused
/// with. Spelled out here rather than read off the handler, so a re-wording of it fails this
/// suite instead of following it; it carries no part of the request.
const CONFIGURATION_REQUIRED: &str =
    "storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when \
     storageDestination is customer_managed.";

/// The sentence an `amazon_managed` write carrying a `storageConfiguration` is refused with:
/// the same rule's other half, worded as that sentence's own negative.
const CONFIGURATION_NOT_SUPPORTED: &str =
    "storageConfiguration must not be provided when storageDestination is amazon_managed.";

/// Every member `DataRetentionStorageConfiguration` declares
/// (`smithy_query(query="shape",shape="DataRetentionStorageConfiguration")`), which is what
/// [`CONFIGURATION_REQUIRED`] enumerates: the remediation that sentence hands a caller.
const CONFIGURATION_MEMBERS: &[&str] = &["s3BucketArn", "kmsKeyArn", "s3BucketOwner"];

/// The sentence a write naming the account's default project is refused with.
const DEFAULT_PROJECT_SENTENCE: &str = "The default project cannot carry a retention storage \
                                        configuration; the account scope applies.";

/// The sentence a write addressing an archived project is refused with — a put that would
/// store a record and a delete that would remove one alike.
const ARCHIVED_PROJECT_SENTENCE: &str = "cannot update an archived project";

/// The sentence an identifier naming no project of this account is refused with — the project
/// family's own, carrying no identifier, account or region.
const PROJECT_NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// The sentence a read of a project that RESOLVES and holds no record for the provider asked
/// about is refused with — the configuration reported absent rather than the project. Spelled
/// out here rather than read off the handler, so a re-wording of it fails this suite instead
/// of following it; it carries no part of the request.
const CONFIGURATION_NOT_FOUND_SENTENCE: &str =
    "No retention storage configuration exists for this scope and provider.";

/// The sentence an ARN this endpoint does not serve is refused with.
const ARN_INVALID_SENTENCE: &str = "The provided ARN is invalid.";

/// The `ProjectResourceId` of the account's default project: `ProjectResourceId` documents
/// "the account's default project uses `default`".
const DEFAULT_PROJECT_ID: &str = "default";

/// The signing name AWS KMS claims its requests by.
const KMS_SIGNING_NAME: &str = "kms";

/// A bucket name inside `DataRetentionStorageBucketArn`'s own pattern
/// (`^arn:aws(-[^:]+)?:s3:::[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]$`).
const BUCKET: &str = "retained-model-data";

/// A key id of the width `KmsKeyArn` admits (`key/[a-zA-Z0-9-]{36}`), for the rows whose rule
/// is not about what AWS KMS answers.
const KEY_ID: &str = "11111111-2222-3333-4444-555555555555";

/// Assert `reply` is the refusal a request breaking the destination/configuration rule gets:
/// 400 `ValidationException` carrying EXACTLY `sentence`.
fn assert_refused_with(case: &str, reply: &Reply, sentence: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case}: expected 400 ValidationException, got {} {:?} {:?}",
        reply.status,
        reply.error,
        reply.body
    );
    let message = reply.get("message");
    assert_eq!(
        message.as_str(),
        Some(sentence),
        "case {case}: expected {sentence:?}, got {message:?}"
    );
}

/// Assert the refusal's message carries no `value` of the request that produced it — the
/// sentence is FIXED text, so a per-run bucket, key, account, project or provider cannot be
/// read off it.
fn assert_message_carries_none_of(case: &str, reply: &Reply, values: &[&str]) {
    let message = reply.text("message");
    for value in values {
        assert!(
            !message.contains(value),
            "case {case}: the sentence carries no part of the request, but {value:?} is in \
             {message:?}"
        );
    }
}

/// `POST /projects`, answering the `(id, arn)` of the project it minted, with the provider
/// approvals a retention storage WRITE to it needs already recorded
/// ([`given_storage_approval`]) — every row below whose rule is about an admitted write
/// addresses a project a storage-capable program of the provider has approved.
async fn given_project(emu: &Emulator, name: &str) -> (String, String) {
    let reply = emu
        .call("POST", "/projects", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateProject must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let (id, arn) = (reply.text("id"), reply.text("arn"));
    for model_provider in MODEL_PROVIDERS {
        given_storage_approval(emu, &arn, model_provider);
    }
    (id, arn)
}

/// Record the approval a storage-capable trusted access program of `model_provider` grants the
/// project `project_arn`, in the very store the handlers read.
///
/// An approval is the PROVIDER's to grant — no operation of this service creates one, and
/// "enrollment is not required to save the configuration" — so a row whose rule is about an
/// admitted write seeds it the way [`given_archived`] seeds the other state no request of the
/// row itself produces.
fn given_storage_approval(emu: &Emulator, project_arn: &str, model_provider: &str) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    state.lock().retention_storage_approvals.insert((
        bedrock::state::TrustedAccessEnrollmentScope::Project(project_arn.to_string()),
        model_provider.to_string(),
    ));
}

/// Move the project `project_arn` to `archived` in the very store the handlers read, so a row
/// whose rule is about an archived project drives one without depending on `ArchiveProject`.
fn given_archived(emu: &Emulator, project_arn: &str) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let project = store
        .projects
        .get_mut(project_arn)
        .expect("the project this suite created is in the store");
    project.status = bedrock::state::PROJECT_STATUS_ARCHIVED;
    project.archived_at = Some(::std::time::SystemTime::now());
}

/// The URI the project-scoped retention storage operations are bound to
/// (`smithy_query(query="operation",operation="PutProjectDataRetentionStorage")`), the
/// identifier percent-encoded the way an SDK writes it into a path label.
fn storage_uri(identifier: &str, model_provider: &str) -> String {
    format!(
        "/v1/projects/{}/data_retention/storage/{model_provider}",
        label(identifier)
    )
}

/// `PUT` of one retention storage record.
async fn put_storage(
    emu: &Emulator,
    identifier: &str,
    model_provider: &str,
    body: Value,
) -> Reply {
    emu.call("PUT", &storage_uri(identifier, model_provider), Some(body))
        .await
}

/// `GET` of one retention storage record.
async fn get_storage(emu: &Emulator, identifier: &str, model_provider: &str) -> Reply {
    emu.call("GET", &storage_uri(identifier, model_provider), None)
        .await
}

/// `DELETE` of one retention storage record.
async fn delete_storage(emu: &Emulator, identifier: &str, model_provider: &str) -> Reply {
    emu.call("DELETE", &storage_uri(identifier, model_provider), None)
        .await
}

/// Assert that `reply` is the success a delete answers: 200 carrying a body with no members,
/// which the model declares as a response with no members at all.
fn assert_deleted(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case}: expected 200, got {} {:?}",
        reply.status, reply.body
    );
    let members = reply
        .body
        .as_object()
        .map_or(0, serde_json::Map::len);
    assert_eq!(
        members, 0,
        "case {case}: expected a body with no members, got {:?}",
        reply.body
    );
}

/// The `storageConfiguration` a `customer_managed` write carries: the bucket retained data is
/// delivered into, the key it is encrypted under, and the account that owns the bucket.
fn configuration(bucket: &str, key_arn: &str) -> Value {
    json!({
        "s3BucketArn": format!("arn:aws:s3:::{bucket}"),
        "kmsKeyArn": key_arn,
        "s3BucketOwner": ACCOUNT,
    })
}

/// A key ARN of this account and Region naming `key_id`.
fn key_arn(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")
}

/// The reply's body with `updatedAt` taken out of it, and that instant on its own — so a row
/// can compare the WHOLE record it was answered with against the projection it expects and
/// bound the instant against the clock separately.
fn record_and_instant(case: &str, reply: &Reply) -> (Value, f64) {
    let mut body = reply.body.clone();
    let instant = reply.instant("updatedAt");
    body.as_object_mut()
        .unwrap_or_else(|| panic!("case {case}: the response body is an object: {:?}", reply.body))
        .remove("updatedAt");
    (body, instant)
}

/// The whole projection a stored record is reported through, for the row that wrote it.
fn expected_record(
    project_arn: &str,
    model_provider: &str,
    storage_destination: &str,
    storage_configuration: Option<Value>,
    resource_status: &str,
) -> Value {
    let mut record = json!({
        "scope": SCOPE_PROJECT,
        "modelProvider": model_provider,
        "storageDestination": storage_destination,
        "projectArn": project_arn,
    });
    if let Some(storage_configuration) = storage_configuration {
        record["storageConfiguration"] = storage_configuration;
        record["s3BucketStatus"] = json!(resource_status);
        record["kmsKeyStatus"] = json!(resource_status);
    }
    record
}

/// Every retention storage record a project holds, read off the very store the handlers
/// write — so a row asserting that a REFUSED write stored nothing asserts it about the store.
fn stored_record_count(emu: &Emulator) -> usize {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let count = state.lock().project_data_retention_storage.len();
    count
}

/// RULE: a write stores the complete record of one (project, provider) pair and reports back
/// exactly what it stored, and that is the record every later read reports — through either
/// spelling of the project's identifier.
///
/// The rows span the providers the model publishes and both destinations, each carrying the
/// configuration its own half of the rule asks for. Nothing answers about the bucket or the
/// key in this emulator, so a configured destination's two statuses are `pending` — the rule
/// [`the_state_of_a_configured_destination_is_the_one_its_own_service_answers`] drives over
/// all three answers.
#[tokio::test]
async fn every_written_record_is_what_a_later_read_reports() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "retention-storage-round-trip").await;

    for model_provider in MODEL_PROVIDERS {
        for (destination, storage_configuration) in [
            (AMAZON_MANAGED, None),
            (
                CUSTOMER_MANAGED,
                Some(configuration(BUCKET, &key_arn(KEY_ID))),
            ),
        ] {
            let case = format!("{model_provider} {destination}");
            let mut body = json!({ "storageDestination": destination });
            if let Some(storage_configuration) = storage_configuration.clone() {
                body["storageConfiguration"] = storage_configuration;
            }

            let before = wall_clock_seconds();
            let written = put_storage(&emu, &project_id, model_provider, body).await;
            let after = wall_clock_seconds();
            assert_eq!(
                written.status, 200,
                "case {case}: the write must answer 200, got {} {:?}",
                written.status, written.body
            );

            let expected = expected_record(
                &project_arn,
                model_provider,
                destination,
                storage_configuration.clone(),
                "pending",
            );
            let (record, instant) = record_and_instant(&case, &written);
            assert_eq!(
                record, expected,
                "case {case}: expected the write to report {expected:?}, got {record:?}"
            );
            assert!(
                instant >= before - 1.0 && instant <= after + 1.0,
                "case {case}: updatedAt must be the instant of the write, expected within \
                 [{before}, {after}], got {instant}"
            );

            // Both spellings of the identifier address the one record, and a read reports the
            // record the write stored, instant included.
            for (spelling, identifier) in
                [("the id", &project_id), ("the ARN", &project_arn)]
            {
                let read = get_storage(&emu, identifier, model_provider).await;
                assert_eq!(
                    read.status, 200,
                    "case {case} read by {spelling}: expected 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body, written.body,
                    "case {case} read by {spelling}: expected the written record {:?}, got {:?}",
                    written.body, read.body
                );
            }
        }
    }

    // One record per (project, provider) pair, however many writes reached it: the second
    // write of a provider REPLACED the first rather than adding a record beside it.
    let stored = stored_record_count(&emu);
    assert_eq!(
        stored,
        MODEL_PROVIDERS.len(),
        "case the store: expected one record per provider ({}), got {stored}",
        MODEL_PROVIDERS.len()
    );
}

/// RULE: a write replaces the COMPLETE stored record of the pair it addresses, and leaves
/// every other pair alone.
#[tokio::test]
async fn a_write_replaces_the_whole_record_of_the_pair_it_addresses() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "retention-storage-replacement").await;
    let storage_configuration = configuration(BUCKET, &key_arn(KEY_ID));

    for model_provider in MODEL_PROVIDERS {
        let reply = put_storage(
            &emu,
            &project_id,
            model_provider,
            json!({
                "storageDestination": CUSTOMER_MANAGED,
                "storageConfiguration": storage_configuration,
            }),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {model_provider} customer_managed: expected 200, got {} {:?}",
            reply.status, reply.body
        );
    }

    // The replacement drops the destination the first write named along with everything that
    // destination carried: a record is replaced whole rather than merged into.
    let replaced = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({ "storageDestination": AMAZON_MANAGED }),
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case the replacement: expected 200, got {} {:?}",
        replaced.status, replaced.body
    );

    for (case, model_provider, destination, carried) in [
        (
            "the replaced provider",
            MODEL_PROVIDERS[0],
            AMAZON_MANAGED,
            None,
        ),
        (
            "the untouched provider",
            MODEL_PROVIDERS[1],
            CUSTOMER_MANAGED,
            Some(storage_configuration.clone()),
        ),
    ] {
        let read = get_storage(&emu, &project_arn, model_provider).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200, got {} {:?}",
            read.status, read.body
        );
        let expected = expected_record(
            &project_arn,
            model_provider,
            destination,
            carried,
            "pending",
        );
        let (record, _) = record_and_instant(case, &read);
        assert_eq!(
            record, expected,
            "case {case}: expected {expected:?}, got {record:?}"
        );
    }
}

/// RULE: the destination and the configuration decide each other, and a request that breaks
/// their rule is refused from the request alone — before the project it addresses is judged at
/// all, so an archived project and an identifier naming no project are refused the same way an
/// active project is, and nothing is stored.
#[tokio::test]
async fn a_request_whose_destination_and_configuration_disagree_is_refused_before_the_project_is_judged(
) {
    let emu = emulator();
    let (active_id, _) = given_project(&emu, "retention-storage-active").await;
    let (archived_id, archived_arn) = given_project(&emu, "retention-storage-archived").await;
    given_archived(&emu, &archived_arn);

    // (case, the body's destination, whether it carries a configuration, the sentence)
    let bodies = [
        (
            "customer_managed without a configuration",
            CUSTOMER_MANAGED,
            false,
            CONFIGURATION_REQUIRED,
        ),
        (
            "amazon_managed with a configuration",
            AMAZON_MANAGED,
            true,
            CONFIGURATION_NOT_SUPPORTED,
        ),
    ];
    // The projects the same request is sent to: one active, one archived, and an id that
    // names no project of this account.
    let projects = [
        ("the active project", active_id.clone()),
        ("the archived project", archived_id.clone()),
        ("a project this account does not hold", "proj_absent".to_string()),
    ];

    for (body_case, destination, carries, sentence) in bodies {
        for (project_case, identifier) in &projects {
            let case = format!("{body_case} on {project_case}");
            let mut body = json!({ "storageDestination": destination });
            if carries {
                body["storageConfiguration"] = configuration(BUCKET, &key_arn(KEY_ID));
            }
            let reply = put_storage(&emu, identifier, MODEL_PROVIDERS[0], body).await;
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {case}: expected 400 ValidationException, got {} {:?} {:?}",
                reply.status,
                reply.error,
                reply.body
            );
            let message = reply.get("message");
            assert_eq!(
                message.as_str(),
                Some(sentence),
                "case {case}: expected {sentence:?}, got {message:?}"
            );
        }
    }

    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 0,
        "case the store: a refused write stores nothing, got {stored} record(s)"
    );
}

/// RULE: the account's DEFAULT project is a scope these project-scoped operations do not
/// serve — in either spelling a `ProjectIdentifier` names it by — and an identifier naming no
/// project of this endpoint is reported absent, while an ARN of another account, Region or
/// partition is a request to fix.
#[tokio::test]
async fn the_project_the_identifier_names_decides_which_refusal_a_write_gets() {
    let emu = emulator();
    let _ = given_project(&emu, "retention-storage-identifiers").await;

    // (case, the identifier, the wire error code, the sentence)
    let rows = [
        (
            "the default project's id",
            DEFAULT_PROJECT_ID.to_string(),
            "ValidationException",
            DEFAULT_PROJECT_SENTENCE,
        ),
        (
            "the default project's ARN",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{DEFAULT_PROJECT_ID}"),
            "ValidationException",
            DEFAULT_PROJECT_SENTENCE,
        ),
        (
            "an ARN of another account",
            format!("arn:aws:bedrock:{REGION}:210987654321:project/proj_abcdefghijklmnopqrst"),
            "ValidationException",
            ARN_INVALID_SENTENCE,
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:bedrock:eu-central-1:{ACCOUNT}:project/proj_abcdefghijklmnopqrst"),
            "ValidationException",
            ARN_INVALID_SENTENCE,
        ),
        (
            "an id this account never minted",
            "proj_abcdefghijklmnopqrst".to_string(),
            "ResourceNotFoundException",
            PROJECT_NOT_FOUND_SENTENCE,
        ),
        (
            "a bare word",
            "no-such-project".to_string(),
            "ResourceNotFoundException",
            PROJECT_NOT_FOUND_SENTENCE,
        ),
    ];

    for (case, identifier, code, sentence) in rows {
        let reply = put_storage(
            &emu,
            &identifier,
            MODEL_PROVIDERS[0],
            json!({ "storageDestination": AMAZON_MANAGED }),
        )
        .await;
        let expected_status = if code == "ResourceNotFoundException" {
            404
        } else {
            400
        };
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (expected_status, Some(code)),
            "case {case}: expected {expected_status} {code}, got {} {:?} {:?}",
            reply.status,
            reply.error,
            reply.body
        );
        let message = reply.get("message");
        assert_eq!(
            message.as_str(),
            Some(sentence),
            "case {case}: expected {sentence:?}, got {message:?}"
        );
    }

    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 0,
        "case the store: a refused write stores nothing, got {stored} record(s)"
    );
}

/// RULE: an archived project's record stops being WRITABLE and stays READABLE — the write is
/// refused and leaves the stored record exactly as the last admitted write left it.
#[tokio::test]
async fn an_archived_project_stops_being_written_and_stays_readable() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "retention-storage-archival").await;
    let storage_configuration = configuration(BUCKET, &key_arn(KEY_ID));

    let written = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({
            "storageDestination": CUSTOMER_MANAGED,
            "storageConfiguration": storage_configuration,
        }),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case the write on the active project: expected 200, got {} {:?}",
        written.status, written.body
    );
    let (stored_record, _) = record_and_instant("the active project", &written);
    assert!(
        stored_record.get("storageConfiguration").is_some(),
        "case the write on the active project: expected the stored record to carry the \
         configuration, got {stored_record:?}"
    );

    given_archived(&emu, &project_arn);

    let refused = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({ "storageDestination": AMAZON_MANAGED }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error.as_deref()),
        (400, Some("ValidationException")),
        "case the write on the archived project: expected 400 ValidationException, got {} {:?} \
         {:?}",
        refused.status,
        refused.error,
        refused.body
    );
    let message = refused.get("message");
    assert_eq!(
        message.as_str(),
        Some(ARCHIVED_PROJECT_SENTENCE),
        "case the write on the archived project: expected {ARCHIVED_PROJECT_SENTENCE:?}, got \
         {message:?}"
    );

    let read = get_storage(&emu, &project_id, MODEL_PROVIDERS[0]).await;
    assert_eq!(
        read.status, 200,
        "case the read of the archived project: expected 200, got {} {:?}",
        read.status, read.body
    );
    let (read_record, _) = record_and_instant("the archived project", &read);
    assert_eq!(
        read_record, stored_record,
        "case the read of the archived project: expected {stored_record:?}, got {read_record:?}"
    );
    assert_eq!(
        read.body, written.body,
        "case the read of the archived project: the record stays exactly as the last admitted \
         write left it, expected {:?}, got {:?}",
        written.body, read.body
    );
}

/// RULE: a read reports a record only where there is one — the project the identifier names
/// holding a record for the provider asked about — and the resource it reports absent
/// otherwise is the one the request could not be served from: the PROJECT, for an identifier
/// naming none of this account's, and the CONFIGURATION, for a project that resolves and
/// holds no record for the provider asked about.
///
/// The rows span both halves: a project that holds a record for the OTHER provider, one that
/// holds none at all (by each spelling of its identifier), an archived one — which still
/// resolves — and the two spellings an identifier naming no project of this account comes in.
#[tokio::test]
async fn a_read_of_a_pair_that_holds_no_record_reports_what_is_absent() {
    let emu = emulator();
    let (project_id, _) = given_project(&emu, "retention-storage-absent").await;

    let written = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({ "storageDestination": AMAZON_MANAGED }),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case the write: expected 200, got {} {:?}",
        written.status, written.body
    );

    let (unconfigured_id, unconfigured_arn) =
        given_project(&emu, "retention-storage-unconfigured").await;
    let (archived_id, archived_arn) = given_project(&emu, "retention-storage-archived").await;
    given_archived(&emu, &archived_arn);

    // (case, the identifier, the provider, the sentence the read is refused with) — a project
    // that resolves reports the configuration absent, and an identifier naming no project of
    // this account reports the project absent.
    let rows = [
        (
            "a provider this project holds no record for",
            project_id.clone(),
            MODEL_PROVIDERS[1],
            CONFIGURATION_NOT_FOUND_SENTENCE,
        ),
        (
            "a project that holds no record, by its id",
            unconfigured_id,
            MODEL_PROVIDERS[0],
            CONFIGURATION_NOT_FOUND_SENTENCE,
        ),
        (
            "a project that holds no record, by its ARN",
            unconfigured_arn,
            MODEL_PROVIDERS[1],
            CONFIGURATION_NOT_FOUND_SENTENCE,
        ),
        (
            "an archived project that holds no record",
            archived_id,
            MODEL_PROVIDERS[0],
            CONFIGURATION_NOT_FOUND_SENTENCE,
        ),
        (
            "an id this account never minted",
            "proj_abcdefghijklmnopqrst".to_string(),
            MODEL_PROVIDERS[0],
            PROJECT_NOT_FOUND_SENTENCE,
        ),
        (
            "an ARN of this account naming no project",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/proj_abcdefghijklmnopqrst"),
            MODEL_PROVIDERS[1],
            PROJECT_NOT_FOUND_SENTENCE,
        ),
    ];
    for (case, identifier, model_provider, sentence) in rows {
        let reply = get_storage(&emu, &identifier, model_provider).await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case}: expected 404 ResourceNotFoundException, got {} {:?} {:?}",
            reply.status,
            reply.error,
            reply.body
        );
        let message = reply.get("message");
        assert_eq!(
            message.as_str(),
            Some(sentence),
            "case {case}: expected {sentence:?}, got {message:?}"
        );
    }
}

/// RULE: the validation state a stored record reports for its bucket and its key is the one
/// the service that OWNS that resource answers — `active` for a resource it holds, and
/// `access_denied` for one it answers it holds none of, since Amazon Bedrock validates "the
/// caller's and service's access to the bucket and key" and a resource that is not there
/// grants neither. Where no such service answers at all, nothing is established and the state
/// stays `pending`.
#[tokio::test]
async fn the_state_of_a_configured_destination_is_the_one_its_own_service_answers() {
    // Amazon S3 and AWS KMS mounted beside this control plane, each holding the resource the
    // configuration names.
    let with_resources = emulator_with_objects_and_keys();
    let bucket = with_resources.call_s3("PUT", &format!("/{BUCKET}"), &[]).await;
    assert_eq!(
        bucket.status, 200,
        "case the staged bucket: CreateBucket must answer 200, got {} {:?}",
        bucket.status, bucket.body
    );
    let key = with_resources
        .call_awsjson(KMS_SIGNING_NAME, "TrentService.CreateKey", json!({}))
        .await;
    assert_eq!(
        key.status, 200,
        "case the staged key: CreateKey must answer 200, got {} {:?}",
        key.status, key.body
    );
    let held_key_arn = key
        .get("KeyMetadata")
        .get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateKey reported no Arn: {:?}", key.body))
        .to_string();

    // The same two services, asked about resources they hold none of.
    let without_resources = emulator_with_objects_and_keys();
    // This service alone: nothing answers about either resource, which is the grounding half
    // of the rule.
    let nothing_mounted = emulator();

    for (case, emu, bucket, configured_key, expected) in [
        (
            "resources their services hold",
            &with_resources,
            BUCKET,
            held_key_arn.clone(),
            "active",
        ),
        (
            "resources their services answer they hold none of",
            &without_resources,
            "retained-model-data-absent",
            key_arn(KEY_ID),
            "access_denied",
        ),
        (
            "no service mounted to answer",
            &nothing_mounted,
            BUCKET,
            key_arn(KEY_ID),
            "pending",
        ),
    ] {
        let (project_id, project_arn) = given_project(emu, "retention-storage-destinations").await;
        let storage_configuration = configuration(bucket, &configured_key);
        let reply = put_storage(
            emu,
            &project_id,
            MODEL_PROVIDERS[0],
            json!({
                "storageDestination": CUSTOMER_MANAGED,
                "storageConfiguration": storage_configuration,
            }),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case}: expected 200, got {} {:?}",
            reply.status, reply.body
        );
        let expected_record = expected_record(
            &project_arn,
            MODEL_PROVIDERS[0],
            CUSTOMER_MANAGED,
            Some(storage_configuration),
            expected,
        );
        let (record, _) = record_and_instant(case, &reply);
        assert_eq!(
            record, expected_record,
            "case {case}: expected {expected_record:?}, got {record:?}"
        );

        // The state is stored with the record rather than recomputed per read, so the read
        // reports what the write established.
        let read = get_storage(emu, &project_arn, MODEL_PROVIDERS[0]).await;
        let (read_record, _) = record_and_instant(case, &read);
        assert_eq!(
            read_record, expected_record,
            "case {case} read back: expected {expected_record:?}, got {read_record:?}"
        );
    }
}

/// RULE: a delete takes the record of the ONE (project, provider) pair it addresses out of the
/// store — so the read of that pair reports it absent afterwards while every other pair the
/// project holds is reported exactly as its own last write left it — whichever spelling of a
/// `ProjectIdentifier` named the project.
///
/// The rows span both spellings of the identifier and both destinations a record can be stored
/// with, since a record carrying a configuration is removed the same way as one carrying none.
#[tokio::test]
async fn a_delete_removes_only_the_pair_it_addresses_and_a_later_read_reports_it_absent() {
    // (case, whether the delete names the project by its ARN, the destination the two records
    // are written with, the configuration that destination asks for)
    let rows = [
        (
            "the project's id, amazon_managed records",
            false,
            AMAZON_MANAGED,
            None,
        ),
        (
            "the project's ARN, customer_managed records",
            true,
            CUSTOMER_MANAGED,
            Some(configuration(BUCKET, &key_arn(KEY_ID))),
        ),
    ];

    for (case, by_arn, destination, storage_configuration) in rows {
        let emu = emulator();
        let (project_id, project_arn) = given_project(&emu, "retention-storage-delete").await;

        // Both providers of this project hold a record, so the row can tell a delete that
        // removed ONE pair from one that cleared the project.
        let mut body = json!({ "storageDestination": destination });
        if let Some(storage_configuration) = storage_configuration.clone() {
            body["storageConfiguration"] = storage_configuration;
        }
        for model_provider in MODEL_PROVIDERS {
            let written = put_storage(&emu, &project_id, model_provider, body.clone()).await;
            assert_eq!(
                written.status, 200,
                "case {case} write of {model_provider}: expected 200, got {} {:?}",
                written.status, written.body
            );
        }
        let kept = get_storage(&emu, &project_id, MODEL_PROVIDERS[1]).await;
        assert_eq!(
            kept.status, 200,
            "case {case}: the record the delete does not address must read back, got {} {:?}",
            kept.status, kept.body
        );

        let identifier = if by_arn {
            project_arn.clone()
        } else {
            project_id.clone()
        };
        let deleted = delete_storage(&emu, &identifier, MODEL_PROVIDERS[0]).await;
        assert_deleted(case, &deleted);

        let read = get_storage(&emu, &identifier, MODEL_PROVIDERS[0]).await;
        assert_eq!(
            (read.status, read.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case}: the deleted pair must read as absent, got {} {:?} {:?}",
            read.status,
            read.error,
            read.body
        );

        let still_there = get_storage(&emu, &identifier, MODEL_PROVIDERS[1]).await;
        assert_eq!(
            still_there.body, kept.body,
            "case {case}: the other provider's record stays as its own write left it, expected \
             {:?}, got {:?}",
            kept.body, still_there.body
        );

        let stored = stored_record_count(&emu);
        assert_eq!(
            stored, 1,
            "case {case}: a delete removes one record of the store, expected 1 left, got {stored}"
        );
    }
}

/// RULE: "deleting an absent configuration on an active project succeeds" — a pair holding no
/// record is answered the same success as one whose record the call removed, so the operation
/// is idempotent as the model declares it, and a success on an absent record removes nothing
/// else.
#[tokio::test]
async fn deleting_a_pair_that_holds_no_record_succeeds() {
    let emu = emulator();
    let (project_id, _) = given_project(&emu, "retention-storage-delete-absent").await;
    let (unconfigured_id, _) =
        given_project(&emu, "retention-storage-delete-never-written").await;

    let written = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({ "storageDestination": AMAZON_MANAGED }),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case the write: expected 200, got {} {:?}",
        written.status, written.body
    );

    // (case, the project addressed, the provider addressed) — a provider of a project that
    // holds a record for the OTHER provider, a project that never wrote one at all, the one
    // record this suite wrote, and the SECOND delete of that same pair, which now holds none.
    let rows = [
        (
            "a provider this project holds no record for",
            project_id.clone(),
            MODEL_PROVIDERS[1],
        ),
        (
            "a project that never wrote a record",
            unconfigured_id.clone(),
            MODEL_PROVIDERS[0],
        ),
        (
            "the one record this project holds",
            project_id.clone(),
            MODEL_PROVIDERS[0],
        ),
        (
            "that same pair, now holding none",
            project_id.clone(),
            MODEL_PROVIDERS[0],
        ),
    ];
    for (case, identifier, model_provider) in rows {
        let reply = delete_storage(&emu, &identifier, model_provider).await;
        assert_deleted(case, &reply);
    }

    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 0,
        "case the store: every record this suite wrote has been deleted, got {stored} record(s)"
    );
}

/// RULE: the account's DEFAULT project is a scope these project-scoped operations do not serve
/// — in either spelling a `ProjectIdentifier` names it by — and an identifier naming no project
/// of this endpoint is reported absent, while an ARN of another account, Region or partition
/// is a request to fix. A delete answers those questions in the order the write of the same
/// family does, and a refused delete removes nothing.
#[tokio::test]
async fn the_project_the_identifier_names_decides_which_refusal_a_delete_gets() {
    let emu = emulator();
    let (project_id, _) = given_project(&emu, "retention-storage-delete-identifiers").await;
    let written = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({ "storageDestination": AMAZON_MANAGED }),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case the write: expected 200, got {} {:?}",
        written.status, written.body
    );

    // (case, the identifier, the wire error code, the sentence)
    let rows = [
        (
            "the default project's id",
            DEFAULT_PROJECT_ID.to_string(),
            "ValidationException",
            DEFAULT_PROJECT_SENTENCE,
        ),
        (
            "the default project's ARN",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:project/{DEFAULT_PROJECT_ID}"),
            "ValidationException",
            DEFAULT_PROJECT_SENTENCE,
        ),
        (
            "an ARN of another account",
            format!("arn:aws:bedrock:{REGION}:210987654321:project/proj_abcdefghijklmnopqrst"),
            "ValidationException",
            ARN_INVALID_SENTENCE,
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:bedrock:eu-central-1:{ACCOUNT}:project/proj_abcdefghijklmnopqrst"),
            "ValidationException",
            ARN_INVALID_SENTENCE,
        ),
        (
            "an id this account never minted",
            "proj_abcdefghijklmnopqrst".to_string(),
            "ResourceNotFoundException",
            PROJECT_NOT_FOUND_SENTENCE,
        ),
        (
            "a bare word",
            "no-such-project".to_string(),
            "ResourceNotFoundException",
            PROJECT_NOT_FOUND_SENTENCE,
        ),
    ];

    for (case, identifier, code, sentence) in rows {
        let reply = delete_storage(&emu, &identifier, MODEL_PROVIDERS[0]).await;
        let expected_status = if code == "ResourceNotFoundException" {
            404
        } else {
            400
        };
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (expected_status, Some(code)),
            "case {case}: expected {expected_status} {code}, got {} {:?} {:?}",
            reply.status,
            reply.error,
            reply.body
        );
        let message = reply.get("message");
        assert_eq!(
            message.as_str(),
            Some(sentence),
            "case {case}: expected {sentence:?}, got {message:?}"
        );
    }

    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 1,
        "case the store: a refused delete removes nothing, expected the one written record, got \
         {stored}"
    );
}

/// RULE: an archived project's record stops being WRITABLE — a delete of it included — and
/// stays READABLE, so the delete is refused `ValidationException` and leaves the stored record
/// exactly as the last admitted write left it.
#[tokio::test]
async fn an_archived_project_stops_being_deleted_and_stays_readable() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "retention-storage-delete-archival").await;
    let storage_configuration = configuration(BUCKET, &key_arn(KEY_ID));

    let written = put_storage(
        &emu,
        &project_id,
        MODEL_PROVIDERS[0],
        json!({
            "storageDestination": CUSTOMER_MANAGED,
            "storageConfiguration": storage_configuration,
        }),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case the write on the active project: expected 200, got {} {:?}",
        written.status, written.body
    );

    given_archived(&emu, &project_arn);

    let refused = delete_storage(&emu, &project_id, MODEL_PROVIDERS[0]).await;
    assert_eq!(
        (refused.status, refused.error.as_deref()),
        (400, Some("ValidationException")),
        "case the delete on the archived project: expected 400 ValidationException, got {} {:?} \
         {:?}",
        refused.status,
        refused.error,
        refused.body
    );
    let message = refused.get("message");
    assert_eq!(
        message.as_str(),
        Some(ARCHIVED_PROJECT_SENTENCE),
        "case the delete on the archived project: expected {ARCHIVED_PROJECT_SENTENCE:?}, got \
         {message:?}"
    );

    let read = get_storage(&emu, &project_id, MODEL_PROVIDERS[0]).await;
    assert_eq!(
        read.body, written.body,
        "case the read after the refused delete: the record stays exactly as the last admitted \
         write left it, expected {:?}, got {:?}",
        written.body, read.body
    );
    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 1,
        "case the store: the refused delete removed nothing, expected 1 record, got {stored}"
    );
}

/// RULE: a WRITE needs an applicable approval for a storage-capable trusted access program of
/// the provider it addresses — "otherwise, the operation returns ConflictException" — and a
/// DELETE needs none ("you do not need to participate in the program to delete the
/// configuration"); the refused write stores nothing.
///
/// The rows span the approvals a scope can hold against the provider a write addresses: no
/// approval at all, an approval for the OTHER provider, an approval granted at the account
/// scope (which reaches every project of it), an approval granted at the organization scope,
/// and an approval granted to ANOTHER project.
#[tokio::test]
async fn a_write_needs_the_providers_approval_and_a_delete_does_not() {
    let emu = emulator();
    // These two projects are created WITHOUT the approvals `given_project` seeds, so each row
    // decides for itself which approval applies.
    let unapproved = emu
        .call(
            "POST",
            "/projects",
            Some(json!({ "name": "retention-storage-unapproved" })),
        )
        .await;
    let (project_id, project_arn) = (unapproved.text("id"), unapproved.text("arn"));
    let other = emu
        .call(
            "POST",
            "/projects",
            Some(json!({ "name": "retention-storage-other" })),
        )
        .await;
    let other_arn = other.text("arn");
    let sentence = format!(
        "No applicable approval for a storage-capable trusted access program of {} applies to \
         this project.",
        MODEL_PROVIDERS[0]
    );

    // (case, the scope the approval is granted at, the provider it is granted for, whether the
    // write of MODEL_PROVIDERS[0] to this project is then approved)
    let rows: Vec<(&str, Option<bedrock::state::TrustedAccessEnrollmentScope>, &str, bool)> = vec![
        ("no approval at all", None, MODEL_PROVIDERS[0], false),
        (
            "an approval for the other provider",
            Some(bedrock::state::TrustedAccessEnrollmentScope::Project(
                project_arn.clone(),
            )),
            MODEL_PROVIDERS[1],
            false,
        ),
        (
            "an approval granted to another project",
            Some(bedrock::state::TrustedAccessEnrollmentScope::Project(
                other_arn.clone(),
            )),
            MODEL_PROVIDERS[0],
            false,
        ),
        (
            "an approval granted at the organization scope",
            Some(bedrock::state::TrustedAccessEnrollmentScope::Organization),
            MODEL_PROVIDERS[0],
            true,
        ),
    ];

    for (case, scope, model_provider, approved) in rows {
        if let Some(scope) = scope {
            let state = bedrock::state::service_state(&*emu.engine)
                .expect("the shared engine carries this service's store");
            state
                .lock()
                .retention_storage_approvals
                .insert((scope, model_provider.to_string()));
        }

        // A delete is served whatever the approvals say, and takes nothing away while the
        // provider holds no record.
        let deleted = delete_storage(&emu, &project_id, MODEL_PROVIDERS[0]).await;
        assert_deleted(&format!("the delete under {case}"), &deleted);

        let reply = put_storage(
            &emu,
            &project_id,
            MODEL_PROVIDERS[0],
            json!({ "storageDestination": AMAZON_MANAGED }),
        )
        .await;
        if approved {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: an approved write is served, got {} {:?}",
                reply.status, reply.body
            );
        } else {
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ConflictException")),
                "case {case:?}: expected 400 ConflictException, got {} {:?} {:?}",
                reply.status,
                reply.error,
                reply.body
            );
            let message = reply.get("message");
            assert_eq!(
                message.as_str(),
                Some(sentence.as_str()),
                "case {case:?}: expected {sentence:?}, got {message:?}"
            );
            let read = get_storage(&emu, &project_id, MODEL_PROVIDERS[0]).await;
            assert_eq!(
                (read.status, read.error.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?}: a refused write stores nothing, so the read reports the \
                 configuration absent, got {} {:?} {:?}",
                read.status,
                read.error,
                read.body
            );
            let message = read.get("message");
            assert_eq!(
                message.as_str(),
                Some(CONFIGURATION_NOT_FOUND_SENTENCE),
                "case {case:?}: expected {CONFIGURATION_NOT_FOUND_SENTENCE:?}, got {message:?}"
            );
        }
    }
}

/// RULE: the sentence a destination/configuration disagreement is refused with is FIXED text
/// naming the MODELLED member names and the modelled enum value and nothing else — one
/// sentence per half of the rule, the same one whatever provider the write addresses, whatever
/// spelling named the project, and whatever bucket, key and bucket owner a rejected
/// `storageConfiguration` carried — and the `customer_managed` half names every member of a
/// configuration, which is the remediation it hands the caller.
///
/// The rows vary everything AWS itself keeps out of the sentence: both providers the model
/// publishes, both spellings a `ProjectIdentifier` admits, and — for the `amazon_managed`
/// half — the bucket name, the key id and the owning account of the configuration it rejects,
/// each inside its own member's pattern
/// (`smithy_query(query="shape",shape="DataRetentionStorageConfiguration")`). None of those
/// values may appear in the message, and the refusal must leave the pair holding nothing: the
/// read reports the configuration absent and a delete of the never-set pair still succeeds.
#[tokio::test]
async fn the_destination_configuration_refusal_sentence_carries_no_part_of_the_request() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "retention-storage-sentence").await;

    // (case, the bucket name, the key id, the account owning the bucket) — the per-run values
    // a rejected `amazon_managed` configuration can name, including an owner that is another
    // account ("You must specify the owner, even when the bucket belongs to another account").
    let configurations = [
        ("this account's bucket and key", BUCKET, KEY_ID, ACCOUNT),
        (
            "another account's bucket under a differently named key",
            "retained.data-archive-2",
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "210987654321",
        ),
    ];

    for model_provider in MODEL_PROVIDERS {
        for (spelling, identifier) in [("the id", &project_id), ("the ARN", &project_arn)] {
            for (configuration_case, bucket, key_id, owner) in configurations {
                let case = format!(
                    "amazon_managed for {model_provider} by {spelling} carrying \
                     {configuration_case}"
                );
                let reply = put_storage(
                    &emu,
                    identifier,
                    model_provider,
                    json!({
                        "storageDestination": AMAZON_MANAGED,
                        "storageConfiguration": {
                            "s3BucketArn": format!("arn:aws:s3:::{bucket}"),
                            "kmsKeyArn": key_arn(key_id),
                            "s3BucketOwner": owner,
                        },
                    }),
                )
                .await;
                assert_refused_with(&case, &reply, CONFIGURATION_NOT_SUPPORTED);
                assert_message_carries_none_of(
                    &case,
                    &reply,
                    &[bucket, key_id, owner, &project_id, &project_arn, model_provider],
                );
            }

            // The other half of the rule: the request carries the destination alone, so the
            // sentence has nothing of it to carry and enumerates the members instead.
            let case = format!("customer_managed for {model_provider} by {spelling}");
            let reply = put_storage(
                &emu,
                identifier,
                model_provider,
                json!({ "storageDestination": CUSTOMER_MANAGED }),
            )
            .await;
            assert_refused_with(&case, &reply, CONFIGURATION_REQUIRED);
            assert_message_carries_none_of(
                &case,
                &reply,
                &[&project_id, &project_arn, model_provider],
            );
            let message = reply.text("message");
            for member in CONFIGURATION_MEMBERS {
                assert!(
                    message.contains(member),
                    "case {case}: the sentence names every member of a configuration, but \
                     {member:?} is missing from {message:?}"
                );
            }
        }
    }

    // Every one of those writes was refused, so each pair holds what it held before: nothing.
    for model_provider in MODEL_PROVIDERS {
        let read = get_storage(&emu, &project_arn, model_provider).await;
        assert_eq!(
            (read.status, read.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {model_provider}: a refused write stores nothing, so the read reports the \
             configuration absent, got {} {:?} {:?}",
            read.status,
            read.error,
            read.body
        );
        let message = read.get("message");
        assert_eq!(
            message.as_str(),
            Some(CONFIGURATION_NOT_FOUND_SENTENCE),
            "case {model_provider}: expected {CONFIGURATION_NOT_FOUND_SENTENCE:?}, got \
             {message:?}"
        );
        let deleted = delete_storage(&emu, &project_id, model_provider).await;
        assert_deleted(
            &format!("the delete of the never-set {model_provider} pair"),
            &deleted,
        );
    }

    let stored = stored_record_count(&emu);
    assert_eq!(
        stored, 0,
        "case the store: a refused write stores nothing, got {stored} record(s)"
    );
}

