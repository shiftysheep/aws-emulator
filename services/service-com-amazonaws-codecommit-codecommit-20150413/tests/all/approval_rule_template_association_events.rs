// SPDX-License-Identifier: CC0-1.0

//! What EventBridge is told when an approval rule template's ASSOCIATIONS change.
//!
//! THE RULE UNDER TEST: a call this service accepts that changes which repositories hold
//! an approval rule template is published onto the account's default event bus, under the
//! `detail-type` a template's changes are carried by, with `detail.event` naming what the
//! change did to the template and `detail.repositories` mapping each repository it reached
//! to its `repositoryId`, and the reached repositories' ARNs as `resources`. A call this
//! service REFUSES changes nothing, so it publishes nothing.
//!
//! The table spans what the rule generalises over: the association and the disassociation
//! of one repository, and a refused associate (a repository that does not exist), with the
//! rule's pattern written the way a consumer writes one — several `source` values at once
//! and a content-based `prefix` filter nested under `detail` — so a delivery depends on
//! the pattern matching, not on the rule matching everything.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codecommit_codecommit_20150413::state::approval_rule_template_events::{
    APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE,
    EVENT_APPROVAL_RULE_TEMPLATE_ASSOCIATED_WITH_REPOSITORY,
    EVENT_APPROVAL_RULE_TEMPLATE_DISASSOCIATED_FROM_REPOSITORY, EVENT_SOURCE,
};

use crate::approval_rule_templates::document;
use crate::pull_request_lifecycle_events::{
    emulator, events, given_repository, given_target, of_event, sqs, CALLER,
};
use crate::repository_lifecycle::string_at;
use crate::wire::{call_as, ok_as};

/// How long a case polls for a delivery before it gives up, and how long one
/// `ReceiveMessage` of that poll asks Amazon SQS to wait.
///
/// The deadline is generous on purpose: it bounds a POLL LOOP that ends as soon as the
/// envelopes are there, so a fast machine never waits for it. The per-call wait is the
/// long poll a consumer makes ("if a message is available, the call returns sooner than
/// `WaitTimeSeconds`"), which is the path a consumer of these events really uses.
const DELIVERY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);
const LONG_POLL_SECONDS: u32 = 5;

/// Every envelope the queue hands over to a LONG-POLLING consumer, until `wanted` of them
/// have arrived or the generous deadline passes.
async fn long_polled(router: &MultiServiceRouter, url: &str, wanted: usize) -> Vec<Value> {
    let deadline = std::time::Instant::now() + DELIVERY_DEADLINE;
    let mut collected: Vec<Value> = Vec::new();
    loop {
        let received = sqs(
            router,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "WaitTimeSeconds": LONG_POLL_SECONDS,
            }),
        )
        .await;
        collected.extend(
            received["Messages"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|message| {
                    serde_json::from_str::<Value>(message["Body"].as_str().unwrap_or_default())
                        .unwrap_or(Value::Null)
                }),
        );
        if collected.len() >= wanted || std::time::Instant::now() >= deadline {
            return collected;
        }
    }
}

/// The stem every template name in this suite starts with, which is what the rule's
/// nested `prefix` filter narrows the delivery to.
const STEM: &str = "governance";

/// A second `source` on the same rule, the way a consumer keeps a probe of its own beside
/// the service's events: a custom source is matched exactly as an AWS one is.
const PROBE_SOURCE: &str = "com.example.review-gates";

/// The pattern a rule watching one family of template changes carries.
fn template_pattern() -> Value {
    json!({
        "source": [EVENT_SOURCE, PROBE_SOURCE],
        "detail-type": [APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE],
        "detail": { "approvalRuleTemplateName": [{ "prefix": STEM }] },
    })
}

/// Publish one event from the consumer's own source, so a delivery of it shows the rule
/// and its target are live before anything is asserted about this service's events.
async fn probe(router: &MultiServiceRouter, name: &str) {
    let answer = events(
        router,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": PROBE_SOURCE,
                "DetailType": APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE,
                "Detail": json!({ "approvalRuleTemplateName": name }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(
        answer["FailedEntryCount"],
        json!(0),
        "the probe entry must be accepted for publication, got {answer}"
    );
}

/// Create the template `name` with a document asking for `approvals` approvals.
async fn given_template(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok_as(
        router,
        CALLER,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": name,
            "approvalRuleTemplateContent": document(1),
        }),
    )
    .await;
    string_at(
        &created,
        "/approvalRuleTemplate/approvalRuleTemplateId",
    )
}

