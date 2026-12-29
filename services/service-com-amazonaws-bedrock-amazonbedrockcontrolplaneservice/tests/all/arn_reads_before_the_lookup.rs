// SPDX-License-Identifier: CC0-1.0

//! What this service READS a resource ARN a request submits as, before the modelled
//! constraints word a refusal and before anything is looked up: driven end to end over HTTP
//! through the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! # The rules
//!
//! **1. A member declared as the ARN of an Automated Reasoning policy is read as the ARN of one
//! policy REVISION. A value this service could not read as one — a value that is no ARN of this
//! service's own namespace, one naming another resource type, one naming the policy's type with
//! nothing behind it, and one whose resource field carries more than a policy id with a cut
//! version's version behind it — is refused 400 `ValidationException` with the family's fixed
//! sentence, while an ARN that DOES name a revision keeps the clause the member's own modelled
//! expression words: what the policy id and the version behind it SPELL is the model's rule,
//! and whether the value names a policy at all is this service's.** The extent that field can
//! hold is the model's own (`automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?`,
//! `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`): a twelve-character id,
//! a `:`, and up to twelve version digits.
//!
//! **2. A `projectIdentifier` spelled as a project ARN is read before the project is resolved:
//! an ARN placing the project at an endpoint this service does not serve names no project any
//! request to this endpoint can address, so it is refused 400 `ValidationException` ahead of
//! the lookup rather than reported as a project that is missing.** Which of the family's two
//! fixed sentences a refused ARN states is RECORDED per operation, the way every one of this
//! service's own ARN sentences is: the READ of a project's retention storage reports an ARN
//! whose REGION FIELD places the project elsewhere as one that is not valid for the service
//! region, and every other ARN of another endpoint — another account, another partition — as an
//! ARN it could not use, which is the sentence the write and the delete of the same record
//! answer for all of them
//! (`tests/all/project_data_retention_storage.rs` carries that half).
//!
//! **3. A refusal of an operation this service is recorded stating its clauses by the member's
//! POSITION ALONE states an ABSENT required member that way too** — `Value at '<member>' …`,
//! with no serialization of the absence in the value slot — whichever layer of this service
//! refused the request, because what words those clauses is the validator in front of the
//! operation rather than the layer that found the fault.
//!
//! # What the tables generalise over
//!
//! [`a_refused_policy_arn_states_the_class_this_service_read_it_as`] drives one row per form
//! rule 1 distinguishes — the policy id's width (one narrower, one wider, the case it is not
//! spelled in), the version behind it (one the clause refuses, one filling the digits a
//! version spells, one past them), the resource field's extent (at the bound and one past it,
//! the type with no id at all), the whole value's length (padded to the member's bound and past
//! it), the spelling (a bare id, an ARN of another resource of this service, an ARN of another
//! service) and the values the rule refuses nothing for — through THREE operations that reach
//! that one shape, so the reading follows the member's form and not one operation.
//! [`a_project_arn_the_read_will_not_serve_is_refused_before_the_project_is_resolved`] drives
//! the endpoint fields a project ARN can carry (two other Regions, another account, another
//! partition) beside the identifiers that DO resolve and the one that resolves to nothing.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// What this service answers for a value it could not read as the ARN of a policy revision
/// (`crate::state::PROVIDED_ARN_INVALID`). Written out here rather than read off the crate, so a
/// re-wording of it fails this suite instead of following it — the trailing full stop included.
const UNREADABLE_ARN: &str = "The provided ARN is invalid.";

/// What the read of a project's retention storage answers for a project ARN whose region field
/// places the project at an endpoint this service does not serve
/// (`crate::state::ARN_INVALID_FOR_SERVICE_REGION`), pinned here for the same reason — the
/// missing full stop included.
const ARN_NOT_VALID_FOR_REGION: &str = "The provided ARN is invalid for the service region";

