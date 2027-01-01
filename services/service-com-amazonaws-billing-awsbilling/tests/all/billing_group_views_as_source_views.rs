// SPDX-License-Identifier: CC0-1.0

//! The views a `sourceViews` entry may name, end to end over the awsJson1_0
//! wire.
//!
//! RULE under test: a `sourceViews` entry is resolved against the billing views
//! this account HAS — the records this service stores AND the `BILLING_GROUP`
//! views projected off Billing Conductor's groups — which is the one set every
//! ARN-addressed path of this plane resolves against, so a view of any type the
//! account has may be named as a source and only an ARN that resolves to no
//! view of this plane is refused with `ResourceNotFoundException` (404).
//!
//! Sources (the model, not a recording):
//! `smithy_query(query="doc", shape="CreateBillingViewRequest",
//! member="sourceViews")` and `smithy_query(query="doc",
//! shape="AssociateSourceViewsRequest", member="sourceViews")` both enumerate
//! the types a source view may be — "`PRIMARY` …, `CUSTOM` …, `BILLING_GROUP` -
//! The billing view for an Billing Conductor billing group, `BILLING_TRANSFER`
//! …, `BILLING_TRANSFER_SHOWBACK` …" — i.e. every `BillingViewType`.
//!
//! The rows differ along what the rule generalises over: the TYPE of the view a
//! source entry names (the account's default view, a `CUSTOM` view, the view of
//! a billing group), the shape of the group's id behind a projected view, how
//! many sources the request names and where the projected one sits in the list,
//! and which writer of the field was asked (the create that mints a view over
//! its sources, the association that adds one later).
//!
//! The harness (`call`, `emulator_with_engine`, `error_code`, `ACCOUNT_ID`,
//! `PRIMARY_ARN`) is the one `billing_views.rs` owns; the billing-group world
//! (`groups`, `record_group`, `forget_group`, `group_view_arn`) is the one
//! `billing_group_billing_views.rs` owns.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_group_billing_views::{
    forget_group, group_view_arn, groups, record_group, Group,
};
use crate::billing_views::{call, emulator_with_engine, error_code, PRIMARY_ARN};
use crate::rejection_fidelity::message;

/// A world whose Billing Conductor store holds every group of `held`, and whose
/// caller may mint a `CUSTOM` billing view at all.
fn world(held: &[Group]) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    for group in held {
        record_group(&engine, group);
    }
    (router, engine)
}

/// Mint one `CUSTOM` view over `sources` through the wire, answering its ARN.
///
/// `name` is also the request's `clientToken`, so every call a row makes is its
/// own request: the modelled `ClientToken` pattern is `[a-zA-Z0-9-]+`
/// (`smithy_query(query="operation", operation="CreateBillingView")`), which is
/// why the token is the name rather than the case's own sentence.
async fn create(router: &MultiServiceRouter, name: &str, sources: &[String]) -> (u16, Value) {
    call(
        router,
        "CreateBillingView",
        &json!({
            "name": name,
            "sourceViews": sources,
            "clientToken": name,
        }),
    )
    .await
}

