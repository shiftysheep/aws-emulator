// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy an agent context carries, and the revision that guards
//! every write to it.
//!
//! The rule, from `RevisionId` and `expectedRevisionId`: a resource policy is stored
//! under an opaque revision that a write changing the document replaces and a write of
//! an identical document keeps, and a write that names a revision — `expectedRevisionId`
//! — proceeds only while that value IS the stored revision, so a caller never overwrites
//! or removes a change it has not read.
//!
//! The rows below differ along what the rule generalises over: the policy DOCUMENT (its
//! size, its shape, the whitespace in it), whether the write names a revision, which
//! revision it names (the current one, one the policy has moved past, one no policy ever
//! had, one named while nothing is attached) and which of the two conditional writes
//! carries it — rather than restating one request.
//!
//! A stored policy is reported in the FORM the service holds a policy in rather than in
//! the caller's own bytes, which is why every document asserted here goes through
//! [`crate::resource_policy_canonical_form::stored_form`]; that rendering itself is pinned
//! byte for byte in `resource_policy_canonical_form.rs`.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, DeleteResourcePolicyInput,
    DeleteResourcePolicyOutput, GetResourcePolicyInput, GetResourcePolicyOutput,
    PutResourcePolicyInput, PutResourcePolicyOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    DELETE_RESOURCE_POLICY_INPUT_SCHEMA, GET_RESOURCE_POLICY_INPUT_SCHEMA,
    PUT_RESOURCE_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{expected_agent_context_arn, mapping, Wire};
use crate::resource_policy_canonical_form::stored_form;

/// An `agentContextId` satisfying the member's pattern that names nothing.
const ABSENT_AGENT_CONTEXT: &str = "ac-00000000000000000000000000000000";

/// A `RevisionId` satisfying the shape's pattern that no stored policy was ever minted
/// with.
const FOREIGN_REVISION: &str = "0b2d4f6a-8c1e-4b3d-a5f7-9c1e3a5b7d9f";

/// The policy documents the table spans, each a `ResourcePolicy` the shape admits
/// (`@mediaType("application/json")`, 1 to 20480 characters of `^[\u0009\u000A\u000D\u0020-\u00FF]+$`).
///
/// They differ in size and in form: the smallest document the length constraint admits,
/// a one-statement policy, a two-statement one written across lines, and a document at
/// the modelled maximum length.
fn policy_documents() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest document", "{}".to_string()),
        (
            "one statement",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"context:GetAgentContext"}]}"#
                .to_string(),
        ),
        (
            "two statements across lines",
            "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\"Effect\": \"Allow\", \
             \"Principal\": {\"AWS\": \"arn:aws:iam::444455556666:root\"}, \"Action\": \
             \"context:SearchAgentContext\"},\n    {\"Effect\": \"Deny\", \"Principal\": \"*\", \
             \"Action\": \"context:DeleteAgentContext\"}\n  ]\n}"
                .to_string(),
        ),
        ("the longest document", longest_policy()),
    ]
}

/// A document of exactly 20480 characters — `ResourcePolicy`'s modelled maximum — so the
/// rule is proven at the largest document the service accepts and not only at small ones.
fn longest_policy() -> String {
    let head = r#"{"Version":"2012-10-17","Id":""#;
    let tail = r#"","Statement":[{"Effect":"Allow","Principal":"*","Action":"context:GetAgentContext"}]}"#;
    let padding = 20_480 - head.len() - tail.len();
    format!("{head}{}{tail}", "a".repeat(padding))
}

/// An agent context this account holds, created over the same wire: the resource a
/// policy is attached to.
pub(crate) async fn agent_context(
    wire: &Wire,
    case: &str,
    name: &str,
) -> CreateAgentContextOutput {
    let connection = wire.create_connection(case, name).await;
    wire.served(
        case,
        "CreateAgentContext",
        CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
        &CreateAgentContextInput {
            name: Some(name.to_string()),
            connection_mappings: vec![mapping(&connection.id)],
            ..Default::default()
        },
        200,
    )
    .await
}

/// One `PutResourcePolicy` that must be served.
pub(crate) async fn put_policy(
    wire: &Wire,
    case: &str,
    resource_arn: &str,
    policy: &str,
    expected_revision_id: Option<&str>,
) -> PutResourcePolicyOutput {
    wire.served(
        case,
        "PutResourcePolicy",
        PUT_RESOURCE_POLICY_INPUT_SCHEMA,
        &PutResourcePolicyInput {
            resource_arn: resource_arn.to_string(),
            policy: policy.to_string(),
            expected_revision_id: expected_revision_id.map(str::to_string),
        },
        200,
    )
    .await
}

/// One `GetResourcePolicy` that must be served.
pub(crate) async fn get_policy(
    wire: &Wire,
    case: &str,
    resource_arn: &str,
) -> GetResourcePolicyOutput {
    wire.served(
        case,
        "GetResourcePolicy",
        GET_RESOURCE_POLICY_INPUT_SCHEMA,
        &GetResourcePolicyInput {
            resource_arn: resource_arn.to_string(),
        },
        200,
    )
    .await
}

