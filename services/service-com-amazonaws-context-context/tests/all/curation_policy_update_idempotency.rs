// SPDX-License-Identifier: CC0-1.0

//! What `UpdateCurationPolicy`'s `clientToken` does to a retry, and what it answers when
//! the same token comes back carrying a different request.
//!
//! One rule, asserted over a table rather than over the one request a report cites.
//! `clientToken`'s doc: "Makes a retry safe: the same token with the same parameters
//! returns the current policy instead of a ConflictException. A token used with different
//! parameters is a ValidationException whose message names clientToken, checked first. A
//! retry with the same parameters after the policy was deleted is a ConflictException."
//!
//! So, for a token this operation already remembers:
//!
//! * the SAME request is applied once and every retry answers with the policy that one
//!   edit left — the working copy does not move again and no second revision is minted;
//! * a DIFFERENT request is refused 400 `ValidationException`, reason
//!   `fieldValidationFailed`, naming `clientToken`, BEFORE the revision token and the
//!   addressed policy are looked at, and the refusal states the rule in fixed text: the
//!   token the caller sent, the policy the request addressed and this operation's name are
//!   not spliced into it;
//! * the same request addressed to a policy that has since been deleted is refused 409
//!   `ConflictException`.
//!
//! The rows differ along what the rule generalises over: which members the remembered
//! request carried, which member of the retry differs from it (each editable member, the
//! revision token, the addressed policy, and a member dropped rather than changed), which
//! token value carries the request, and how many times the retry is sent.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateCurationPolicyInput, CreateCurationPolicyOutput, DeleteCurationPolicyInput,
    DeleteCurationPolicyOutput, GetCurationPolicyInput, GetCurationPolicyOutput,
    UpdateCurationPolicyInput, UpdateCurationPolicyOutput, CREATE_CURATION_POLICY_INPUT_SCHEMA,
    DELETE_CURATION_POLICY_INPUT_SCHEMA, GET_CURATION_POLICY_INPUT_SCHEMA,
    UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::Wire;

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document" of 1 to 5,120 characters.
const POLICY_DOCUMENT: &str = "permit(principal, action, resource);";

/// Another well-formed Cedar policy document, for an edit that replaces the rule.
const REPLACEMENT_DOCUMENT: &str = "forbid(principal, action, resource);";

/// The smallest `autoRejectAfterSeconds` its own doc admits: "from 86,400 (1 day) to
/// 15,552,000 (180 days)".
const MIN_WINDOW: i64 = 86_400;

/// The largest one, from the same sentence.
const MAX_WINDOW: i64 = 15_552_000;

/// A `CurationPolicyId` satisfying the member's pattern that names nothing.
const ABSENT_POLICY: &str = "pol-00000000000000000000000000000000";

/// The sentence this refusal states, which is fixed text: a caller that matches, logs or
/// surfaces it reads the rule, never a value of its own request.
const REUSED_TOKEN_MESSAGE: &str =
    "Invalid value for `clientToken`: the clientToken was already used with a different \
     request. Reuse a token only to retry an identical request; send a new token to make \
     a different change to this curation policy.";

/// `ValidationException.reason` for one member the service refuses.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// Every member of a curation policy a write or a read reports, so what a retry answered
/// and what a later read reports are compared as one value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Policy {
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

