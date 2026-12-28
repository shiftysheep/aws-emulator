// SPDX-License-Identifier: CC0-1.0

//! What `GetResourcePolicy` reports, and what it leaves behind.
//!
//! The rule, from the operation's doc ("Returns the resource-based policy attached to an
//! agent context, with its revision ID") and `resourceArn` ("ARN of the agent context"):
//! the read reports the document and revision attached to the ONE agent context its ARN
//! names, and reporting is all it does — a read attaches, replaces or removes nothing, so
//! however often it is repeated every later caller sees the same stored policy, an agent
//! context carrying none still carries none, and a conditional write still matches the
//! revision the first read reported.
//!
//! The rows below differ along what the rule generalises over: which agent context the ARN
//! names, how many agent contexts hold a policy at once, which document each holds
//! (including two contexts holding the same document), whether a context holds one at all,
//! and how many times it is read — rather than restating one request.
//!
//! A stored document is reported in the FORM the service holds a policy in, so every
//! document asserted here goes through
//! [`crate::resource_policy_canonical_form::stored_form`]; that rendering is pinned byte
//! for byte in `resource_policy_canonical_form.rs`.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    DeleteResourcePolicyInput, DeleteResourcePolicyOutput, GetResourcePolicyInput,
    DELETE_RESOURCE_POLICY_INPUT_SCHEMA, GET_RESOURCE_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::Wire;
use crate::resource_policy_canonical_form::stored_form;
use crate::resource_policy_revisions::{agent_context, get_policy, put_policy};

/// How many times each row is read: more than once, so a read that changed the record it
/// reports would show up in the round that follows.
const ROUNDS: usize = 3;

/// One agent context the table holds, and the policy document attached to it — `None` for
/// a context that carries no policy at all.
struct Host {
    /// What names the case in an assertion message.
    case: &'static str,
    /// The agent context's `name`, which also keeps the rows apart in the store.
    name: &'static str,
    /// The document `PutResourcePolicy` attaches, or `None` to leave the context bare.
    document: Option<&'static str>,
}

/// A policy allowing one account to read an agent context.
const READ_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"context:GetAgentContext","Resource":"*"}]}"#;