/// What a read of a project that resolves and holds no record for the provider asked about
/// answers (`crate::state::RETENTION_STORAGE_CONFIGURATION_NOT_FOUND`).
const NO_CONFIGURATION: &str = "No retention storage configuration exists for this scope and provider.";

/// What an identifier naming no project of this endpoint answers
/// (`crate::state::PROJECT_NOT_FOUND`).
const PROJECT_NOT_FOUND: &str = "The requested project was not found.";

/// The longest an `AutomatedReasoningPolicyArn` may be (`@length(min: 1, max: 2048)`,
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
const ARN_MAX_LENGTH: usize = 2048;

/// The extent the resource field behind the policy's type can hold, as the model spells it
/// (`automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?`): a twelve-character id, a
/// `:`, and up to twelve version digits.
const RESOURCE_MAX_LENGTH: usize = 12 + 1 + 12;

/// One value `DataRetentionStorageModelProvider` publishes
/// (`smithy_query(query="shape",shape="DataRetentionStorageModelProvider")`), which is what a
/// `modelProvider` path label names.
const MODEL_PROVIDER: &str = "anthropic";

/// A policy ARN of `partition`, `region` and `account` naming the resource field `resource`.
fn policy_arn(partition: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:bedrock:{region}:{account}:automated-reasoning-policy/{resource}")
}

/// A policy ARN of this endpoint's partition, Region and account naming `resource`.
fn here(resource: &str) -> String {
    policy_arn("aws", REGION, ACCOUNT, resource)
}

/// A policy ARN of this endpoint whose WHOLE value is exactly `length` characters, padded in the
/// resource field.
fn padded_to(length: usize) -> String {
    let base = here("");
    let padded = here(&"a".repeat(length - base.len()));
    assert_eq!(
        padded.len(),
        length,
        "case the padding: the ARN must be exactly {length} characters, got {}",
        padded.len()
    );
    padded
}

/// The `$.message` of `reply`, or the empty string when it carries none.
fn message(reply: &Reply) -> String {
    reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What one submitted `policyArn` must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// 400 `ValidationException` whose message is EXACTLY [`UNREADABLE_ARN`]: a value this
    /// service could not read as the ARN of a policy revision.
    Unreadable,
    /// 400 `ValidationException` worded as the modelled constraint envelope: an ARN that NAMES a
    /// revision whose id or version the member's own expression refused.
    Clause,
    /// The value is one this service reads and serves, so the request reaches the operation.
    Reaches,
}

/// Every value this suite submits to a `policyArn`, one row per form rule 1 distinguishes.
fn policy_arn_cases() -> Vec<(&'static str, String, Expect)> {
    vec![
        // ---- ARNs that NAME a revision: the member's own expression words the refusal ----
        (
            "a policy id one character wider than a policy's",
            here("abcdef1234567"),
            Expect::Clause,
        ),
        (
            "a policy id one character narrower than a policy's",
            here("abcdef12345"),
            Expect::Clause,
        ),
        (
            "a policy id of the case a policy id is not spelled in",
            here("ABCDEF123456"),
            Expect::Clause,
        ),
        (
            "a version the clause refuses",
            here("abcdef123456:0"),
            Expect::Clause,
        ),
        (
            "a version filling the digits a version spells, with a leading zero",
            here("abcdef123456:012345678901"),
            Expect::Clause,
        ),
        (
            "a resource field filling the extent the model spells",
            here(&"a".repeat(RESOURCE_MAX_LENGTH)),
            Expect::Clause,
        ),
        // ---- values this service could not read as one of its policy ARNs ----
        (
            "a resource field one character past that extent",
            here(&"a".repeat(RESOURCE_MAX_LENGTH + 1)),
            Expect::Unreadable,
        ),
        (
            "a version one digit past the digits a version spells",
            here("abcdef123456:1234567890123"),
            Expect::Unreadable,
        ),
        (
            "the resource type with no policy id behind it",
            here(""),
            Expect::Unreadable,
        ),
        (
            "an ARN padded to the member's whole length",
            padded_to(ARN_MAX_LENGTH),
            Expect::Unreadable,
        ),
        (
            "a value one character past the member's length",
            "r".repeat(ARN_MAX_LENGTH + 1),
            Expect::Unreadable,
        ),
        (
            "a bare policy id rather than an ARN",
            "abcdef123456".to_string(),
            Expect::Unreadable,
        ),
        (
            "an ARN of another resource of this service",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:model-invocation-job/abcdef123456"),
            Expect::Unreadable,
        ),
        (
            "an ARN of another service",
            format!("arn:aws:iam::{ACCOUNT}:role/not-a-policy"),
            Expect::Unreadable,
        ),
        // ---- the values this rule refuses nothing for ----
        (
            "a well-formed ARN of this endpoint nothing minted",
            here("00000000000z"),
            Expect::Reaches,
        ),
        (
            "a well-formed versioned ARN of this endpoint nothing minted",
            here("00000000000z:1"),
            Expect::Reaches,
        ),
    ]
}