/// That rendering of an update's answer.
fn updated_policy(updated: &UpdateCurationPolicyOutput) -> Policy {
    Policy {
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
fn read_policy(read: &GetCurationPolicyOutput) -> Policy {
    Policy {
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

/// A curation policy this account holds, created over the same wire.
async fn create(wire: &Wire, case: &str, name: &str) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        &CreateCurationPolicyInput {
            name: name.to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            description: Some("holds entity renames for review".to_string()),
            ..Default::default()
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

/// `GetCurationPolicy` on the working copy, which must be served.
async fn get(wire: &Wire, case: &str, curation_policy_id: &str) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            version: None,
        },
        200,
    )
    .await
}

/// The members an edit carries, so a row states only the request and not the plumbing.
#[derive(Debug, Clone, Default)]
struct Edit {
    name: Option<String>,
    description: Option<String>,
    policy_document: Option<String>,
    auto_reject_after_seconds: Option<i64>,
}

impl Edit {
    /// The request that sends this edit of `curation_policy_id` at `revision_id` under
    /// `client_token`.
    fn request(
        &self,
        curation_policy_id: &str,
        revision_id: &str,
        client_token: &str,
    ) -> UpdateCurationPolicyInput {
        UpdateCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            revision_id: revision_id.to_string(),
            client_token: Some(client_token.to_string()),
            name: self.name.clone(),
            description: self.description.clone(),
            policy_document: self.policy_document.clone(),
            auto_reject_after_seconds: self.auto_reject_after_seconds,
        }
    }
}

/// An edit of every editable member at once, which the rows below vary one member of.
fn full_edit() -> Edit {
    Edit {
        name: Some("policy-token-edited".to_string()),
        description: Some("the remembered edit".to_string()),
        policy_document: Some(REPLACEMENT_DOCUMENT.to_string()),
        auto_reject_after_seconds: Some(MIN_WINDOW),
    }
}

/// A retry under a remembered token carrying the SAME request is the same edit, however
/// many times it arrives: the working copy stands where the first one left it.
#[tokio::test]
async fn a_remembered_token_replays_one_edit_however_often_it_is_retried() {
    let wire = Wire::new();
    // `(the case, the edit the request carries, how many retries follow it)`.
    let rows: Vec<(&str, Edit, u32)> = vec![
        (
            "no optional member at all, retried once",
            Edit::default(),
            1,
        ),
        (
            "a new name, retried once",
            Edit {
                name: Some("policy-token-renamed".to_string()),
                ..Edit::default()
            },
            1,
        ),
        (
            "a new description, retried three times",
            Edit {
                description: Some("the remembered description".to_string()),
                ..Edit::default()
            },
            3,
        ),
        (
            "a new policy document, retried once",
            Edit {
                policy_document: Some(REPLACEMENT_DOCUMENT.to_string()),
                ..Edit::default()
            },
            1,
        ),
        (
            "the largest documented auto-reject window, retried twice",
            Edit {
                auto_reject_after_seconds: Some(MAX_WINDOW),
                ..Edit::default()
            },
            2,
        ),
        ("every editable member at once, retried twice", full_edit(), 2),
    ];

    for (row, (case, edit, retries)) in rows.into_iter().enumerate() {
        let created = create(&wire, case, "policy-token-replayed").await;
        // The token differs per row, so nothing the rule states depends on its value.
        // `ClientToken` is 1 to 64 characters of printable ASCII.
        let token = format!("replayed-token-{row}");
        let request = edit.request(&created.id, &created.revision_id, &token);

        let first = update(&wire, case, &request).await;
        let expected = updated_policy(&first);
        assert_ne!(
            first.revision_id, created.revision_id,
            "case {case:?}: expected the first edit to mint a new revision token, got {:?} twice",
            first.revision_id
        );

        for retry in 1..=retries {
            let again = update(&wire, case, &request).await;
            let actual = updated_policy(&again);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected retry {retry} to answer with the policy the first \
                 edit left, {expected:?}, got {actual:?}"
            );
        }

        let read = read_policy(&get(&wire, case, &created.id).await);
        assert_eq!(
            read, expected,
            "case {case:?}: expected the working copy to stand where the one edit left it, \
             {expected:?}, got {read:?}"
        );
    }
}