#[tokio::test]
async fn associating_and_disassociating_a_template_reaches_the_rules_queue() {
    let router = emulator();
    let repository = "governed-repository";
    let repository_arn = given_repository(&router, repository).await;
    let repository_id = string_at(
        &ok_as(
            &router,
            CALLER,
            "GetRepository",
            &json!({ "repositoryName": repository }),
        )
        .await,
        "/repositoryMetadata/repositoryId",
    );
    let url = given_target(&router, "codecommit-templates", &template_pattern()).await;

    let template = format!("{STEM}-two-reviewers");
    let template_id = given_template(&router, &template).await;
    probe(&router, &format!("{STEM}-liveness")).await;

    ok_as(
        &router,
        CALLER,
        "AssociateApprovalRuleTemplateWithRepository",
        &json!({
            "approvalRuleTemplateName": template,
            "repositoryName": repository,
        }),
    )
    .await;
    ok_as(
        &router,
        CALLER,
        "DisassociateApprovalRuleTemplateFromRepository",
        &json!({
            "approvalRuleTemplateName": template,
            "repositoryName": repository,
        }),
    )
    .await;

    // The probe, the template's own creation, the associate and the disassociate.
    let envelopes = long_polled(&router, &url, 4).await;
    for event in [
        EVENT_APPROVAL_RULE_TEMPLATE_ASSOCIATED_WITH_REPOSITORY,
        EVENT_APPROVAL_RULE_TEMPLATE_DISASSOCIATED_FROM_REPOSITORY,
    ] {
        let mine = of_event(&envelopes, event);
        assert_eq!(
            mine.len(),
            1,
            "case {event:?}: expected exactly one envelope, got {envelopes:?}"
        );
        let envelope = mine[0];
        assert_eq!(
            envelope["detail-type"],
            json!(APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE),
            "case {event:?}: expected the template detail-type, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["approvalRuleTemplateName"],
            json!(template),
            "case {event:?}: expected the template's name, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["approvalRuleTemplateId"],
            json!(template_id),
            "case {event:?}: expected the template's id, got {envelope}"
        );
        assert_eq!(
            envelope["detail"]["repositories"],
            json!({ repository.to_string(): repository_id }),
            "case {event:?}: expected the repository mapped to its id, got {envelope}"
        );
        assert_eq!(
            envelope["resources"],
            json!([repository_arn]),
            "case {event:?}: expected the reached repository's ARN, got {envelope}"
        );
    }
}

#[tokio::test]
async fn a_refused_associate_publishes_nothing() {
    let router = emulator();
    let url = given_target(&router, "codecommit-refused-templates", &template_pattern()).await;

    let template = format!("{STEM}-one-reviewer");
    given_template(&router, &template).await;

    let (status, refused) = call_as(
        &router,
        CALLER,
        "AssociateApprovalRuleTemplateWithRepository",
        &json!({
            "approvalRuleTemplateName": template,
            "repositoryName": "no-such-repository",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a repository that does not exist\": expected 400, got {status} with {refused}"
    );

    // The probe is published AFTER the refusal, so a delivery of it is the proof that the
    // refused call's own event would have arrived by now had one been published.
    probe(&router, &format!("{STEM}-liveness")).await;
    let envelopes = long_polled(&router, &url, 2).await;
    let associations = of_event(
        &envelopes,
        EVENT_APPROVAL_RULE_TEMPLATE_ASSOCIATED_WITH_REPOSITORY,
    );
    assert!(
        associations.is_empty(),
        "case \"a repository that does not exist\": expected no association event, got \
         {associations:?}"
    );
    let probes: Vec<&Value> = envelopes
        .iter()
        .filter(|envelope| envelope["source"] == json!(PROBE_SOURCE))
        .collect();
    assert_eq!(
        probes.len(),
        1,
        "case \"the rule is live\": expected the probe to be delivered, got {envelopes:?}"
    );
}
