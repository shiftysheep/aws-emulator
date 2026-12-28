// SPDX-License-Identifier: CC0-1.0

//! The `detail.event` LITERAL every change to an approval rule template is published
//! under, spelled out here rather than imported from the crate under test.
//!
//! THE RULE UNDER TEST: each change to an approval rule template that this service accepts
//! is published onto the account's default event bus carrying, as `detail.event`, the
//! literal the service publishes for THAT change — the template's own lifecycle and the
//! association or disassociation of ONE repository named for what happened to the TEMPLATE
//! (it was created, updated, deleted, associated with a repository, disassociated from
//! one), and only the two BATCH calls named for the call itself. No literal is derived from
//! the name of the operation that made the change, so a consumer that filters on
//! `detail.event` is handed the same name whichever call it watches for.
//!
//! The expected literals below are the catalog of `event` values the publishing service
//! documents for the `CodeCommit Approval Rule Template Change` detail-type (the CodeCommit
//! User Guide's EventBridge event reference; no Smithy model describes the eventing, so the
//! sibling suites' `smithy_query` calls say nothing about it). The sibling suite
//! `approval_rule_template_association_events.rs` asserts the rest of the envelope — what
//! `detail.repositories`, `resources` and the template members carry — through the crate's
//! own constants; this one is the single place the VALUES of those constants are pinned, so
//! a literal that drifts from the published catalog fails here even though every other
//! suite reads it from the crate.
//!
//! The table spans every change the catalog names, including the entries the recorded
//! consumers did not cite: both updates that keep the template's identity, the rename, the
//! delete, and the batch pair beside the single-repository pair.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codecommit_codecommit_20150413::state::approval_rule_template_events::{
    APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE, EVENT_SOURCE,
};

use crate::approval_rule_templates::document;
use crate::pull_request_lifecycle_events::{
    delivered, emulator, given_repository, given_target, CALLER,
};
use crate::repository_lifecycle::string_at;
use crate::wire::ok_as;

/// The `detail.event` of each change, as the published catalog names it.
const CREATED: &str = "approvalRuleTemplateCreated";
const UPDATED: &str = "approvalRuleTemplateUpdated";
const DELETED: &str = "approvalRuleTemplateDeleted";
const ASSOCIATED: &str = "approvalRuleTemplateAssociatedWithRepository";
const DISASSOCIATED: &str = "approvalRuleTemplateDisassociatedFromRepository";
const BATCH_ASSOCIATED: &str = "batchAssociateApprovalRuleTemplateWithRepositories";
const BATCH_DISASSOCIATED: &str = "batchDisassociateApprovalRuleTemplateFromRepositories";

/// The pattern of a rule watching every change to a template: this service's source and the
/// one detail-type a template's changes are carried by, with nothing else narrowing it, so
/// what a case reads is decided by what was PUBLISHED rather than by the pattern.
fn every_template_change() -> Value {
    json!({
        "source": [EVENT_SOURCE],
        "detail-type": [APPROVAL_RULE_TEMPLATE_CHANGE_DETAIL_TYPE],
    })
}

/// The ONE envelope the change `case` published, polled for until it arrives.
async fn published(router: &MultiServiceRouter, url: &str, case: &str) -> Value {
    let envelopes = delivered(router, url, 1).await;
    assert_eq!(
        envelopes.len(),
        1,
        "case {case:?}: expected exactly one envelope for the change, got {envelopes:?}"
    );
    envelopes[0].clone()
}

/// Assert that the change `case` was published under `event`, and answer its envelope.
async fn assert_event(
    router: &MultiServiceRouter,
    url: &str,
    case: &str,
    event: &str,
) -> Value {
    let envelope = published(router, url, case).await;
    assert_eq!(
        envelope["detail"]["event"],
        json!(event),
        "case {case:?}: expected detail.event {event:?}, got {envelope}"
    );
    envelope
}

