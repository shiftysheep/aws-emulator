// SPDX-License-Identifier: CC0-1.0

//! Which `policyDocument` a curation policy can be written with.
//!
//! One rule, asserted over a table rather than over the one document a report cites:
//! `policyDocument` is "The policy's rules, as a Cedar policy document", so a document
//! the Cedar language itself reads as a single static policy is stored, and one it does
//! not is refused with the modelled 400 naming the member — the fixed sentence followed
//! by the parser's own reason for THAT document — while nothing is written. The rule
//! holds wherever the member is written: on the create that mints the policy and on the
//! update that replaces the rule the policy carries.
//!
//! The rows differ along what the rule generalises over: the FORM of the document (a
//! permit, a forbid, a conditioned permit, an annotated policy; text cut short, text
//! that is not Cedar at all, a template with a slot where a static policy must stand,
//! and two policies where one must stand).

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateCurationPolicyInput, CreateCurationPolicyOutput, GetCurationPolicyInput,
    GetCurationPolicyOutput, UpdateCurationPolicyInput, CREATE_CURATION_POLICY_INPUT_SCHEMA,
    GET_CURATION_POLICY_INPUT_SCHEMA, UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::Wire;

/// The fixed text every refusal of a `policyDocument` states, before the parser's reason
/// for the document the request carried.
const REFUSAL: &str = "policyDocument must be a single well-formed static Cedar policy: ";

/// A well-formed document the policies of this suite are created with, so an update's
/// refusal can be told to have changed nothing.
const STORED_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// A `CreateCurationPolicy` request carrying `policy_document`.
fn create_input(name: &str, policy_document: &str) -> CreateCurationPolicyInput {
    CreateCurationPolicyInput {
        name: name.to_string(),
        policy_document: policy_document.to_string(),
        ..Default::default()
    }
}

/// `GetCurationPolicy` on `curation_policy_id`, which must be served.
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

/// How many curation policies this store holds, so a refused create can be told to have
/// minted none.
fn stored_policies(wire: &Wire) -> usize {
    wire.store().lock().curation_policies.len()
}

/// Every document the table drives both operations with.
///
/// `(the case, the document, the parser reason the refusal must state — `None` for a
/// document that is stored instead)`. A `Some(reason)` row states the reason Cedar's
/// parser gives for THAT text; a row with no reason named is one the service stores.
fn rows() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    vec![
        (
            "a permit over any principal, action and resource",
            "permit(principal, action, resource);",
            None,
        ),
        (
            "a forbid naming an action and a resource type",
            "forbid ( principal, action == AWS::Context::Action::\"PublishChangeSet\", \
             resource is AWS::Context::ChangeSet );",
            None,
        ),
        (
            "a permit with a when clause over the request context",
            STORED_DOCUMENT,
            None,
        ),
        (
            "an annotated policy, which Cedar admits on a static policy",
            "@id(\"holds-renames\")\npermit(principal, action, resource);",
            None,
        ),
        (
            // The recorded instance of this class: a document whose text stops before
            // the policy is complete.
            "a policy cut short after its action",
            "permit ( principal, action,",
            Some("unexpected end of input"),
        ),
        (
            "text that is not a Cedar policy at all",
            "{\"Effect\": \"Allow\"}",
            Some(""),
        ),
        (
            "a template, where a single STATIC policy must stand",
            "permit(principal == ?principal, action, resource);",
            Some(""),
        ),
        (
            "two policies, where a single one must stand",
            "permit(principal, action, resource);forbid(principal, action, resource);",
            Some(""),
        ),
    ]
}

/// What a refusal of `policy_document` must state, checked against the whole message:
/// the fixed sentence, then the parser's reason — which, where the row names one, is
/// that reason exactly.
fn assert_refusal(case: &str, status: u16, code: &str, message: &str, reason: &str) {
    assert_eq!(
        (status, code),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
    );
    assert!(
        message.starts_with(REFUSAL),
        "case {case:?}: expected a message opening {REFUSAL:?}, got {message:?}"
    );
    let stated = &message[REFUSAL.len()..];
    assert!(
        !stated.is_empty(),
        "case {case:?}: expected the parser's reason after the sentence, got {message:?}"
    );
    if !reason.is_empty() {
        assert_eq!(
            stated, reason,
            "case {case:?}: expected the reason {reason:?}, got {stated:?}"
        );
    }
}

/// A create stores a document Cedar reads as one static policy, and refuses every other
/// document without minting a policy for it.
#[tokio::test]
async fn a_create_takes_only_a_single_static_cedar_policy() {
    let wire = Wire::new();

    for (case, document, reason) in rows() {
        let held = stored_policies(&wire);
        let input = create_input("policy-document", document);
        match reason {
            None => {
                let created: CreateCurationPolicyOutput = wire
                    .served(
                        case,
                        "CreateCurationPolicy",
                        CREATE_CURATION_POLICY_INPUT_SCHEMA,
                        &input,
                        200,
                    )
                    .await;
                assert_eq!(
                    created.policy_document, document,
                    "case {case:?}: expected the document to be stored, got {:?}",
                    created.policy_document
                );
                let read = get(&wire, case, &created.id).await;
                assert_eq!(
                    read.policy_document, document,
                    "case {case:?}: expected the read to report the stored document, got {:?}",
                    read.policy_document
                );
            }
            Some(reason) => {
                let (status, code, message) = wire
                    .refused(
                        case,
                        "CreateCurationPolicy",
                        CREATE_CURATION_POLICY_INPUT_SCHEMA,
                        &input,
                    )
                    .await;
                assert_refusal(case, status, &code, &message, reason);
                assert_eq!(
                    stored_policies(&wire),
                    held,
                    "case {case:?}: expected the refused create to mint no policy, got \
                     {} policies where {held} stood",
                    stored_policies(&wire)
                );
            }
        }
    }
}

/// An update applies a document Cedar reads as one static policy, and refuses every
/// other document, leaving the policy's stored document and revision where they were.
#[tokio::test]
async fn an_update_takes_only_a_single_static_cedar_policy() {
    let wire = Wire::new();

    for (case, document, reason) in rows() {
        let created: CreateCurationPolicyOutput = wire
            .served(
                case,
                "CreateCurationPolicy",
                CREATE_CURATION_POLICY_INPUT_SCHEMA,
                &create_input("policy-replaced", STORED_DOCUMENT),
                200,
            )
            .await;
        let input = UpdateCurationPolicyInput {
            curation_policy_id: created.id.clone(),
            revision_id: created.revision_id.clone(),
            policy_document: Some(document.to_string()),
            ..Default::default()
        };

        match reason {
            None => {
                let updated: context::ops::types::UpdateCurationPolicyOutput = wire
                    .served(
                        case,
                        "UpdateCurationPolicy",
                        UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                        &input,
                        200,
                    )
                    .await;
                assert_eq!(
                    updated.policy_document, document,
                    "case {case:?}: expected the replacement to be stored, got {:?}",
                    updated.policy_document
                );
            }
            Some(reason) => {
                let (status, code, message) = wire
                    .refused(
                        case,
                        "UpdateCurationPolicy",
                        UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                        &input,
                    )
                    .await;
                assert_refusal(case, status, &code, &message, reason);
                let read = get(&wire, case, &created.id).await;
                assert_eq!(
                    (read.policy_document.as_str(), read.revision_id.as_str()),
                    (STORED_DOCUMENT, created.revision_id.as_str()),
                    "case {case:?}: expected the refused edit to leave the stored document \
                     and revision where they were, got ({:?}, {:?})",
                    read.policy_document,
                    read.revision_id
                );
            }
        }
    }
}
