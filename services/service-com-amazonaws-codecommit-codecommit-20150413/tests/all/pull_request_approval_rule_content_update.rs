// SPDX-License-Identifier: CC0-1.0

//! Replacing the content of an approval rule created ON a pull request, over the
//! wire: `UpdatePullRequestApprovalRuleContent` read back through `GetPullRequest`.
//!
//! The rule under test: the operation "updates the structure of an approval rule
//! created specifically for a pull request", so a rule the pull request owns takes the
//! replacement document — the answer and every later read report that document and the
//! digest of it, while the rule's id, name and creation date are untouched — and a
//! rule an approval rule template originated is refused with
//! `CannotModifyApprovalRuleFromTemplateException` and keeps the content the template
//! gave it. A content signature the request carries is a precondition on the content
//! being replaced, and a value that is not the stored content's signature is refused with
//! ONE fixed sentence for the whole class — the error shape's own documentation sentence
//! and the read that reports this rule's signature, disclosing no hash at all.
//!
//! The tables span what that rule generalises over: the shape and size of the
//! replacement document (the 1- and 3000-character bounds of `ApprovalRuleContent`,
//! `smithy_query(query="shape",shape="ApprovalRuleContent")` giving `len 1..3000`), the
//! formatting it was submitted in, whether the request states a precondition and in
//! which hex case, the rule's origin, and the state of the pull request itself.

use serde_json::{json, Value};
use sha2::Digest;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codecommit_codecommit_20150413::state::ComAmazonawsCodecommitCodecommit20150413State as CodeCommitState;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator_with_engine, ok, string_at};
use crate::wire::{caller_arn, DEFAULT_ACCESS_KEY_ID};

/// The status every error asserted here models (`errorKind: client`, `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The schema version of an approval rule document and the only statement type its
/// schema defines, as the CodeCommit User Guide documents them.
const DOCUMENT_VERSION: &str = "2018-11-08";
const STATEMENT_TYPE: &str = "Approvers";

/// A `PullRequestStatusEnum` value other than `OPEN`
/// (`smithy_query(query="shape",shape="PullRequestStatusEnum")`).
const STATUS_CLOSED: &str = "CLOSED";

const REPOSITORY: &str = "updated-rules";
const TEMPLATE: &str = "repository-wide-review";
const OWN_RULE: &str = "own-review";

/// An approval rule document, as compact JSON text.
fn document(approvals: u32, pool: &[&str]) -> String {
    let mut statement = json!({
        "Type": STATEMENT_TYPE,
        "NumberOfApprovalsNeeded": approvals,
    });
    if !pool.is_empty() {
        statement["ApprovalPoolMembers"] = json!(pool);
    }
    serde_json::to_string(&json!({
        "Version": DOCUMENT_VERSION,
        "Statements": [statement],
    }))
    .expect("a JSON document")
}

/// A document padded with one pool member to exactly `total` characters, for the upper
/// end of the modelled `ApprovalRuleContent` bound of 1..3000.
fn padded_document(total: usize) -> String {
    let prefix = format!(
        "{{\"Version\":\"{DOCUMENT_VERSION}\",\"Statements\":[{{\"Type\":\"{STATEMENT_TYPE}\",\
         \"NumberOfApprovalsNeeded\":1,\"ApprovalPoolMembers\":[\""
    );
    let suffix = "\"]}]}";
    let pad = total - prefix.len() - suffix.len();
    format!("{prefix}{}{suffix}", "p".repeat(pad))
}

/// The digest `ruleContentSha256` reports — computed here independently of the
/// service, so it is checked against the rule rather than against itself.
fn content_sha256(content: &str) -> String {
    hex::encode(sha2::Sha256::digest(content.as_bytes()))
}

/// An emulator holding one repository with two diverged branches, one open pull
/// request carrying a rule from the associated template and one rule of its own, plus
/// the engine so a test can move the stored pull request out of `OPEN`.
struct Fixture {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    pull_request_id: String,
}

