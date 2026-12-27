// SPDX-License-Identifier: CC0-1.0

//! What editing and deleting a curation policy does to the resource, and what every
//! later read of it reports.
//!
//! Two rules, each asserted over a table rather than over the one request a report
//! cites:
//!
//! * `UpdateCurationPolicy` replaces on the working copy exactly the members the
//!   request carried — "This operation updates only the members that you include. You
//!   can't use it to clear an optional member" — mints a fresh `revisionId` and moves
//!   `updatedAt`, so every later read serves the edited copy. The edit is admitted only
//!   by the working copy's current revision token.
//! * `DeleteCurationPolicy` leaves a tombstone rather than removing the record:
//!   "After the delete, GetCurationPolicy returns the policy with status DELETED", so a
//!   read still answers 200 with every other member as it stood, and nothing else may
//!   change the policy afterwards.
//!
//! The rows differ along what the rules generalise over: which optional members an
//! update carries (name, description, policyDocument, autoRejectAfterSeconds at a
//! documented bound, several at once, none at all), whether the policy has published a
//! version before it is edited or deleted, which revision token a write presents, how
//! many times the delete is called, and whether an agent context still enforces the
//! policy.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateCurationPolicyInput,
    CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteCurationPolicyInput, DeleteCurationPolicyOutput,
    GetCurationPolicyInput, GetCurationPolicyOutput, UpdateCurationPolicyInput,
    UpdateCurationPolicyOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    DELETE_CURATION_POLICY_INPUT_SCHEMA, GET_CURATION_POLICY_INPUT_SCHEMA,
    UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{mapping, seconds, Wire, ACCOUNT, REGION};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document" of 1 to 5,120 characters.
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// Another well-formed Cedar policy document, for an edit that replaces the rule.
const REPLACEMENT_DOCUMENT: &str = "forbid(principal, action, resource);";

/// `CurationPolicyStatus`: "The policy has never been published, so no agent context
/// enforces it."
const DRAFT: &str = "DRAFT";

/// `CurationPolicyStatus`: "The policy has a published version, which the agent
/// contexts associated with it enforce."
const ACTIVE: &str = "ACTIVE";

/// `CurationPolicyStatus`: "The policy is deleted. Nothing enforces it, and only
/// GetCurationPolicy still returns it."
const DELETED: &str = "DELETED";

/// A `CurationPolicyId` satisfying the member's pattern that names nothing.
const ABSENT_POLICY: &str = "pol-11111111111111111111111111111111";

/// The smallest `autoRejectAfterSeconds` its own doc admits: "Valid range: 86,400 (1
/// day) to 15,552,000 (180 days)."
const MIN_WINDOW: i64 = 86_400;

/// The largest one, from the same sentence.
const MAX_WINDOW: i64 = 15_552_000;

/// A `CreateCurationPolicy` request carrying only the two `@required` members.
fn create_input(name: &str) -> CreateCurationPolicyInput {
    CreateCurationPolicyInput {
        name: name.to_string(),
        policy_document: POLICY_DOCUMENT.to_string(),
        description: Some("Holds entity renames for review".to_string()),
        ..Default::default()
    }
}

/// An `UpdateCurationPolicy` request that changes nothing, for a row to fill in.
fn update_input(curation_policy_id: &str, revision_id: &str) -> UpdateCurationPolicyInput {
    UpdateCurationPolicyInput {
        curation_policy_id: curation_policy_id.to_string(),
        revision_id: revision_id.to_string(),
        ..Default::default()
    }
}

/// The ARN a curation policy of this account carries —
/// `CurationPolicyArnString`'s pattern.
fn expected_curation_policy_arn(id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:curation-policy/{id}")
}

/// `CreateCurationPolicy` over `input`, which must be served.
async fn create(
    wire: &Wire,
    case: &str,
    input: &CreateCurationPolicyInput,
) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// `CreateCurationPolicyVersion` on the working copy at `revision_id`, which must be
/// served.
async fn publish(
    wire: &Wire,
    case: &str,
    curation_policy_id: &str,
    revision_id: &str,
) -> CreateCurationPolicyVersionOutput {
    wire.served(
        case,
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        &CreateCurationPolicyVersionInput {
            curation_policy_id: curation_policy_id.to_string(),
            revision_id: revision_id.to_string(),
            client_token: None,
        },
        200,
    )
    .await
}