/// The `sourceViews` `ListSourceViewsForBillingView` reports for `arn`.
async fn listed_sources(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListSourceViewsForBillingView",
        &json!({ "arn": arn, "maxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the sources of {arn} to be listed, got {status} {body:?}"
    );
    body["sourceViews"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: sourceViews is a list, got {body:?}"))
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn a_view_may_be_minted_over_any_view_this_account_has() {
    let held = groups();
    let (router, engine) = world(&held);

    // One `CUSTOM` view the rows can draw from beside the projected ones, minted
    // through the wire rather than planted, so every row's sources are views a
    // caller can see.
    let (status, custom) = create(&router, "a-custom-source", &[PRIMARY_ARN.to_string()]).await;
    assert_eq!(
        status, 200,
        "setup: expected the CUSTOM source view to be created, got {status} {custom:?}"
    );
    let custom = custom["arn"].as_str().unwrap_or_default().to_string();

    let group_views: Vec<String> = held.iter().map(|group| group_view_arn(group.id)).collect();

    // (case, the sources the request names)
    let rows: Vec<(String, Vec<String>)> = vec![
        (
            "the view of one billing group, alone".to_string(),
            vec![group_views[0].clone()],
        ),
        (
            "the view of a group whose id is alphanumeric".to_string(),
            vec![group_views[1].clone()],
        ),
        (
            "the view of a group whose id is the longest the model admits".to_string(),
            vec![group_views[2].clone()],
        ),
        (
            "the default view first, a group's view last".to_string(),
            vec![PRIMARY_ARN.to_string(), group_views[0].clone()],
        ),
        (
            "a group's view first, a CUSTOM view last".to_string(),
            vec![group_views[1].clone(), custom.clone()],
        ),
        (
            "a group's view in the middle of three".to_string(),
            vec![
                PRIMARY_ARN.to_string(),
                group_views[2].clone(),
                custom.clone(),
            ],
        ),
        (
            "every view this account has".to_string(),
            {
                let mut sources = vec![PRIMARY_ARN.to_string(), custom.clone()];
                sources.extend(group_views.iter().cloned());
                sources
            },
        ),
    ];

    for (index, (case, sources)) in rows.iter().enumerate() {
        let (status, created) =
            create(&router, &format!("over-a-group-view-{index}"), sources).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateBillingView over {sources:?} to answer 200, got \
             {status} {created:?}"
        );
        let arn = created["arn"].as_str().unwrap_or_default().to_string();

        let reported = listed_sources(&router, case, &arn).await;
        assert_eq!(
            &reported, sources,
            "case {case:?}: expected the stored sources {sources:?}, got {reported:?}"
        );

        let (status, got) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetBillingView({arn}) to answer 200, got {status} {got:?}"
        );
        assert_eq!(
            got["billingView"]["sourceViewCount"].as_u64(),
            Some(sources.len() as u64),
            "case {case:?}: sourceViewCount must count the stored sources, got {:?}",
            got["billingView"]["sourceViewCount"]
        );

        // Every source the reads report resolves through the same plane that
        // served the create — the invariant the existence rule exists for.
        for source in &reported {
            let (status, resolved) =
                call(&router, "GetBillingView", &json!({ "arn": source })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the source {source} a read reports must resolve, got {status} \
                 {resolved:?}"
            );
        }
    }

    // A group the other service no longer holds has no view here, so the same
    // ARN resolves to nothing for a later create: the existence answer follows
    // the projection rather than being cached by the writer.
    let gone = &held[0];
    forget_group(&engine, gone);
    let case = "the view of a group the other service no longer holds";
    let (status, refused) = create(
        &router,
        "over-a-group-that-is-gone",
        &[group_view_arn(gone.id)],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
    );
}

#[tokio::test]
async fn an_association_may_add_any_view_this_account_has() {
    let held = groups();
    let (router, _engine) = world(&held);

    let (status, target) = create(&router, "association-target", &[PRIMARY_ARN.to_string()]).await;
    assert_eq!(
        status, 200,
        "setup: expected the association target to be created, got {status} {target:?}"
    );
    let target = target["arn"].as_str().unwrap_or_default().to_string();

    let mut want = vec![PRIMARY_ARN.to_string()];
    for group in &held {
        let case = format!("associate the view of the group {:?}", group.id);
        let arn = group_view_arn(group.id);
        let request = json!({ "arn": target, "sourceViews": [arn.clone()] });
        let (status, body) = call(&router, "AssociateSourceViews", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AssociateSourceViews({arn}) to answer 200, got {status} \
             {body:?}"
        );
        assert_eq!(
            body["arn"].as_str(),
            Some(target.as_str()),
            "case {case:?}: the answer names the view the sources were added to, got {body:?}"
        );
        want.push(arn);

        let reported = listed_sources(&router, &case, &target).await;
        assert_eq!(
            reported, want,
            "case {case:?}: expected {want:?}, got {reported:?}"
        );

        // The association is a set, so replaying the same request adds nothing.
        let (status, replayed) = call(&router, "AssociateSourceViews", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the replay to answer 200, got {status} {replayed:?}"
        );
        let reported = listed_sources(&router, &case, &target).await;
        assert_eq!(
            reported, want,
            "case {case:?}: a replayed association adds nothing, expected {want:?}, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn both_writers_answer_alike_for_a_source_entry_and_for_the_same_arn_as_the_target() {
    let held = groups();
    let (router, engine) = world(&held);

    let (status, target) = create(&router, "pair-target", &[PRIMARY_ARN.to_string()]).await;
    assert_eq!(
        status, 200,
        "setup: expected the association target to be created, got {status} {target:?}"
    );
    let target = target["arn"].as_str().unwrap_or_default().to_string();

    let gone = &held[2];
    forget_group(&engine, gone);

    // (case, the single source the request names, the status both writers answer)
    let rows: Vec<(String, String, u16)> = vec![
        (
            "the view of a held billing group".to_string(),
            group_view_arn(held[0].id),
            200,
        ),
        (
            "the view of a group the other service no longer holds".to_string(),
            group_view_arn(gone.id),
            404,
        ),
        (
            "a derived resource id of no group at all".to_string(),
            group_view_arn("9999999999"),
            404,
        ),
        (
            "a group's view in another account".to_string(),
            format!("arn:aws:billing::111122223333:billingview/billing-group-{}", held[0].id),
            404,
        ),
    ];

    for (index, (case, source, want_status)) in rows.iter().enumerate() {
        let sources = vec![source.clone()];
        let (create_status, create_body) =
            create(&router, &format!("pair-create-{index}"), &sources).await;
        let (associate_status, associate_body) = call(
            &router,
            "AssociateSourceViews",
            &json!({ "arn": target, "sourceViews": sources }),
        )
        .await;

        assert_eq!(
            (create_status, error_code(&create_body)),
            (associate_status, error_code(&associate_body)),
            "case {case:?}: both writers of sourceViews must answer alike, got {create_status} \
             {create_body:?} and {associate_status} {associate_body:?}"
        );
        assert_eq!(
            create_status, *want_status,
            "case {case:?}: expected {want_status} from both writers, got {create_status} \
             {create_body:?}"
        );
        if *want_status == 404 {
            let want = crate::unresolvable_billing_view_arn::expected_message(source);
            for (operation, body) in [
                ("CreateBillingView", &create_body),
                ("AssociateSourceViews", &associate_body),
            ] {
                assert_eq!(
                    message(body),
                    want,
                    "case {case:?}: {operation} must state the unresolvable ARN, got {:?}",
                    message(body)
                );
                assert_eq!(
                    body["resourceId"].as_str(),
                    Some(source.as_str()),
                    "case {case:?}: {operation} reports the unresolvable ARN as resourceId, got \
                     {body:?}"
                );
            }
        }
    }

    // The SAME ARN that is admissible as a source is refused as the TARGET of an
    // association, because a managed view's definition is the service's to
    // maintain — the two members are answered by two rules, not two existence
    // answers.
    let held_view = group_view_arn(held[0].id);
    let (status, refused) = call(
        &router,
        "AssociateSourceViews",
        &json!({ "arn": held_view, "sourceViews": [PRIMARY_ARN] }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case \"a group's view as the association target\": expected 400 ValidationException, \
         got {status} {refused:?}"
    );
    assert!(
        message(&refused).contains("Managed billing views cannot be modified"),
        "case \"a group's view as the association target\": the refusal must say the view is \
         managed, got {refused:?}"
    );

    // And the account boundary still decides an ARN of another account before
    // anything is resolved.
    let (status, denied) = call(
        &router,
        "AssociateSourceViews",
        &json!({
            "arn": "arn:aws:billing::111122223333:billingview/primary",
            "sourceViews": [held_view],
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&denied).as_str()),
        (403, "AccessDeniedException"),
        "case \"another account's view as the association target\": expected 403 \
         AccessDeniedException, got {status} {denied:?}"
    );
}