/// A remembered token carrying a DIFFERENT request is refused by name, in fixed text, and
/// writes nothing — whichever member of the request differs.
#[tokio::test]
async fn a_remembered_token_carrying_a_different_request_is_refused_by_name() {
    let wire = Wire::new();
    // `(the case, how the retry differs from the remembered request)`. The closure is
    // handed the request the first edit used, and the answer that edit gave, and changes
    // exactly one thing about the request.
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        &str,
        fn(&mut UpdateCurationPolicyInput, &UpdateCurationPolicyOutput),
    )> = vec![
        ("a different name", |retry, _| {
            retry.name = Some("policy-token-other".to_string());
        }),
        ("a different description", |retry, _| {
            retry.description = Some("another edit under the same token".to_string());
        }),
        ("a different policy document", |retry, _| {
            retry.policy_document = Some(POLICY_DOCUMENT.to_string());
        }),
        ("a different auto-reject window", |retry, _| {
            retry.auto_reject_after_seconds = Some(MAX_WINDOW);
        }),
        (
            "a member the remembered request carried, dropped",
            |retry, _| retry.description = None,
        ),
        // The revision the first edit minted is the CURRENT one, so this request would be
        // admitted on its revision token; the remembered token is what refuses it, which
        // is what "checked first" says.
        ("the revision the first edit minted", |retry, first| {
            retry.revision_id = first.revision_id.clone();
        }),
        // Likewise for a policy this account does not hold: the token is checked before
        // the request's resource is looked up, so the answer is the 400 and not a 404.
        ("another policy altogether", |retry, _| {
            retry.curation_policy_id = ABSENT_POLICY.to_string();
        }),
    ];

    for (row, (case, differ)) in rows.into_iter().enumerate() {
        let created = create(&wire, case, "policy-token-refused").await;
        let token = format!("refused-token-{row}");
        let request = full_edit().request(&created.id, &created.revision_id, &token);
        let first = update(&wire, case, &request).await;

        let mut retry = request.clone();
        differ(&mut retry, &first);

        let (status, members) = wire
            .refused_members(
                case,
                "UpdateCurationPolicy",
                UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                &retry,
            )
            .await;
        let message = members.get("message").cloned().unwrap_or_default();
        let code = members
            .get("__type")
            .map(|named| named.rsplit('#').next().unwrap_or_default().to_string())
            .unwrap_or_default();
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", REUSED_TOKEN_MESSAGE),
            "case {case:?}: expected the modelled 400 stating {REUSED_TOKEN_MESSAGE:?}, got \
             ({status}, {code:?}, {message:?})"
        );
        assert_eq!(
            members.get("reason").map(String::as_str),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected the modelled reason for one refused member, got {:?}",
            members.get("reason")
        );
        // The refusal states the rule: nothing the caller sent is spliced into it.
        for echoed in [token.as_str(), created.id.as_str(), "UpdateCurationPolicy"] {
            assert!(
                !message.contains(echoed),
                "case {case:?}: expected the refusal to state the rule without echoing \
                 {echoed:?}, got {message:?}"
            );
        }

        let read = read_policy(&get(&wire, case, &created.id).await);
        assert_eq!(
            read,
            updated_policy(&first),
            "case {case:?}: expected the refused retry to leave the policy as the first edit \
             left it, got {read:?}"
        );
    }
}

/// A token nothing remembers is not a retry at all: a second edit under its own token is
/// served, so the refusal above is about the token and not about editing twice.
#[tokio::test]
async fn a_fresh_token_edits_the_same_policy_again() {
    let wire = Wire::new();
    let case = "a second edit under its own token";
    let created = create(&wire, case, "policy-token-fresh").await;
    let first = update(
        &wire,
        case,
        &full_edit().request(&created.id, &created.revision_id, "the-first-token"),
    )
    .await;

    let second_edit = Edit {
        description: Some("the second edit".to_string()),
        ..Edit::default()
    };
    let second = update(
        &wire,
        case,
        &second_edit.request(&created.id, &first.revision_id, "the-second-token"),
    )
    .await;

    assert_eq!(
        second.description.as_deref(),
        Some("the second edit"),
        "case {case:?}: expected the second edit to replace the description, got {:?}",
        second.description
    );
    assert_eq!(
        second.name, first.name,
        "case {case:?}: expected the second edit to leave the members it omitted, got {:?}",
        second.name
    );
    assert_ne!(
        second.revision_id, first.revision_id,
        "case {case:?}: expected the second edit to mint a new revision token, got {:?} twice",
        second.revision_id
    );
}

/// "A retry with the same parameters after the policy was deleted is a
/// ConflictException": the token is remembered, but there is no working copy left to
/// answer with.
#[tokio::test]
async fn a_retry_after_the_policy_was_deleted_conflicts() {
    let wire = Wire::new();
    let case = "a retry after the delete";
    let created = create(&wire, case, "policy-token-deleted").await;
    let token = "the-token-of-the-deleted-policy";
    let request = full_edit().request(&created.id, &created.revision_id, token);
    update(&wire, case, &request).await;

    let _deleted: DeleteCurationPolicyOutput = wire
        .served(
            case,
            "DeleteCurationPolicy",
            DELETE_CURATION_POLICY_INPUT_SCHEMA,
            &DeleteCurationPolicyInput {
                curation_policy_id: created.id.clone(),
            },
            200,
        )
        .await;

    let (status, code, message) = wire
        .refused(
            case,
            "UpdateCurationPolicy",
            UPDATE_CURATION_POLICY_INPUT_SCHEMA,
            &request,
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (409, "ConflictException"),
        "case {case:?}: expected the modelled 409 for a retry after the delete, got ({status}, \
         {code:?}, {message:?})"
    );
}