/// Build it, with `own` as the content of the pull request's own rule.
async fn fixture(own: &str) -> Fixture {
    let (router, engine) = emulator_with_engine();
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "approvalRuleTemplateContent": document(1, &[]),
        }),
    )
    .await;
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    ok(
        &router,
        "AssociateApprovalRuleTemplateWithRepository",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "repositoryName": REPOSITORY,
        }),
    )
    .await;
    let destination = ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"alpha\n"),
            "commitMessage": "the destination version",
        }),
    )
    .await;
    let main_commit = string_at(&destination, "/commitId");
    ok(
        &router,
        "CreateBranch",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "feature",
            "commitId": main_commit,
        }),
    )
    .await;
    ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": "feature",
            "filePath": "README.md",
            "fileContent": base64(b"alpha\nbeta\n"),
            "parentCommitId": main_commit,
            "commitMessage": "the source version",
        }),
    )
    .await;
    let created = ok(
        &router,
        "CreatePullRequest",
        &json!({
            "title": "a change to review",
            "targets": [{
                "repositoryName": REPOSITORY,
                "sourceReference": "feature",
                "destinationReference": "main",
            }],
            "clientRequestToken": "update-token",
        }),
    )
    .await;
    let pull_request_id = string_at(&created, "/pullRequest/pullRequestId");
    ok(
        &router,
        "CreatePullRequestApprovalRule",
        &json!({
            "pullRequestId": pull_request_id,
            "approvalRuleName": OWN_RULE,
            "approvalRuleContent": own,
        }),
    )
    .await;
    Fixture {
        router,
        engine,
        pull_request_id,
    }
}

impl Fixture {
    /// The rule `GetPullRequest` reports under this name.
    async fn reported_rule(&self, name: &str) -> Value {
        let read = ok(
            &self.router,
            "GetPullRequest",
            &json!({ "pullRequestId": self.pull_request_id }),
        )
        .await;
        read.pointer("/pullRequest/approvalRules")
            .and_then(Value::as_array)
            .and_then(|rules| {
                rules
                    .iter()
                    .find(|rule| {
                        rule.get("approvalRuleName").and_then(Value::as_str) == Some(name)
                    })
                    .cloned()
            })
            .unwrap_or_else(|| panic!("the pull request reports no rule named {name:?}"))
    }

    /// An update request for this pull request's own rule.
    fn update_body(&self, name: &str, content: &str) -> Value {
        json!({
            "pullRequestId": self.pull_request_id,
            "approvalRuleName": name,
            "newRuleContent": content,
        })
    }

    /// Move the stored pull request out of `OPEN`, as a close would.
    fn close_pull_request(&self) {
        let state = self.engine.state::<CodeCommitState>();
        let mut store = state.lock();
        let id: u64 = self
            .pull_request_id
            .parse()
            .expect("the id the service minted");
        store
            .pull_request_mut(id)
            .expect("the pull request opened above")
            .status = STATUS_CLOSED.to_string();
    }
}

/// One row of the replacement table: what the request sends, and the canonical form
/// the service stores and reports for it.
struct Replacement {
    label: &'static str,
    sent: String,
    canonical: String,
}

fn replacements() -> Vec<Replacement> {
    let two = document(2, &["arn:aws:iam::000000000000:user/release-approver"]);
    let many = document(
        9,
        &[
            "arn:aws:iam::000000000000:user/one",
            "arn:aws:sts::000000000000:assumed-role/Release/*",
        ],
    );
    let maximum = padded_document(3000);
    vec![
        Replacement {
            label: "more approvals and a pool of one",
            sent: two.clone(),
            canonical: two,
        },
        Replacement {
            label: "a pooled multi-approval document, sent pretty-printed",
            sent: serde_json::to_string_pretty(
                &serde_json::from_str::<Value>(&many).expect("a JSON document"),
            )
            .expect("pretty JSON"),
            canonical: many,
        },
        Replacement {
            label: "the 3000-character maximum",
            sent: maximum.clone(),
            canonical: maximum,
        },
    ]
}