/// `UpdateCurationPolicy` over `input`, which must be served.
async fn update(
    wire: &Wire,
    case: &str,
    input: &UpdateCurationPolicyInput,
) -> UpdateCurationPolicyOutput {
    wire.served(
        case,
        "UpdateCurationPolicy",
        UPDATE_CURATION_POLICY_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// `DeleteCurationPolicy` on `curation_policy_id`, which must be served.
async fn delete(wire: &Wire, case: &str, curation_policy_id: &str) -> DeleteCurationPolicyOutput {
    wire.served(
        case,
        "DeleteCurationPolicy",
        DELETE_CURATION_POLICY_INPUT_SCHEMA,
        &DeleteCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
        },
        200,
    )
    .await
}

/// `GetCurationPolicy` on `curation_policy_id` at `version`, which must be served.
async fn get(
    wire: &Wire,
    case: &str,
    curation_policy_id: &str,
    version: Option<&str>,
) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            version: version.map(str::to_string),
        },
        200,
    )
    .await
}

/// Every member of a curation policy as a read reports it, so what a write answered and
/// what a later read reports are compared as one value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    id: String,
    arn: String,
    name: String,
    status: String,
    policy_document: String,
    description: Option<String>,
    auto_reject_after_seconds: Option<i64>,
    last_published_version: Option<String>,
    revision_id: String,
}

/// That rendering of a create's answer.
fn created_report(created: &CreateCurationPolicyOutput) -> Reported {
    Reported {
        id: created.id.clone(),
        arn: created.arn.clone(),
        name: created.name.clone(),
        status: created.status.clone(),
        policy_document: created.policy_document.clone(),
        description: created.description.clone(),
        auto_reject_after_seconds: created.auto_reject_after_seconds,
        last_published_version: created.last_published_version.clone(),
        revision_id: created.revision_id.clone(),
    }
}

/// The same rendering of an update's answer.
fn updated_report(updated: &UpdateCurationPolicyOutput) -> Reported {
    Reported {
        id: updated.id.clone(),
        arn: updated.arn.clone(),
        name: updated.name.clone(),
        status: updated.status.clone(),
        policy_document: updated.policy_document.clone(),
        description: updated.description.clone(),
        auto_reject_after_seconds: updated.auto_reject_after_seconds,
        last_published_version: updated.last_published_version.clone(),
        revision_id: updated.revision_id.clone(),
    }
}

/// The same rendering of a read's answer.
fn read_report(read: &GetCurationPolicyOutput) -> Reported {
    Reported {
        id: read.id.clone(),
        arn: read.arn.clone(),
        name: read.name.clone(),
        status: read.status.clone(),
        policy_document: read.policy_document.clone(),
        description: read.description.clone(),
        auto_reject_after_seconds: read.auto_reject_after_seconds,
        last_published_version: read.last_published_version.clone(),
        revision_id: read.revision_id.clone(),
    }
}