/// A different document: two statements, written across lines and with its members in the
/// caller's own order.
const SHARED_POLICY: &str = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    \
                             {\"Effect\": \"Allow\", \"Principal\": \"*\", \"Action\": \
                             [\"context:SearchAgentContext\"]},\n    {\"Effect\": \"Deny\", \
                             \"Principal\": {\"AWS\": [\"arn:aws:iam::444455556666:root\"]}, \
                             \"Action\": \"context:DeleteAgentContext\"}\n  ]\n}";

/// The agent contexts the table spans. Two of them hold the SAME document, so a read that
/// answered from the document rather than from the record the ARN names would still have
/// to tell their revisions apart.
const HOSTS: &[Host] = &[
    Host {
        case: "a context holding a one-statement policy",
        name: "reports-its-own",
        document: Some(READ_POLICY),
    },
    Host {
        case: "a context holding a two-statement policy",
        name: "shares-a-document",
        document: Some(SHARED_POLICY),
    },
    Host {
        case: "another context holding that same document",
        name: "shares-it-too",
        document: Some(SHARED_POLICY),
    },
    Host {
        case: "a context holding no policy",
        name: "holds-none",
        document: None,
    },
];

/// What a read of an agent context carrying no policy must state.
fn no_policy_message(resource_arn: &str) -> String {
    format!("No resource policy is attached to {resource_arn}")
}

/// One `DeleteResourcePolicy` that must be served.
async fn delete_policy(
    wire: &Wire,
    case: &str,
    resource_arn: &str,
    expected_revision_id: &str,
) -> DeleteResourcePolicyOutput {
    wire.served(
        case,
        "DeleteResourcePolicy",
        DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
        &DeleteResourcePolicyInput {
            resource_arn: resource_arn.to_string(),
            expected_revision_id: Some(expected_revision_id.to_string()),
        },
        200,
    )
    .await
}

#[tokio::test]
async fn every_read_reports_the_named_context_s_policy_and_changes_nothing() {
    let wire = Wire::new();

    // Every row of the table stands in the SAME store at the same time, so a read that
    // reported another record would be caught by the row it belongs to.
    let mut hosts: Vec<(&Host, String, Option<String>)> = Vec::new();
    for host in HOSTS {
        let arn = agent_context(&wire, host.case, host.name).await.arn;
        let revision = match host.document {
            Some(document) => Some(put_policy(&wire, host.case, &arn, document, None).await.revision_id),
            None => None,
        };
        hosts.push((host, arn, revision));
    }

    // The same reads, repeated: each round must answer exactly what the first one did.
    for round in 1..=ROUNDS {
        for (host, arn, revision) in &hosts {
            let case = host.case;
            match (host.document, revision) {
                (Some(document), Some(revision)) => {
                    let read = get_policy(&wire, case, arn).await;
                    assert_eq!(
                        (
                            read.resource_arn.as_str(),
                            read.policy.as_str(),
                            read.revision_id.as_str()
                        ),
                        (arn.as_str(), stored_form(document).as_str(), revision.as_str()),
                        "case {case:?} (read {round} of {ROUNDS}): expected the read to report the \
                         policy stored on {arn:?} at revision {revision:?}, got ({:?}, {:?}, {:?})",
                        read.resource_arn,
                        read.policy,
                        read.revision_id
                    );
                }
                _ => {
                    let expected = no_policy_message(arn);
                    let (status, code, message) = wire
                        .refused(
                            case,
                            "GetResourcePolicy",
                            GET_RESOURCE_POLICY_INPUT_SCHEMA,
                            &GetResourcePolicyInput {
                                resource_arn: arn.clone(),
                            },
                        )
                        .await;
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (404, "ResourceNotFoundException", expected.as_str()),
                        "case {case:?} (read {round} of {ROUNDS}): expected the modelled 404 \
                         stating {expected:?}, got ({status}, {code:?}, {message:?})"
                    );
                }
            }
        }
    }

    // Two contexts holding one document hold it at revisions of their own, so neither
    // read answered from the document rather than from the record its ARN names.
    let shared: Vec<&String> = hosts
        .iter()
        .filter(|(host, _, _)| host.document == Some(SHARED_POLICY))
        .filter_map(|(_, _, revision)| revision.as_ref())
        .collect();
    assert_eq!(
        shared.len(),
        2,
        "the table must hold two contexts carrying one document, got {shared:?}"
    );
    assert_ne!(
        shared[0], shared[1],
        "case \"another context holding that same document\": each agent context holds its \
         policy at a revision of its own, got {:?} for both",
        shared[0]
    );

    // The reads moved no revision: a write naming the revision the FIRST read reported is
    // still the write that matches the stored one — and the delete that follows it leaves
    // the context bare, which is a change only a write may make.
    for (host, arn, revision) in &hosts {
        let (Some(document), Some(revision)) = (host.document, revision) else {
            continue;
        };
        let case = host.case;
        let rewritten = put_policy(&wire, case, arn, document, Some(revision)).await;
        assert_eq!(
            rewritten.revision_id, *revision,
            "case {case:?}: a write naming the revision the reads reported must still match the \
             stored revision {revision:?} and keep it, got {:?}",
            rewritten.revision_id
        );
        delete_policy(&wire, case, arn, revision).await;
        let expected = no_policy_message(arn);
        let (status, code, message) = wire
            .refused(
                case,
                "GetResourcePolicy",
                GET_RESOURCE_POLICY_INPUT_SCHEMA,
                &GetResourcePolicyInput {
                    resource_arn: arn.clone(),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: after the policy is deleted the read must state {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }

    // And the context the reads found bare is still attachable: nothing those reads did
    // stood in the way of a policy being written to it.
    let (bare_case, bare_arn) = hosts
        .iter()
        .find(|(host, _, _)| host.document.is_none())
        .map(|(host, arn, _)| (host.case, arn.clone()))
        .expect("the table holds a context with no policy");
    let attached = put_policy(&wire, bare_case, &bare_arn, READ_POLICY, None).await;
    let read = get_policy(&wire, bare_case, &bare_arn).await;
    assert_eq!(
        (read.policy.as_str(), read.revision_id.as_str()),
        (
            stored_form(READ_POLICY).as_str(),
            attached.revision_id.as_str()
        ),
        "case {bare_case:?}: a policy attached after the reads must be readable at its own \
         revision {:?}, got ({:?}, {:?})",
        attached.revision_id,
        read.policy,
        read.revision_id
    );
}