/// One `DeleteResourcePolicy` that must be served.
async fn delete_policy(
    wire: &Wire,
    case: &str,
    resource_arn: &str,
    expected_revision_id: Option<&str>,
) -> DeleteResourcePolicyOutput {
    wire.served(
        case,
        "DeleteResourcePolicy",
        DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
        &DeleteResourcePolicyInput {
            resource_arn: resource_arn.to_string(),
            expected_revision_id: expected_revision_id.map(str::to_string),
        },
        200,
    )
    .await
}

#[tokio::test]
async fn a_policy_round_trips_and_its_revision_tracks_the_document() {
    let wire = Wire::new();
    let created = agent_context(&wire, "a context to attach a policy to", "policy-host").await;
    let arn = created.arn.clone();

    let mut seen_revisions: Vec<String> = Vec::new();
    for (case, document) in policy_documents() {
        let written = put_policy(&wire, case, &arn, &document, None).await;
        assert_eq!(
            written.resource_arn, arn,
            "case {case:?}: expected the write to report the agent context's ARN {arn:?}, got \
             {:?}",
            written.resource_arn
        );
        assert!(
            !written.revision_id.is_empty()
                && written
                    .revision_id
                    .bytes()
                    .all(|byte| (0x21..=0x7E).contains(&byte)),
            "case {case:?}: a RevisionId is 1 to 255 printable ASCII characters, got {:?}",
            written.revision_id
        );

        // The read reports the PERSISTED document and revision, not anything the write
        // computed on the way out.
        let read = get_policy(&wire, case, &arn).await;
        assert_eq!(
            (
                read.resource_arn.clone(),
                read.policy.clone(),
                read.revision_id.clone()
            ),
            (
                arn.clone(),
                stored_form(&document),
                written.revision_id.clone()
            ),
            "case {case:?}: GetResourcePolicy must report the document PutResourcePolicy stored"
        );

        // "A write that changes the policy generates a new one": each document of the
        // table differs from every earlier one, so its revision differs from all of them.
        assert!(
            !seen_revisions.contains(&written.revision_id),
            "case {case:?}: a changed document must generate a new revision, got {:?} which was \
             already seen in {seen_revisions:?}",
            written.revision_id
        );

        // "A write of an identical policy keeps the current one" — whether or not the
        // write names the revision it last read.
        for (form, expected) in [
            ("unconditional", None),
            ("conditional on the current revision", Some(written.revision_id.clone())),
        ] {
            let rewritten =
                put_policy(&wire, case, &arn, &document, expected.as_deref()).await;
            assert_eq!(
                rewritten.revision_id, written.revision_id,
                "case {case:?} ({form}): an identical document must keep the current revision \
                 {:?}, got {:?}",
                written.revision_id, rewritten.revision_id
            );
        }

        seen_revisions.push(written.revision_id);
    }

    // The delete at the current revision removes the policy, so the read that follows
    // cannot find it and a later write attaches a policy afresh.
    let (last_case, last_document) = policy_documents()
        .pop()
        .expect("the table has rows");
    let current = get_policy(&wire, last_case, &arn).await.revision_id;
    delete_policy(&wire, last_case, &arn, Some(&current)).await;
    let (status, code, message) = wire
        .refused(
            last_case,
            "GetResourcePolicy",
            GET_RESOURCE_POLICY_INPUT_SCHEMA,
            &GetResourcePolicyInput {
                resource_arn: arn.clone(),
            },
        )
        .await;
    let expected = format!("No resource policy is attached to {arn}");
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, "ResourceNotFoundException", expected.as_str()),
        "case {last_case:?}: a removed policy must be unreadable, got \
         ({status}, {code:?}, {message:?})"
    );
    let reattached = put_policy(&wire, last_case, &arn, &last_document, None).await;
    assert_eq!(
        get_policy(&wire, last_case, &arn).await.revision_id,
        reattached.revision_id,
        "case {last_case:?}: a policy attached after a delete must be readable at its own \
         revision"
    );
}

