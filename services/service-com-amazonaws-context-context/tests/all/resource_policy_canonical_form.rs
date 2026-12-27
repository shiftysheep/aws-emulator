// SPDX-License-Identifier: CC0-1.0

//! The FORM a resource-based policy is stored and reported in, whatever bytes the caller
//! submitted.
//!
//! The rule, from `ResourcePolicy` ("A resource-based policy, as an IAM policy JSON
//! document", `@mediaType("application/json")`): the member carries a policy DOCUMENT, so
//! what the service holds is the document the submitted text denotes, reported in the one
//! rendering a policy store writes an IAM policy in — the whitespace between the JSON
//! tokens dropped, and an element the policy language types as "String or Array of
//! strings" (a statement's `Action`/`NotAction` and `Resource`/`NotResource`, and the
//! lists inside `Principal`/`NotPrincipal`) written as the bare string when the caller
//! submitted a one-element array holding one string. Everything else is the caller's own
//! data and survives: the member order, the statement count, the one-element `Statement`
//! array, a list of two or more values, an empty list, and every byte inside a string
//! literal.
//!
//! The rendering is pinned here BYTE FOR BYTE: every row below writes out the text the
//! read must answer, rather than computing it the way the handler does. The rows differ
//! along what the rule generalises over — which element carries a one-element list, how
//! many values a list holds, how the submitted document is laid out, what order its
//! members are in, and what a string literal holds — rather than restating one request.

use crate::context_wire::Wire;
use crate::resource_policy_revisions::{agent_context, get_policy, put_policy};

/// One document as a caller SUBMITS it, and the text the service holds and reports for it.
struct Rendering {
    /// What names the case in an assertion message.
    case: &'static str,
    /// The bytes `PutResourcePolicy` is called with.
    submitted: &'static str,
    /// The text `GetResourcePolicy` must answer, written out character by character.
    stored: &'static str,
}

/// The documents the table spans, each a `ResourcePolicy` the shape admits (1 to 20480
/// characters of `^[\u0009\u000A\u000D\u0020-\u00FF]+$`).
const RENDERINGS: &[Rendering] = &[
    Rendering {
        case: "a one-element Action array in a pretty-printed document",
        submitted: r#"{"Version": "2012-10-17", "Statement": [{"Sid": "OwnAccountRead", "Effect": "Allow", "Principal": {"AWS": "arn:aws:iam::111122223333:root"}, "Action": ["context:SearchAgentContext"], "Resource": "*"}]}"#,
        stored: r#"{"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountRead","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"context:SearchAgentContext","Resource":"*"}]}"#,
    },
    Rendering {
        case: "an Action list of two values beside a one-element Resource list",
        submitted: "{\"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\"Effect\": \"Allow\", \"Principal\": {\"AWS\": \"arn:aws:iam::111122223333:root\"}, \"Action\": [\"context:GetAgentContext\", \"context:SearchAgentContext\"], \"Resource\": [\"*\"]}\n  ]\n}",
        stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":["context:GetAgentContext","context:SearchAgentContext"],"Resource":"*"}]}"#,
    },
    Rendering {
        case: "one-element principal, NotAction and NotResource lists",
        submitted: r#"{"Statement": [{"Effect": "Deny", "NotPrincipal": {"Service": ["context.amazonaws.com"], "Federated": ["cognito-identity.amazonaws.com"]}, "NotAction": ["context:DeleteAgentContext"], "NotResource": ["arn:aws:context:us-west-2:111122223333:agent-context/ac-1"]}]}"#,
        stored: r#"{"Statement":[{"Effect":"Deny","NotPrincipal":{"Service":"context.amazonaws.com","Federated":"cognito-identity.amazonaws.com"},"NotAction":"context:DeleteAgentContext","NotResource":"arn:aws:context:us-west-2:111122223333:agent-context/ac-1"}]}"#,
    },
    Rendering {
        case: "a document already in the stored form keeps its one-element Statement array",
        submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"context:GetAgentContext","Resource":"*"}]}"#,
        stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"context:GetAgentContext","Resource":"*"}]}"#,
    },
    Rendering {
        case: "an empty Action list and a Resource list of two values",
        submitted: r#"{"Statement": [ {"Effect": "Allow", "Action": [], "Resource": ["*", "arn:aws:context:us-west-2:111122223333:agent-context/ac-1"]} ]}"#,
        stored: r#"{"Statement":[{"Effect":"Allow","Action":[],"Resource":["*","arn:aws:context:us-west-2:111122223333:agent-context/ac-1"]}]}"#,
    },
    Rendering {
        case: "the caller's member order, and the whitespace inside its string literals",
        submitted: r#"{"Statement": [{"Resource": "*", "Action": ["context:GetAgentContext"], "Effect": "Allow", "Sid": "two  words\twith a tab"}], "Id": "policy  id", "Version": "2012-10-17"}"#,
        stored: r#"{"Statement":[{"Resource":"*","Action":"context:GetAgentContext","Effect":"Allow","Sid":"two  words\twith a tab"}],"Id":"policy  id","Version":"2012-10-17"}"#,
    },
    Rendering {
        case: "a document with no statement at all",
        submitted: "{ }",
        stored: "{}",
    },
];