/// The three operations that reach `AutomatedReasoningPolicyArn` at a `policyArn` URI label,
/// each as the request that carries `policy_arn` there.
fn policy_arn_requests(policy_arn: &str) -> Vec<(&'static str, &'static str, String)> {
    let encoded = label(policy_arn);
    vec![
        (
            "GetAutomatedReasoningPolicy",
            "GET",
            format!("/automated-reasoning-policies/{encoded}"),
        ),
        (
            "ListAutomatedReasoningPolicyBuildWorkflows",
            "GET",
            format!("/automated-reasoning-policies/{encoded}/build-workflows"),
        ),
        (
            "DeleteAutomatedReasoningPolicy",
            "DELETE",
            format!("/automated-reasoning-policies/{encoded}"),
        ),
    ]
}

/// RULE 1: which refusal a submitted `policyArn` draws follows from whether this service READ it
/// as the ARN of a policy revision, over every spelling, field and length the rule spans and over
/// three operations reaching that one shape.
#[tokio::test]
async fn a_refused_policy_arn_states_the_class_this_service_read_it_as() {
    let emu = emulator();
    for (form, value, expect) in policy_arn_cases() {
        for (operation, method, path) in policy_arn_requests(&value) {
            let case = format!("{operation}, {form}");
            let reply = emu.call(method, &path, None).await;
            match expect {
                Expect::Unreadable => {
                    assert_eq!(
                        (reply.status, reply.error.as_deref()),
                        (400, Some("ValidationException")),
                        "case {case:?}: expected 400 ValidationException, got {} {:?}",
                        reply.status,
                        reply.body
                    );
                    assert_eq!(
                        message(&reply),
                        UNREADABLE_ARN,
                        "case {case:?}: expected the message {UNREADABLE_ARN:?}, got {:?}",
                        message(&reply)
                    );
                }
                Expect::Clause => {
                    assert_eq!(
                        (reply.status, reply.error.as_deref()),
                        (400, Some("ValidationException")),
                        "case {case:?}: expected 400 ValidationException, got {} {:?}",
                        reply.status,
                        reply.body
                    );
                    let stated = message(&reply);
                    assert!(
                        stated.starts_with("1 validation error detected: "),
                        "case {case:?}: expected the constraint envelope, got {stated:?}"
                    );
                    assert!(
                        stated.contains(
                            "at 'policyArn' failed to satisfy constraint: Member must satisfy \
                             regular expression pattern:"
                        ),
                        "case {case:?}: expected the member's own clause, got {stated:?}"
                    );
                }
                Expect::Reaches => {
                    assert_ne!(
                        reply.status, 400,
                        "case {case:?}: expected the ARN to be read and the request to reach the \
                         operation, got 400 with {:?}",
                        message(&reply)
                    );
                }
            }
        }
    }
}