#[tokio::test]
async fn a_write_naming_a_revision_that_is_not_the_stored_one_is_refused() {
    let wire = Wire::new();
    let documents = policy_documents();
    let (_, first) = documents.first().expect("the table has rows").clone();
    let (_, second) = documents.get(1).expect("the table has rows").clone();

    // A context whose policy has moved past the revision the caller last read.
    let moved_on = agent_context(&wire, "a context whose policy changed", "moved-on").await;
    let stale = put_policy(&wire, "the first write", &moved_on.arn, &first, None)
        .await
        .revision_id;
    let current = put_policy(&wire, "the second write", &moved_on.arn, &second, None)
        .await
        .revision_id;
    assert_ne!(
        current, stale,
        "case \"the second write\": a changed document must generate a new revision, got {current:?} \
         for both writes"
    );

    // A context that carries no policy at all, so no revision can match.
    let bare = agent_context(&wire, "a context with no policy", "bare-host").await;

    let rows: &[(&str, &str, &str)] = &[
        (
            "a revision the policy has moved past",
            moved_on.arn.as_str(),
            stale.as_str(),
        ),
        (
            "a revision no policy ever had",
            moved_on.arn.as_str(),
            FOREIGN_REVISION,
        ),
        (
            "a revision named while nothing is attached",
            bare.arn.as_str(),
            FOREIGN_REVISION,
        ),
    ];

    for (case, resource_arn, expected_revision_id) in rows {
        let expected_message = format!(
            "The resource policy of {resource_arn} does not have the expected revisionId \
             {expected_revision_id}."
        );
        // Both conditional writes carry the member and the same rule, so each row is
        // driven through both of them.
        for operation in ["PutResourcePolicy", "DeleteResourcePolicy"] {
            let (status, members) = match operation {
                "PutResourcePolicy" => {
                    wire.refused_members(
                        case,
                        operation,
                        PUT_RESOURCE_POLICY_INPUT_SCHEMA,
                        &PutResourcePolicyInput {
                            resource_arn: resource_arn.to_string(),
                            policy: second.clone(),
                            expected_revision_id: Some(expected_revision_id.to_string()),
                        },
                    )
                    .await
                }
                _ => {
                    wire.refused_members(
                        case,
                        operation,
                        DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
                        &DeleteResourcePolicyInput {
                            resource_arn: resource_arn.to_string(),
                            expected_revision_id: Some(expected_revision_id.to_string()),
                        },
                    )
                    .await
                }
            };
            assert_eq!(
                (
                    status,
                    members.get("__type").map(|value| value.rsplit('#').next().unwrap_or_default().to_string()),
                    members.get("message").cloned(),
                    members.get("resourceId").cloned(),
                    members.get("resourceType").cloned(),
                ),
                (
                    409,
                    Some("ConflictException".to_string()),
                    Some(expected_message.clone()),
                    Some(resource_arn.to_string()),
                    Some("resource-policy".to_string()),
                ),
                "case {case:?}: expected {operation} to answer the modelled 409 stating \
                 {expected_message:?}, got ({status}, {members:?})"
            );
        }
    }

    // The refusals changed nothing: the stored policy is still the one the second write
    // left, and the agent context that had none still has none.
    let read = get_policy(&wire, "after the refusals", &moved_on.arn).await;
    assert_eq!(
        (read.policy, read.revision_id),
        (stored_form(&second), current.clone()),
        "case \"after the refusals\": a refused write must leave the stored policy untouched"
    );
    let (status, code, _) = wire
        .refused(
            "after the refusals",
            "GetResourcePolicy",
            GET_RESOURCE_POLICY_INPUT_SCHEMA,
            &GetResourcePolicyInput {
                resource_arn: bare.arn.clone(),
            },
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"after the refusals\": a refused write must attach no policy"
    );
}

#[tokio::test]
async fn a_resource_policy_this_account_does_not_hold_is_not_found() {
    let wire = Wire::new();
    let held = agent_context(&wire, "a context with no policy", "unpolicied").await;
    let absent = expected_agent_context_arn(ABSENT_AGENT_CONTEXT);
    let document = policy_documents()
        .first()
        .expect("the table has rows")
        .1
        .clone();

    // The rows differ along WHICH resource the request cannot resolve — the agent
    // context, or the policy on an agent context this account does hold — and along the
    // operation that resolves it.
    let rows: &[(&str, &str, &str, String)] = &[
        (
            "an unknown agent context, read",
            "GetResourcePolicy",
            absent.as_str(),
            format!("Agent context not found: {absent}"),
        ),
        (
            "an unknown agent context, written",
            "PutResourcePolicy",
            absent.as_str(),
            format!("Agent context not found: {absent}"),
        ),
        (
            "an unknown agent context, deleted",
            "DeleteResourcePolicy",
            absent.as_str(),
            format!("Agent context not found: {absent}"),
        ),
        (
            "an agent context carrying no policy",
            "GetResourcePolicy",
            held.arn.as_str(),
            format!("No resource policy is attached to {}", held.arn),
        ),
        (
            "a delete of a policy that is not attached",
            "DeleteResourcePolicy",
            held.arn.as_str(),
            format!("No resource policy is attached to {}", held.arn),
        ),
    ];

    for (case, operation, resource_arn, expected) in rows {
        let (status, code, message) = match *operation {
            "GetResourcePolicy" => {
                wire.refused(
                    case,
                    operation,
                    GET_RESOURCE_POLICY_INPUT_SCHEMA,
                    &GetResourcePolicyInput {
                        resource_arn: resource_arn.to_string(),
                    },
                )
                .await
            }
            "DeleteResourcePolicy" => {
                wire.refused(
                    case,
                    operation,
                    DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
                    &DeleteResourcePolicyInput {
                        resource_arn: resource_arn.to_string(),
                        expected_revision_id: None,
                    },
                )
                .await
            }
            _ => {
                wire.refused(
                    case,
                    operation,
                    PUT_RESOURCE_POLICY_INPUT_SCHEMA,
                    &PutResourcePolicyInput {
                        resource_arn: resource_arn.to_string(),
                        policy: document.clone(),
                        expected_revision_id: None,
                    },
                )
                .await
            }
        };
        let expected = expected.as_str();
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected),
            "case {case:?}: expected the modelled 404 stating {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }
}