#[tokio::test]
async fn a_rule_the_pull_request_owns_takes_the_replacement_content() {
    for replacement in replacements() {
        let label = replacement.label;
        // Rows differ along whether the request states the precondition, and in which
        // hex case it states it.
        for precondition in ["none", "as reported", "in upper case"] {
            let original = document(1, &[]);
            let fixture = fixture(&original).await;
            let before = fixture.reported_rule(OWN_RULE).await;

            let mut body = fixture.update_body(OWN_RULE, &replacement.sent);
            let digest = content_sha256(&original);
            match precondition {
                "as reported" => body["existingRuleContentSha256"] = json!(digest),
                "in upper case" => {
                    body["existingRuleContentSha256"] = json!(digest.to_uppercase())
                }
                _ => {}
            }
            let case = format!("{label} / precondition {precondition}");
            let updated = ok(
                &fixture.router,
                "UpdatePullRequestApprovalRuleContent",
                &body,
            )
            .await;

            assert_eq!(
                string_at(&updated, "/approvalRule/approvalRuleContent"),
                replacement.canonical,
                "case {case:?}: the answer must report the canonical document it stored"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/ruleContentSha256"),
                content_sha256(&replacement.canonical),
                "case {case:?}: ruleContentSha256 must be the digest of the stored content"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/approvalRuleId"),
                string_at(&before, "/approvalRuleId"),
                "case {case:?}: the rule keeps the id it was created with"
            );
            assert_eq!(
                updated.pointer("/approvalRule/creationDate"),
                before.get("creationDate"),
                "case {case:?}: the rule keeps the creation date it was created with"
            );
            assert_eq!(
                string_at(&updated, "/approvalRule/lastModifiedUser"),
                caller_arn(DEFAULT_ACCESS_KEY_ID),
                "case {case:?}: the change is attributed to the caller that made it"
            );
            assert_eq!(
                updated.pointer("/approvalRule/originApprovalRuleTemplate"),
                None,
                "case {case:?}: a rule the pull request owns has no origin template, \
                 got {updated}"
            );

            // The round trip: the reader answers exactly the rule the update stored.
            let reported = fixture.reported_rule(OWN_RULE).await;
            assert_eq!(
                reported,
                updated
                    .pointer("/approvalRule")
                    .cloned()
                    .expect("the updated rule"),
                "case {case:?}: the reader must answer exactly what the update returned"
            );
            // And the template-originated rule beside it is untouched.
            let template_rule = fixture.reported_rule(TEMPLATE).await;
            assert_eq!(
                template_rule
                    .get("approvalRuleContent")
                    .and_then(Value::as_str),
                Some(document(1, &[]).as_str()),
                "case {case:?}: the template-originated rule must keep its content"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_an_approval_rule_template_originated_is_refused_and_keeps_its_content() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(TEMPLATE).await;

    // Rows differ along whether the refused request states a precondition — the origin
    // of the rule decides the answer either way.
    for precondition in [None, Some(content_sha256(&document(1, &[])))] {
        let mut body = fixture.update_body(TEMPLATE, &document(5, &[]));
        if let Some(digest) = &precondition {
            body["existingRuleContentSha256"] = json!(digest);
        }
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "CannotModifyApprovalRuleFromTemplateException",
            "case precondition {precondition:?}: expected \
             CannotModifyApprovalRuleFromTemplateException, got {code:?}"
        );
        // One sentence for the whole class: the refusal names neither the rule, the
        // template it came from, nor the pull request.
        assert_eq!(
            message,
            "The approval rule cannot be modified for the pull request because it was created \
             by an approval rule template and automatically applied to the pull request.",
            "case precondition {precondition:?}: unexpected refusal text {message:?}"
        );
        assert_eq!(
            fixture.reported_rule(TEMPLATE).await,
            before,
            "case precondition {precondition:?}: the refused update must leave the rule as \
             it was"
        );
    }
}

/// One row of the refusal table: the body to send and the code it must answer with.
struct Refusal {
    label: &'static str,
    body: Value,
    code: &'static str,
}

#[tokio::test]
async fn a_request_naming_no_rule_the_pull_request_can_change_is_refused() {
    let original = document(1, &[]);
    let fixture = fixture(&original).await;
    let before = fixture.reported_rule(OWN_RULE).await;
    let valid = document(4, &[]);

    // Rows differ along which member names nothing this change can be made against:
    // the pull request id's form, a rule name naming no rule, a stated precondition
    // that is not the stored content's signature, and a document that is not an
    // approval rule document.
    let refusals = vec![
        Refusal {
            label: "an empty pull request id",
            body: json!({
                "pullRequestId": "",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "InvalidPullRequestIdException",
        },
        Refusal {
            label: "a pull request id that is not a decimal integer",
            body: json!({
                "pullRequestId": "not-an-id",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "InvalidPullRequestIdException",
        },
        Refusal {
            label: "a well-formed id nothing was minted for",
            body: json!({
                "pullRequestId": "99999",
                "approvalRuleName": OWN_RULE,
                "newRuleContent": valid,
            }),
            code: "PullRequestDoesNotExistException",
        },
        Refusal {
            label: "a rule name of nothing but space",
            body: fixture.update_body("   ", &valid),
            code: "ApprovalRuleNameRequiredException",
        },
        Refusal {
            label: "a name the pull request holds no rule under",
            body: fixture.update_body("never-created", &valid),
            code: "ApprovalRuleDoesNotExistException",
        },
        Refusal {
            label: "a precondition that is the digest of another document",
            body: {
                let mut body = fixture.update_body(OWN_RULE, &valid);
                body["existingRuleContentSha256"] = json!(content_sha256(&document(7, &[])));
                body
            },
            code: "InvalidRuleContentSha256Exception",
        },
        Refusal {
            label: "a precondition that is no digest at all",
            body: {
                let mut body = fixture.update_body(OWN_RULE, &valid);
                body["existingRuleContentSha256"] = json!("not-a-signature");
                body
            },
            code: "InvalidRuleContentSha256Exception",
        },
        Refusal {
            label: "a replacement of nothing but space",
            body: fixture.update_body(OWN_RULE, "   "),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement that is not JSON at all",
            body: fixture.update_body(OWN_RULE, "two approvals please"),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement asking for no approvals",
            body: fixture.update_body(OWN_RULE, &document(0, &[])),
            code: "InvalidApprovalRuleContentException",
        },
        Refusal {
            label: "a replacement document with no statements",
            body: fixture.update_body(
                OWN_RULE,
                &json!({ "Version": DOCUMENT_VERSION, "Statements": [] }).to_string(),
            ),
            code: "InvalidApprovalRuleContentException",
        },
    ];

    for refusal in refusals {
        let label = refusal.label;
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &refusal.body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, refusal.code,
            "case {label:?}: expected {}, got {code:?}",
            refusal.code
        );
        assert!(
            !message.is_empty(),
            "case {label:?}: the refusal must carry a message"
        );
        assert_eq!(
            fixture.reported_rule(OWN_RULE).await,
            before,
            "case {label:?}: a refused update must leave the rule as it was"
        );
    }
}

/// The sentence this operation refuses a failed content-signature precondition with,
/// written here independently of the service: the error shape's own documentation
/// sentence (`smithy_query(query="doc",shape="InvalidRuleContentSha256Exception")` gives
/// "The SHA-256 hash signature for the rule content is not valid.") followed by the read
/// that reports a pull request's approval rule signature, the one
/// `existingRuleContentSha256` documents. It is ALL fixed text: no digest, no rule name
/// and no pull request id.
const PRECONDITION_SENTENCE: &str = "The SHA-256 hash signature for the rule content is \
                                     not valid. You can retrieve the signature for this \
                                     rule by using GetPullRequest.";

/// The documents a row's rule is created with, spanning the shape and size of an approval
/// rule document: the minimum one, a pool of several ARNs, and one at the modelled
/// 3000-character maximum. Each gives the comparison a DIFFERENT stored signature.
fn stored_documents() -> Vec<(&'static str, String)> {
    vec![
        ("one approval, no pool", document(1, &[])),
        (
            "several approvals and a pool",
            document(
                5,
                &[
                    "arn:aws:iam::000000000000:user/one",
                    "arn:aws:sts::000000000000:assumed-role/Release/*",
                ],
            ),
        ),
        ("the 3000-character maximum", padded_document(3000)),
    ]
}

/// The ways a supplied signature can fail to be the stored content's, given what is
/// stored and what would replace it. `RuleContentSha256` carries no constraint at all
/// (`smithy_query(query="shape",shape="RuleContentSha256")`), so a value of any form
/// reaches the comparison.
fn failing_signatures(stored: &str, replacement: &str) -> Vec<(&'static str, String)> {
    let digest = content_sha256(stored);
    vec![
        (
            "the digest of another document",
            content_sha256(&document(9, &["arn:aws:iam::000000000000:user/other"])),
        ),
        ("the digest of the replacement", content_sha256(replacement)),
        ("a well-formed digest of nothing stored", "0".repeat(64)),
        ("one hex character short", digest[..63].to_string()),
        ("one hex character too long", format!("{digest}a")),
        ("the right length but not hex", "z".repeat(64)),
        ("prose", "not-a-signature".to_string()),
        ("an empty value", String::new()),
        (
            "a stale digest in upper case",
            content_sha256(&document(3, &[])).to_uppercase(),
        ),
    ]
}

#[tokio::test]
async fn the_precondition_refusal_states_the_class_s_fixed_sentence() {
    let fixture = fixture(&document(1, &[])).await;
    let replacement = document(2, &["arn:aws:iam::000000000000:user/reviewer"]);

    // Rows differ along what is STORED — the shape and size of the guarded document, so
    // the comparison holds a different signature each time — and along the FORM of the
    // failing signature: the digest of another document, the digest of the replacement, a
    // well-formed digest of nothing stored, one hex character short and one too long, a
    // string of the right length that is not hex, prose, an empty value, and a stale
    // digest in the other hex case. Every one of them fails the same comparison, so every
    // one carries the same fixed sentence, which discloses no hash whatever was sent.
    for (document_index, (document_case, stored)) in stored_documents().into_iter().enumerate() {
        let name = format!("guarded-{document_index}");
        ok(
            &fixture.router,
            "CreatePullRequestApprovalRule",
            &json!({
                "pullRequestId": fixture.pull_request_id,
                "approvalRuleName": name,
                "approvalRuleContent": stored,
            }),
        )
        .await;
        let stored_digest = content_sha256(&stored);

        for (signature_case, supplied) in failing_signatures(&stored, &replacement) {
            let case = format!("{document_case} / {signature_case}");
            let mut body = fixture.update_body(&name, &replacement);
            body["existingRuleContentSha256"] = json!(supplied);
            let (code, message) = error_with_message(
                &fixture.router,
                "UpdatePullRequestApprovalRuleContent",
                &body,
                CLIENT_ERROR_STATUS,
            )
            .await;
            assert_eq!(
                code, "InvalidRuleContentSha256Exception",
                "case {case:?}: expected InvalidRuleContentSha256Exception, got {code:?}"
            );
            assert_eq!(
                message, PRECONDITION_SENTENCE,
                "case {case:?}: expected the class's fixed sentence, got {message:?}"
            );
            // The sentence has NO variable part: neither the signature the store holds,
            // nor the one the caller sent, nor the resources the request addressed.
            assert!(
                !message.contains(&stored_digest),
                "case {case:?}: the refusal must not disclose the stored signature, got \
                 {message:?}"
            );
            if !supplied.is_empty() {
                assert!(
                    !message.contains(supplied.as_str()),
                    "case {case:?}: the refusal must not echo the supplied signature, got \
                     {message:?}"
                );
            }
            assert!(
                !message.contains(&name) && !message.contains(&fixture.pull_request_id),
                "case {case:?}: the refusal names neither the rule nor the pull request, got \
                 {message:?}"
            );

            // And the refused update wrote nothing.
            let rule = fixture.reported_rule(&name).await;
            assert_eq!(
                rule.get("approvalRuleContent").and_then(Value::as_str),
                Some(stored.as_str()),
                "case {case:?}: a refused update must leave the stored content"
            );
        }
    }
}

#[tokio::test]
async fn a_digest_from_an_earlier_revision_is_refused_with_the_class_s_fixed_sentence() {
    let fixture = fixture(&document(1, &[])).await;
    // Any valid replacement: the refusals below never reach the content, because the
    // precondition is decided before it is stored.
    let attempted = document(4, &[]);

    // The rule is walked through a chain of revisions, each applied with the signature of
    // the content it replaces. Every digest the chain leaves behind WAS the stored
    // content's signature and is no longer, so it fails the same comparison as a digest
    // that was never stored — rows differing along how many revisions ago the caller's
    // digest was current.
    let mut stored = document(1, &[]);
    let mut superseded: Vec<String> = Vec::new();
    for (step, replacement) in [
        document(7, &["arn:aws:iam::000000000000:user/first-revision"]),
        document(8, &["arn:aws:iam::000000000000:user/second-revision"]),
    ]
    .into_iter()
    .enumerate()
    {
        let current = content_sha256(&stored);
        let mut body = fixture.update_body(OWN_RULE, &replacement);
        body["existingRuleContentSha256"] = json!(current);
        ok(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &body,
        )
        .await;
        superseded.push(current);
        stored = replacement;
        let stored_digest = content_sha256(&stored);

        for (older, supplied) in superseded.iter().enumerate() {
            let behind = superseded.len() - older;
            let case = format!("revision {step} / {behind} revision(s) behind");
            let mut body = fixture.update_body(OWN_RULE, &attempted);
            body["existingRuleContentSha256"] = json!(supplied);
            let (code, message) = error_with_message(
                &fixture.router,
                "UpdatePullRequestApprovalRuleContent",
                &body,
                CLIENT_ERROR_STATUS,
            )
            .await;
            assert_eq!(
                code, "InvalidRuleContentSha256Exception",
                "case {case:?}: expected InvalidRuleContentSha256Exception, got {code:?}"
            );
            assert_eq!(
                message, PRECONDITION_SENTENCE,
                "case {case:?}: expected the class's fixed sentence, got {message:?}"
            );
            assert!(
                !message.contains(&stored_digest) && !message.contains(supplied.as_str()),
                "case {case:?}: the refusal discloses no hash at all, got {message:?}"
            );
        }

        // The chain is where the applied update left it, and the read the sentence names
        // reports the signature a retry would carry.
        let rule = fixture.reported_rule(OWN_RULE).await;
        assert_eq!(
            rule.get("approvalRuleContent").and_then(Value::as_str),
            Some(stored.as_str()),
            "revision {step}: the stored content must be the revision applied, got {rule}"
        );
        assert_eq!(
            rule.get("ruleContentSha256").and_then(Value::as_str),
            Some(stored_digest.as_str()),
            "revision {step}: GetPullRequest must report the digest of the stored content, \
             got {rule}"
        );
    }
}

#[tokio::test]
async fn a_name_the_pull_request_holds_no_rule_under_is_refused_naming_that_name() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(OWN_RULE).await;

    // A rule this pull request holds, deleted, so one row names a rule that existed
    // and no longer does.
    let deleted = "deleted-rule";
    ok(
        &fixture.router,
        "CreatePullRequestApprovalRule",
        &json!({
            "pullRequestId": fixture.pull_request_id,
            "approvalRuleName": deleted,
            "approvalRuleContent": document(1, &[]),
        }),
    )
    .await;
    ok(
        &fixture.router,
        "DeletePullRequestApprovalRule",
        &json!({
            "pullRequestId": fixture.pull_request_id,
            "approvalRuleName": deleted,
        }),
    )
    .await;

    // Rows differ along WHY the pull request holds no rule under the name and along
    // the name itself: never created, created and deleted, and a name at the
    // 100-character maximum `ApprovalRuleName` allows.
    for name in [
        "never-created".to_string(),
        deleted.to_string(),
        "n".repeat(100),
    ] {
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &fixture.update_body(&name, &document(2, &[])),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "ApprovalRuleDoesNotExistException",
            "case {name:?}: expected ApprovalRuleDoesNotExistException, got {code} saying \
             {message:?}"
        );
        assert_eq!(
            message,
            format!(
                "No approval rule exists with the following name: {name}. Verify that you have \
                 provided the correct name, and that you have provided the ID of the pull request \
                 where this rule has been applied."
            ),
            "case {name:?}: expected the sentence that cause is worded with, got {message:?}"
        );
    }

    assert_eq!(
        fixture.reported_rule(OWN_RULE).await,
        before,
        "a refused update must leave the rule the pull request does hold as it was"
    );
}

#[tokio::test]
async fn the_absent_rule_refusal_carries_the_requested_name_exactly_as_sent() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(OWN_RULE).await;

    // Rows differ along the FORM of the name the request carries, which `ApprovalRuleName`
    // constrains only by length 1..100 and by no pattern at all
    // (`smithy_query(query="shape",shape="ApprovalRuleName")` gives `len 1..100`): the
    // one-character minimum, a name the held rule's name is a prefix of, that name in
    // another letter case, that name with a trailing space, a name of non-ASCII
    // characters, and a name of punctuation a formatter might quote or escape. None of
    // them addresses a rule the pull request holds, so each is refused the same way, and
    // the only variable part of the sentence is the name the request sent — verbatim,
    // neither trimmed, case-folded nor escaped.
    for name in [
        "a".to_string(),
        format!("{OWN_RULE}-2"),
        OWN_RULE.to_uppercase(),
        format!("{OWN_RULE} "),
        "révision-obligatoire-☑".to_string(),
        "rule \"quoted\" {braced} 100%".to_string(),
    ] {
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &fixture.update_body(&name, &document(2, &[])),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "ApprovalRuleDoesNotExistException",
            "case {name:?}: expected ApprovalRuleDoesNotExistException, got {code} saying \
             {message:?}"
        );
        assert_eq!(
            message,
            format!(
                "No approval rule exists with the following name: {name}. Verify that you have \
                 provided the correct name, and that you have provided the ID of the pull request \
                 where this rule has been applied."
            ),
            "case {name:?}: expected the sentence that cause is worded with, carrying the name \
             the request sent, got {message:?}"
        );
    }

    assert_eq!(
        fixture.reported_rule(OWN_RULE).await,
        before,
        "a refused update must leave the rule the pull request does hold as it was"
    );
}

#[tokio::test]
async fn a_pull_request_that_is_no_longer_open_takes_no_change_to_its_rules() {
    let fixture = fixture(&document(1, &[])).await;
    let before = fixture.reported_rule(OWN_RULE).await;
    fixture.close_pull_request();

    // Rows differ along which rule the refused request names: the pull request's own
    // and the template-originated one.
    for name in [OWN_RULE, TEMPLATE] {
        let (code, message) = error_with_message(
            &fixture.router,
            "UpdatePullRequestApprovalRuleContent",
            &fixture.update_body(name, &document(2, &[])),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "PullRequestAlreadyClosedException",
            "case {name:?}: expected PullRequestAlreadyClosedException, got {code:?}"
        );
        assert_eq!(
            message, "The pull request status cannot be updated because it is already closed.",
            "case {name:?}: unexpected refusal text {message:?}"
        );
    }
    assert_eq!(
        fixture.reported_rule(OWN_RULE).await,
        before,
        "a closed pull request's rule must be exactly what it was"
    );
}