/// The form the service holds one document in — the same rendering the handler stores a
/// policy in, for the suites that assert a policy ROUND TRIPS rather than asserting the
/// rendering itself, which [`RENDERINGS`] pins byte for byte.
pub(crate) fn stored_form(document: &str) -> String {
    ::service_common::iam_policy_rendering::rendered(document)
}

#[tokio::test]
async fn a_policy_is_reported_in_the_form_the_service_holds_it_in() {
    let wire = Wire::new();
    let created = agent_context(&wire, "a context to attach a policy to", "rendered-policy").await;
    let arn = created.arn.clone();

    for row in RENDERINGS {
        let case = row.case;
        let written = put_policy(&wire, case, &arn, row.submitted, None).await;
        let read = get_policy(&wire, case, &arn).await;
        assert_eq!(
            read.policy, row.stored,
            "case {case:?}: expected GetResourcePolicy to report {:?}, got {:?}",
            row.stored, read.policy
        );
        assert_eq!(
            read.revision_id, written.revision_id,
            "case {case:?}: expected the read to report the revision the write minted {:?}, got \
             {:?}",
            written.revision_id, read.revision_id
        );

        // The rendering is a FIXED POINT: a caller that writes back the document it read
        // stores the same text again, and so keeps the revision it last read.
        let rewritten = put_policy(&wire, case, &arn, row.stored, None).await;
        let reread = get_policy(&wire, case, &arn).await;
        assert_eq!(
            (reread.policy.as_str(), rewritten.revision_id.as_str()),
            (row.stored, written.revision_id.as_str()),
            "case {case:?}: writing back the reported document must change neither the stored \
             text nor its revision {:?}, got ({:?}, {:?})",
            written.revision_id,
            reread.policy,
            rewritten.revision_id
        );
    }
}

#[tokio::test]
async fn two_spellings_of_one_document_are_one_policy_at_one_revision() {
    let wire = Wire::new();
    let created = agent_context(&wire, "a context whose policy is rewritten", "respelled").await;
    let arn = created.arn.clone();

    // Each row is submitted FIRST in the stored form and then in the caller's own
    // spelling: the second write states the same document, so "a write of an identical
    // policy keeps the current one" holds across the two spellings.
    for row in RENDERINGS {
        let case = row.case;
        let first = put_policy(&wire, case, &arn, row.stored, None).await;
        let second = put_policy(&wire, case, &arn, row.submitted, None).await;
        assert_eq!(
            second.revision_id, first.revision_id,
            "case {case:?}: the same document in another spelling must keep the revision {:?}, \
             got {:?}",
            first.revision_id, second.revision_id
        );
        let read = get_policy(&wire, case, &arn).await;
        assert_eq!(
            read.policy, row.stored,
            "case {case:?}: expected the stored document to read {:?}, got {:?}",
            row.stored, read.policy
        );
    }
}