/// An update replaces exactly the members the request carried, and every later read of
/// the working copy serves the edited copy under its new revision token.
#[tokio::test]
async fn an_update_replaces_the_members_it_carries_and_nothing_else() {
    let wire = Wire::new();
    let renamed = "policy-renamed";
    let redescribed = "holds every change set for review";
    // `(the case, the request members, the projection the edit must leave)`. The last
    // element is applied to the created report, so a row states only what it changes.
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, UpdateCurationPolicyInput, fn(&mut Reported))> = vec![
        (
            "no optional member at all, which changes nothing but the revision",
            UpdateCurationPolicyInput::default(),
            |_| {},
        ),
        (
            "a new name",
            UpdateCurationPolicyInput {
                name: Some(renamed.to_string()),
                ..Default::default()
            },
            |expected| expected.name = "policy-renamed".to_string(),
        ),
        (
            "a new description",
            UpdateCurationPolicyInput {
                description: Some(redescribed.to_string()),
                ..Default::default()
            },
            |expected| {
                expected.description = Some("holds every change set for review".to_string());
            },
        ),
        (
            // `description`'s doc across this service: "An empty string is the same as
            // none."
            "an empty description, which is the same as none",
            UpdateCurationPolicyInput {
                description: Some(String::new()),
                ..Default::default()
            },
            |expected| expected.description = None,
        ),
        (
            "a new policy document",
            UpdateCurationPolicyInput {
                policy_document: Some(REPLACEMENT_DOCUMENT.to_string()),
                ..Default::default()
            },
            |expected| expected.policy_document = REPLACEMENT_DOCUMENT.to_string(),
        ),
        (
            "the smallest documented auto-reject window",
            UpdateCurationPolicyInput {
                auto_reject_after_seconds: Some(MIN_WINDOW),
                ..Default::default()
            },
            |expected| expected.auto_reject_after_seconds = Some(MIN_WINDOW),
        ),
        (
            "the largest documented auto-reject window",
            UpdateCurationPolicyInput {
                auto_reject_after_seconds: Some(MAX_WINDOW),
                ..Default::default()
            },
            |expected| expected.auto_reject_after_seconds = Some(MAX_WINDOW),
        ),
        (
            "every editable member at once",
            UpdateCurationPolicyInput {
                name: Some(renamed.to_string()),
                description: Some(redescribed.to_string()),
                policy_document: Some(REPLACEMENT_DOCUMENT.to_string()),
                auto_reject_after_seconds: Some(MIN_WINDOW),
                ..Default::default()
            },
            |expected| {
                expected.name = "policy-renamed".to_string();
                expected.description = Some("holds every change set for review".to_string());
                expected.policy_document = REPLACEMENT_DOCUMENT.to_string();
                expected.auto_reject_after_seconds = Some(MIN_WINDOW);
            },
        ),
    ];

    for (case, patch, change) in rows {
        let created = create(&wire, case, &create_input("policy-edited")).await;
        let input = UpdateCurationPolicyInput {
            curation_policy_id: created.id.clone(),
            revision_id: created.revision_id.clone(),
            ..patch
        };
        let updated = update(&wire, case, &input).await;

        let mut expected = created_report(&created);
        expected.revision_id = updated.revision_id.clone();
        change(&mut expected);
        let actual = updated_report(&updated);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the update to answer {expected:?}, got {actual:?}"
        );
        assert_ne!(
            updated.revision_id, created.revision_id,
            "case {case:?}: expected the edit to mint a new revision token, got {:?} twice",
            updated.revision_id
        );
        assert!(
            seconds(updated.updated_at) >= seconds(updated.created_at),
            "case {case:?}: expected updatedAt at or after createdAt, got {:?} and {:?}",
            seconds(updated.updated_at),
            seconds(updated.created_at)
        );
        assert_eq!(
            seconds(updated.created_at),
            seconds(created.created_at),
            "case {case:?}: expected createdAt to stay where the create put it, got {:?}",
            seconds(updated.created_at)
        );

        // The working copy a later read serves is the one the edit left.
        for named in [None, Some("DRAFT")] {
            let read = get(&wire, case, &created.id, named).await;
            let actual = read_report(&read);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected a read naming {named:?} to report the edited \
                 working copy as {expected:?}, got {actual:?}"
            );
        }
    }
}

/// An edit is admitted only by the working copy's current revision token, and only for a
/// policy this account holds; a refused edit leaves the resource untouched.
#[tokio::test]
async fn an_update_is_admitted_only_by_the_current_revision() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to edit", &create_input("policy-revisions")).await;
    let updated = update(
        &wire,
        "the first edit",
        &UpdateCurationPolicyInput {
            description: Some("the first edit".to_string()),
            ..update_input(&created.id, &created.revision_id)
        },
    )
    .await;

    // `CurationPolicyRevision` is "an opaque revision token … AWS Context generates it
    // and compares it exactly", so every token that is not the current one is refused
    // the same way — whether this service never minted it or the working copy has moved
    // past it.
    let rows: Vec<(&str, String)> = vec![
        (
            "a token no revision of this policy ever carried",
            "not-the-current-revision".to_string(),
        ),
        (
            "the revision the create reported, which the edit advanced past",
            created.revision_id.clone(),
        ),
    ];

    for (case, revision) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "UpdateCurationPolicy",
                UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                &UpdateCurationPolicyInput {
                    description: Some("an edit on a stale revision".to_string()),
                    ..update_input(&created.id, &revision)
                },
            )
            .await;
        let expected = format!(
            "Revision conflict on policy {} (expected revisionId={revision})",
            created.id
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (409, "ConflictException", expected.as_str()),
            "case {case:?}: expected the modelled 409 stating {expected:?}, got ({status}, \
             {code:?}, {message:?})"
        );

        let read = get(&wire, case, &created.id, None).await;
        assert_eq!(
            read_report(&read),
            updated_report(&updated),
            "case {case:?}: expected the refused edit to leave the policy as the first \
             edit left it, got {:?}",
            read_report(&read)
        );
    }

    let case = "a policy this account does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "UpdateCurationPolicy",
            UPDATE_CURATION_POLICY_INPUT_SCHEMA,
            &update_input(ABSENT_POLICY, &updated.revision_id),
        )
        .await;
    let expected = format!("Curation policy not found: {ABSENT_POLICY}");
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, "ResourceNotFoundException", expected.as_str()),
        "case {case:?}: expected the modelled 404 stating {expected:?}, got ({status}, \
         {code:?}, {message:?})"
    );
}