/// `POST /projects`, answering the `(id, arn)` of the project it minted.
async fn given_project(emu: &Emulator, name: &str) -> (String, String) {
    let created = emu
        .call("POST", "/projects", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        created.status, 200,
        "case setup: CreateProject must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("id"), created.text("arn"))
}

/// `GET /v1/projects/{projectIdentifier}/data_retention/storage/{modelProvider}`.
async fn read_storage(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/v1/projects/{}/data_retention/storage/{MODEL_PROVIDER}",
            label(identifier)
        ),
        None,
    )
    .await
}

/// RULE 2: a project ARN placing the project at an endpoint this service does not serve is
/// refused 400 ahead of the lookup — the region field stating the region sentence and every other
/// foreign field the family's own — while an identifier this endpoint CAN resolve is answered for
/// the record it holds.
#[tokio::test]
async fn a_project_arn_the_read_will_not_serve_is_refused_before_the_project_is_resolved() {
    let emu = emulator();
    let (project_id, project_arn) = given_project(&emu, "arn-reads-before-the-lookup").await;

    // (case, the identifier the read carries, the status, the wire error code, the sentence)
    let rows: Vec<(&str, String, u16, &str, &str)> = vec![
        (
            "the project's own ARN in another Region",
            format!("arn:aws:bedrock:eu-west-1:{ACCOUNT}:project/{project_id}"),
            400,
            "ValidationException",
            ARN_NOT_VALID_FOR_REGION,
        ),
        (
            "a project ARN of another Region on another continent",
            format!("arn:aws:bedrock:ap-southeast-2:{ACCOUNT}:project/{project_id}"),
            400,
            "ValidationException",
            ARN_NOT_VALID_FOR_REGION,
        ),
        (
            "a project ARN of another account",
            format!("arn:aws:bedrock:{REGION}:210987654321:project/{project_id}"),
            400,
            "ValidationException",
            UNREADABLE_ARN,
        ),
        (
            "a project ARN of a partition this endpoint does not mint ARNs in",
            format!("arn:aws-us-gov:bedrock:{REGION}:{ACCOUNT}:project/{project_id}"),
            400,
            "ValidationException",
            UNREADABLE_ARN,
        ),
        (
            "an identifier naming no project of this endpoint",
            "proj_abcdefghijklmnopqrst".to_string(),
            404,
            "ResourceNotFoundException",
            PROJECT_NOT_FOUND,
        ),
        (
            "the project's own id, which holds no record for this provider",
            project_id.clone(),
            404,
            "ResourceNotFoundException",
            NO_CONFIGURATION,
        ),
        (
            "the project's own ARN, which holds no record for this provider",
            project_arn.clone(),
            404,
            "ResourceNotFoundException",
            NO_CONFIGURATION,
        ),
    ];

    for (case, identifier, status, code, sentence) in rows {
        let reply = read_storage(&emu, &identifier).await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (status, Some(code)),
            "case {case:?}: expected {status} {code}, got {} {:?} {:?}",
            reply.status,
            reply.error,
            reply.body
        );
        assert_eq!(
            message(&reply),
            sentence,
            "case {case:?}: expected the message {sentence:?}, got {:?}",
            message(&reply)
        );
    }
}

/// RULE 3: the write of a project's retention storage is one whose clauses this service states by
/// the member's position alone, so the clause about the `@required` member a request left out of
/// its body states that position and no serialization of the absence.
#[tokio::test]
async fn an_absent_required_member_of_a_position_stating_operation_states_its_position() {
    let emu = emulator();
    let (project_id, _) = given_project(&emu, "absent-member-position").await;

    let reply = emu
        .call(
            "PUT",
            &format!(
                "/v1/projects/{}/data_retention/storage/{MODEL_PROVIDER}",
                label(&project_id)
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case the write with no storageDestination: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let expected = "1 validation error detected: Value at 'storageDestination' failed to satisfy \
                    constraint: Member must not be null";
    assert_eq!(
        message(&reply),
        expected,
        "case the write with no storageDestination: expected {expected:?}, got {:?}",
        message(&reply)
    );
}