/// RULE: every accepted change to a template is published under the literal the catalog
/// names for that change — the template's own lifecycle and a single repository's
/// association or disassociation named for what happened to the template, the batch calls
/// named for the call.
#[tokio::test]
async fn every_template_change_is_published_under_its_own_event_name() {
    let router = emulator();
    let url = given_target(&router, "template-event-names", &every_template_change()).await;

    let single = "singly-governed-repository";
    let single_arn = given_repository(&router, single).await;
    let batched = "batch-governed-repository";
    let batched_arn = given_repository(&router, batched).await;
    let repository_id = |answered: &Value| string_at(answered, "/repositoryMetadata/repositoryId");
    let single_id = repository_id(
        &ok_as(
            &router,
            CALLER,
            "GetRepository",
            &json!({ "repositoryName": single }),
        )
        .await,
    );
    let batched_id = repository_id(
        &ok_as(
            &router,
            CALLER,
            "GetRepository",
            &json!({ "repositoryName": batched }),
        )
        .await,
    );

    // Minted.
    let name = "event-name-template";
    let created = ok_as(
        &router,
        CALLER,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": name,
            "approvalRuleTemplateContent": document(1),
        }),
    )
    .await;
    let template_id = string_at(&created, "/approvalRuleTemplate/approvalRuleTemplateId");
    let envelope = assert_event(&router, &url, "a template was created", CREATED).await;
    assert_eq!(
        envelope["detail"]["repositories"],
        json!({}),
        "case \"a template was created\": expected no repositories reached, got {envelope}"
    );

    // Its content replaced, and its description replaced: both are the template being
    // UPDATED, whichever member the call carried.
    ok_as(
        &router,
        CALLER,
        "UpdateApprovalRuleTemplateContent",
        &json!({ "approvalRuleTemplateName": name, "newRuleContent": document(2) }),
    )
    .await;
    assert_event(&router, &url, "the content was replaced", UPDATED).await;
    ok_as(
        &router,
        CALLER,
        "UpdateApprovalRuleTemplateDescription",
        &json!({
            "approvalRuleTemplateName": name,
            "approvalRuleTemplateDescription": "two reviewers on the release branch",
        }),
    )
    .await;
    assert_event(&router, &url, "the description was replaced", UPDATED).await;

    // Associated with ONE repository, and with another through the BATCH call.
    ok_as(
        &router,
        CALLER,
        "AssociateApprovalRuleTemplateWithRepository",
        &json!({ "approvalRuleTemplateName": name, "repositoryName": single }),
    )
    .await;
    let envelope = assert_event(
        &router,
        &url,
        "one repository was associated",
        ASSOCIATED,
    )
    .await;
    assert_eq!(
        envelope["detail"]["repositories"],
        json!({ single: single_id }),
        "case \"one repository was associated\": expected the repository mapped to its id, \
         got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([single_arn]),
        "case \"one repository was associated\": expected the reached repository's ARN, got \
         {envelope}"
    );
    ok_as(
        &router,
        CALLER,
        "BatchAssociateApprovalRuleTemplateWithRepositories",
        &json!({ "approvalRuleTemplateName": name, "repositoryNames": [batched] }),
    )
    .await;
    let envelope = assert_event(
        &router,
        &url,
        "a batch of repositories was associated",
        BATCH_ASSOCIATED,
    )
    .await;
    assert_eq!(
        envelope["detail"]["repositories"],
        json!({ batched: batched_id }),
        "case \"a batch of repositories was associated\": expected the repositories the call \
         reached, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([batched_arn]),
        "case \"a batch of repositories was associated\": expected the reached repositories' \
         ARNs, got {envelope}"
    );

    // Released from each of them, singly and through the BATCH call.
    ok_as(
        &router,
        CALLER,
        "DisassociateApprovalRuleTemplateFromRepository",
        &json!({ "approvalRuleTemplateName": name, "repositoryName": single }),
    )
    .await;
    let envelope = assert_event(
        &router,
        &url,
        "one repository was disassociated",
        DISASSOCIATED,
    )
    .await;
    assert_eq!(
        envelope["detail"]["repositories"],
        json!({ single: single_id }),
        "case \"one repository was disassociated\": expected the repository mapped to its id, \
         got {envelope}"
    );
    ok_as(
        &router,
        CALLER,
        "BatchDisassociateApprovalRuleTemplateFromRepositories",
        &json!({ "approvalRuleTemplateName": name, "repositoryNames": [batched] }),
    )
    .await;
    assert_event(
        &router,
        &url,
        "a batch of repositories was disassociated",
        BATCH_DISASSOCIATED,
    )
    .await;

    // Renamed — still the same template, so still an UPDATE of it — and deleted.
    let renamed = "event-name-template-renamed";
    ok_as(
        &router,
        CALLER,
        "UpdateApprovalRuleTemplateName",
        &json!({
            "oldApprovalRuleTemplateName": name,
            "newApprovalRuleTemplateName": renamed,
        }),
    )
    .await;
    let envelope = assert_event(&router, &url, "the template was renamed", UPDATED).await;
    assert_eq!(
        envelope["detail"]["approvalRuleTemplateId"],
        json!(template_id),
        "case \"the template was renamed\": expected the template's own id, got {envelope}"
    );
    ok_as(
        &router,
        CALLER,
        "DeleteApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": renamed }),
    )
    .await;
    assert_event(&router, &url, "the template was deleted", DELETED).await;
}