/// A delete leaves the tombstone a read still answers for: status DELETED, every other
/// member as it stood, and a second delete that succeeds just as the first did.
#[tokio::test]
async fn a_delete_leaves_a_readable_tombstone() {
    let wire = Wire::new();
    // `(the case, how many versions the policy publishes first, how many times it is
    // deleted)`: "Deleting a policy that is already deleted succeeds."
    let rows: Vec<(&str, u32, u32)> = vec![
        ("an unpublished draft, deleted once", 0, 1),
        ("a published policy, deleted once", 1, 1),
        ("a published policy, deleted twice", 2, 2),
    ];

    for (case, publications, deletions) in rows {
        let created = create(&wire, case, &create_input("policy-deleted")).await;
        let mut revision = created.revision_id.clone();
        let mut newest: Option<String> = None;
        for publication in 1..=publications {
            let published = publish(&wire, case, &created.id, &revision).await;
            revision = published.revision_id.clone();
            newest = Some(publication.to_string());
        }

        let before = read_report(&get(&wire, case, &created.id, None).await);
        assert_eq!(
            (before.status.as_str(), before.last_published_version.clone()),
            (
                if publications == 0 { DRAFT } else { ACTIVE },
                newest.clone()
            ),
            "case {case:?}: expected the policy to stand at its published state before \
             the delete, got ({:?}, {:?})",
            before.status,
            before.last_published_version
        );

        for deletion in 1..=deletions {
            let case = format!("{case} (delete {deletion})");
            delete(&wire, &case, &created.id).await;

            // "After the delete, GetCurationPolicy returns the policy with status
            // DELETED": every other member is the one the policy carried.
            let expected = Reported {
                status: DELETED.to_string(),
                arn: expected_curation_policy_arn(&created.id),
                ..before.clone()
            };
            let read = get(&wire, &case, &created.id, None).await;
            let actual = read_report(&read);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the read to report the tombstone as {expected:?}, \
                 got {actual:?}"
            );

            // Each version the policy published stays readable, as the status enum says:
            // "only GetCurationPolicy still returns it".
            for version in 1..=publications {
                let version = version.to_string();
                let read = get(&wire, &case, &created.id, Some(&version)).await;
                assert_eq!(
                    read.status.as_str(),
                    DELETED,
                    "case {case:?}: expected version {version} of a deleted policy to \
                     report the resource's status, got {:?}",
                    read.status
                );
            }
        }
    }
}

/// A deleted policy is a tombstone nothing else may change: an edit and a publication
/// addressed to it are both refused by its own state, and the record stays as the delete
/// left it.
#[tokio::test]
async fn a_deleted_policy_refuses_every_write() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to delete", &create_input("policy-tombstone")).await;
    let published = publish(&wire, "its first version", &created.id, &created.revision_id).await;
    delete(&wire, "the delete", &created.id).await;

    let expected_message = format!(
        "Curation policy {} is {DELETED} and can't be changed.",
        created.id
    );
    // Each write of the resource, presenting the revision the policy carried when it was
    // deleted: the token is current, and the status alone is what refuses the request.
    let rows: Vec<(&str, &str, &aws_smithy_schema::Schema, RequestBody)> = vec![
        (
            "an edit of the working copy",
            "UpdateCurationPolicy",
            UPDATE_CURATION_POLICY_INPUT_SCHEMA,
            RequestBody::Update(UpdateCurationPolicyInput {
                description: Some("an edit after the delete".to_string()),
                ..update_input(&created.id, &published.revision_id)
            }),
        ),
        (
            "a publication of the working copy",
            "CreateCurationPolicyVersion",
            CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
            RequestBody::Publish(CreateCurationPolicyVersionInput {
                curation_policy_id: created.id.clone(),
                revision_id: published.revision_id.clone(),
                client_token: None,
            }),
        ),
    ];

    for (case, operation, schema, body) in rows {
        let (status, code, message) = match &body {
            RequestBody::Update(input) => wire.refused(case, operation, schema, input).await,
            RequestBody::Publish(input) => wire.refused(case, operation, schema, input).await,
        };
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (409, "ConflictException", expected_message.as_str()),
            "case {case:?}: expected the modelled 409 stating {expected_message:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }

    let read = get(&wire, "the policy after the refusals", &created.id, None).await;
    assert_eq!(
        (read.status.as_str(), read.revision_id.as_str()),
        (DELETED, published.revision_id.as_str()),
        "expected the refused writes to leave the tombstone as the delete left it, got \
         ({:?}, {:?})",
        read.status,
        read.revision_id
    );
}

/// The request one row of the table above sends, so two operations' input shapes travel
/// in one table.
enum RequestBody {
    Update(UpdateCurationPolicyInput),
    Publish(CreateCurationPolicyVersionInput),
}

/// A policy an agent context still enforces cannot be deleted: "While the policy is
/// associated with any agent context, the request fails with ConflictException."
#[tokio::test]
async fn a_policy_an_agent_context_enforces_is_not_deleted() {
    let wire = Wire::new();
    let held = wire.create_connection("a held connection", "my-source").await;
    let created = create(&wire, "a policy to associate", &create_input("policy-inuse")).await;
    let other = create(&wire, "a policy nothing enforces", &create_input("policy-free")).await;

    let context_created: CreateAgentContextOutput = wire
        .served(
            "an agent context enforcing the policy",
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&held.id)],
                curation_policy_ids: Some(vec![created.id.clone()]),
                ..Default::default()
            },
            200,
        )
        .await;

    let case = "a policy an agent context still enforces";
    let (status, code, message) = wire
        .refused(
            case,
            "DeleteCurationPolicy",
            DELETE_CURATION_POLICY_INPUT_SCHEMA,
            &DeleteCurationPolicyInput {
                curation_policy_id: created.id.clone(),
            },
        )
        .await;
    let expected = format!(
        "Curation policy {} is associated with one or more agent contexts. Disassociate \
         it with DisassociateCurationPolicy, and then retry the request.",
        created.id
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (409, "ConflictException", expected.as_str()),
        "case {case:?}: expected the modelled 409 stating {expected:?}, got ({status}, \
         {code:?}, {message:?})"
    );
    assert!(
        !context_created.id.is_empty(),
        "case {case:?}: expected the agent context that caused the conflict to exist, got \
         {context_created:?}"
    );

    let read = get(&wire, case, &created.id, None).await;
    assert_eq!(
        read.status.as_str(),
        DRAFT,
        "case {case:?}: expected the refused delete to leave the policy where it was, got \
         {:?}",
        read.status
    );

    // The policy no agent context names is deleted while that one is not, so the
    // refusal is about the association rather than about this account's policies.
    let case = "a policy no agent context enforces";
    delete(&wire, case, &other.id).await;
    let read = get(&wire, case, &other.id, None).await;
    assert_eq!(
        read.status.as_str(),
        DELETED,
        "case {case:?}: expected the delete to leave the tombstone, got {:?}",
        read.status
    );

    let case = "a policy this account does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "DeleteCurationPolicy",
            DELETE_CURATION_POLICY_INPUT_SCHEMA,
            &DeleteCurationPolicyInput {
                curation_policy_id: ABSENT_POLICY.to_string(),
            },
        )
        .await;
    let expected = format!("Curation policy not found: {ABSENT_POLICY}");
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, "ResourceNotFoundException", expected.as_str()),
        "case {case:?}: expected the modelled 404 stating {expected:?}, got ({status}, \
         {code:?}, {message:?})"
    );
}

/// A `clientToken` retried with the same parameters returns the policy the first edit
/// left; the same token carrying different parameters is refused by name.
#[tokio::test]
async fn a_client_token_replays_the_edit_it_first_applied() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to edit", &create_input("policy-replayed")).await;
    let token = "curation-policy-update-token";
    let input = UpdateCurationPolicyInput {
        client_token: Some(token.to_string()),
        description: Some("the replayed edit".to_string()),
        ..update_input(&created.id, &created.revision_id)
    };

    let case = "the same token and the same parameters";
    let first = update(&wire, case, &input).await;
    let again = update(&wire, case, &input).await;
    assert_eq!(
        updated_report(&again),
        updated_report(&first),
        "case {case:?}: expected the retry to answer with the policy the first edit left, \
         got {:?}",
        updated_report(&again)
    );

    let case = "the same token with a different description";
    let (status, code, message) = wire
        .refused(
            case,
            "UpdateCurationPolicy",
            UPDATE_CURATION_POLICY_INPUT_SCHEMA,
            &UpdateCurationPolicyInput {
                description: Some("another edit under the same token".to_string()),
                ..input.clone()
            },
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
    );
    assert!(
        message.contains("clientToken"),
        "case {case:?}: expected the message to name clientToken, got {message:?}"
    );
}
