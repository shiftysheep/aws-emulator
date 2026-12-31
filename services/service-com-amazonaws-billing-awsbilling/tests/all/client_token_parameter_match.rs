// SPDX-License-Identifier: CC0-1.0

//! A `clientToken` names the REQUEST it was sent with, end to end over the
//! awsJson1_0 wire.
//!
//! One rule: an operation whose request carries an `@idempotencyToken` answers a
//! replay of the SAME request with what the first call made and performs nothing
//! further, and refuses a token presented with DIFFERENT parameters through the
//! operation's modeled conflict channel instead of reporting a resource the
//! second request never asked for. So for `CreateBillingView` a retry of the
//! whole body is answered with the view the token already minted, and a body
//! differing in any attribute the create stores — `name`, `description`,
//! `sourceViews`, `dataFilterExpression`, `resourceTags` — is answered 409
//! `ConflictException` naming that first view, with nothing created for the
//! second request.
//!
//! Sources (the model, not a recording):
//! `smithy_query(query="doc", shape="CreateBillingViewRequest",
//! member="clientToken")` — "A unique, case-sensitive identifier you specify to
//! ensure idempotency of the request … If the original request completes
//! successfully, any subsequent retries complete successfully without performing
//! any further actions with an idempotent request";
//! `smithy_query(query="operation", operation="CreateBillingView")` — the
//! operation declares `ConflictException` (HTTP 409), whose
//! `smithy_query(query="shape", shape="ConflictException")` requires
//! `message`, `resourceId` and `resourceType`.
//!
//! The rows differ along everything the rule generalises over: which members the
//! first request carried (the two required ones alone, every optional one, a
//! filter only, tags only), which member the second request differs in, and
//! whether that member is added, changed or dropped — plus the forms that are
//! the SAME request (an identical body, tags in another arrival order, a source
//! named twice, the same sources in another arrival order), which must still
//! replay — and the request that carries NO token at all, which this create
//! requires and so refuses for the missing field.
//!
//! The harness (`call`, `emulator_with_engine`, `plant_source_views`, …) is the
//! one `billing_views.rs` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{
    call, emulator_with_engine, error_code, plant_source_views, ACCOUNT_ID, PRIMARY_ARN,
};
use crate::rejection_fidelity::message;

/// The sentence this surface refuses a `clientToken` already spent on another
/// view with. Fixed for the error class: it names neither the token nor any
/// attribute of either request.
const REUSED_TOKEN_MESSAGE: &str =
    "The clientToken in the request was already used to create a different billing view.";

/// The `resourceType` the modeled error shapes name a billing view by.
const VIEW_RESOURCE_TYPE: &str = "billingview";

/// Two source views the rows draw from, beside the account's `PRIMARY` view —
/// planted as real views, because every writer of a view's source list resolves
/// each ARN against the store.
fn source_arns() -> Vec<String> {
    vec![
        format!("arn:aws:billing::{ACCOUNT_ID}:billingview/token-source-a"),
        format!("arn:aws:billing::{ACCOUNT_ID}:billingview/token-source-b"),
    ]
}

/// A router whose store already holds those sources, with the account made the
/// management account of an organization — the world a create is reachable in.
fn emulator_holding_sources() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    plant_source_views(&engine, &source_arns());
    router
}

/// The first request of each row: a create body carrying `token`, differing in
/// WHICH optional members it states.
fn first_requests() -> Vec<(&'static str, Value)> {
    let sources = source_arns();
    vec![
        (
            "the two required members alone",
            json!({ "name": "token-base-one", "sourceViews": [PRIMARY_ARN] }),
        ),
        (
            "every optional member stated",
            json!({
                "name": "token-base-two",
                "description": "the first request",
                "sourceViews": [PRIMARY_ARN, sources[0]],
                "dataFilterExpression": {
                    "dimensions": { "key": "LINKED_ACCOUNT", "values": [ACCOUNT_ID] }
                },
                "resourceTags": [
                    { "key": "team", "value": "finance" },
                    { "key": "env", "value": "prod" },
                ],
            }),
        ),
        (
            "a data filter only",
            json!({
                "name": "token-base-three",
                "sourceViews": [sources[0]],
                "dataFilterExpression": {
                    "tags": { "key": "costCenter", "values": ["a", "b"] }
                },
            }),
        ),
        (
            "tags only, one without a value",
            json!({
                "name": "token-base-four",
                "sourceViews": [sources[0], PRIMARY_ARN],
                "resourceTags": [{ "key": "only" }],
            }),
        ),
    ]
}

/// `base` with `member` set to `value`, or with `member` dropped when `value` is
/// `None` — one differing request.
fn with_member(base: &Value, member: &str, value: Option<Value>) -> Value {
    let mut changed = base.clone();
    let object = changed
        .as_object_mut()
        .expect("a create body is a JSON object");
    match value {
        Some(value) => {
            object.insert(member.to_string(), value);
        }
        None => {
            object.remove(member);
        }
    }
    changed
}

/// The source views `base` names.
fn sources_of(base: &Value) -> Vec<Value> {
    base["sourceViews"]
        .as_array()
        .expect("every create body names its source views")
        .clone()
}

/// Every request that asks for a DIFFERENT view than `base` does, one per
/// member the create stores: each differs in exactly one of them, and each
/// member is varied by being added, changed or dropped, whichever `base` admits.
fn differing_requests(base: &Value) -> Vec<(String, Value)> {
    let sources = source_arns();
    let mut cases: Vec<(String, Value)> = vec![(
        "a different name".to_string(),
        with_member(base, "name", Some(json!("token-other-name"))),
    )];

    match base["description"].as_str() {
        Some(description) => {
            cases.push((
                "a different description".to_string(),
                with_member(
                    base,
                    "description",
                    Some(json!(format!("{description} amended"))),
                ),
            ));
            cases.push((
                "the description dropped".to_string(),
                with_member(base, "description", None),
            ));
        }
        None => cases.push((
            "a description the first request did not carry".to_string(),
            with_member(base, "description", Some(json!("added later"))),
        )),
    }

    let mut widened = sources_of(base);
    widened.push(json!(sources[1]));
    cases.push((
        "one more source view".to_string(),
        with_member(base, "sourceViews", Some(Value::Array(widened))),
    ));
    let held = sources_of(base);
    if held.len() > 1 {
        cases.push((
            "one source view fewer".to_string(),
            with_member(base, "sourceViews", Some(json!([held[0].clone()]))),
        ));
    } else {
        cases.push((
            "another source view instead".to_string(),
            with_member(base, "sourceViews", Some(json!([sources[1]]))),
        ));
    }

    if base.get("dataFilterExpression").is_some() {
        cases.push((
            "a different data filter".to_string(),
            with_member(
                base,
                "dataFilterExpression",
                Some(json!({
                    "dimensions": { "key": "LINKED_ACCOUNT", "values": ["123456789012"] }
                })),
            ),
        ));
        cases.push((
            "the data filter dropped".to_string(),
            with_member(base, "dataFilterExpression", None),
        ));
    } else {
        cases.push((
            "a data filter the first request did not carry".to_string(),
            with_member(
                base,
                "dataFilterExpression",
                Some(json!({
                    "costCategories": { "key": "department", "values": ["eng"] }
                })),
            ),
        ));
    }

    match base["resourceTags"].as_array() {
        Some(tags) => {
            let mut added = tags.clone();
            added.push(json!({ "key": "extra", "value": "1" }));
            cases.push((
                "one more tag".to_string(),
                with_member(base, "resourceTags", Some(Value::Array(added))),
            ));
            let mut revalued = tags.clone();
            revalued[0] = json!({
                "key": tags[0]["key"].as_str().unwrap_or_default(),
                "value": "another value",
            });
            cases.push((
                "a different value under the same tag key".to_string(),
                with_member(base, "resourceTags", Some(Value::Array(revalued))),
            ));
            cases.push((
                "the tags dropped".to_string(),
                with_member(base, "resourceTags", None),
            ));
        }
        None => cases.push((
            "a tag the first request did not carry".to_string(),
            with_member(
                base,
                "resourceTags",
                Some(json!([{ "key": "added", "value": "later" }])),
            ),
        )),
    }

    cases
}

/// Every request that asks for the very same view as `base` does, in a form the
/// service's own collecting rules make identical: the same body, its tags in
/// another arrival order, a source view named twice, its source views in another
/// arrival order.
fn equivalent_requests(base: &Value) -> Vec<(String, Value)> {
    let mut cases: Vec<(String, Value)> = vec![("the identical body".to_string(), base.clone())];

    let mut repeated = sources_of(base);
    repeated.push(repeated[0].clone());
    cases.push((
        "the first source view named twice".to_string(),
        with_member(base, "sourceViews", Some(Value::Array(repeated))),
    ));

    let mut reordered_sources = sources_of(base);
    if reordered_sources.len() > 1 {
        reordered_sources.reverse();
        cases.push((
            "the source views in another arrival order".to_string(),
            with_member(base, "sourceViews", Some(Value::Array(reordered_sources))),
        ));
    }

    if let Some(tags) = base["resourceTags"]
        .as_array()
        .filter(|tags| tags.len() > 1)
    {
        let mut reordered = tags.clone();
        reordered.reverse();
        cases.push((
            "the tags in another arrival order".to_string(),
            with_member(base, "resourceTags", Some(Value::Array(reordered))),
        ));
    }

    cases
}

/// The ARNs `ListBillingViews` reports, in the order it reports them.
async fn listed_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, listed) = call(router, "ListBillingViews", &json!({})).await;
    assert_eq!(status, 200, "the harness list must answer 200, got {listed:?}");
    listed["billingViews"]
        .as_array()
        .expect("billingViews is a list")
        .iter()
        .map(|view| view["arn"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `name` `GetBillingView` reports for `arn`.
async fn reported_name(router: &MultiServiceRouter, arn: &str) -> String {
    let (status, got) = call(router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "the harness get must answer 200 for {arn}, got {got:?}"
    );
    got["billingView"]["name"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_client_token_presented_with_different_parameters_is_refused() {
    for (row, base) in first_requests() {
        for (case, different) in differing_requests(&base) {
            let case = format!("{row}: {case}");
            let router = emulator_holding_sources();
            let token = "tok-reused";

            let mut first_body = base.clone();
            first_body["clientToken"] = json!(token);
            let (status, first) = call(&router, "CreateBillingView", &first_body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first create must answer 200, got {status} {first:?}"
            );
            let arn = first["arn"].as_str().unwrap_or_default().to_string();

            let mut second_body = different;
            second_body["clientToken"] = json!(token);
            let (status, refused) = call(&router, "CreateBillingView", &second_body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (409, "ConflictException"),
                "case {case:?}: expected 409 ConflictException for {second_body}, \
                 got {status} {refused:?}"
            );
            assert_eq!(
                message(&refused),
                REUSED_TOKEN_MESSAGE,
                "case {case:?}: expected the fixed refusal sentence, got {refused:?}"
            );
            assert_eq!(
                refused["resourceId"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the conflict to name the view the token minted, \
                 got {refused:?}"
            );
            assert_eq!(
                refused["resourceType"].as_str(),
                Some(VIEW_RESOURCE_TYPE),
                "case {case:?}: expected the modeled resource type, got {refused:?}"
            );

            // The refusal created nothing, and left the first view as it was.
            let arns = listed_arns(&router).await;
            let expected: Vec<String> = {
                let mut both = source_arns();
                both.push(PRIMARY_ARN.to_string());
                both.push(arn.clone());
                both.sort();
                both
            };
            assert_eq!(
                arns, expected,
                "case {case:?}: a refused create stores no view, listed {arns:?}"
            );
            let name = reported_name(&router, &arn).await;
            let expected_name = base["name"].as_str().unwrap_or_default();
            assert_eq!(
                name, expected_name,
                "case {case:?}: the first view keeps the attributes its own request asked for, \
                 got {name:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_client_token_presented_with_the_same_parameters_replays_the_first_view() {
    for (row, base) in first_requests() {
        for (case, same) in equivalent_requests(&base) {
            let case = format!("{row}: {case}");
            let router = emulator_holding_sources();
            let token = "tok-replayed";

            let mut first_body = base.clone();
            first_body["clientToken"] = json!(token);
            let (status, first) = call(&router, "CreateBillingView", &first_body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first create must answer 200, got {status} {first:?}"
            );

            let mut replay_body = same;
            replay_body["clientToken"] = json!(token);
            // Twice, because a replay performs nothing further however often it
            // arrives.
            for attempt in 1..=2 {
                let (status, replayed) = call(&router, "CreateBillingView", &replay_body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?} (attempt {attempt}): expected the replay to answer 200 for \
                     {replay_body}, got {status} {replayed:?}"
                );
                assert_eq!(
                    replayed, first,
                    "case {case:?} (attempt {attempt}): expected the first answer repeated, \
                     got {replayed:?}"
                );
            }

            let arns = listed_arns(&router).await;
            let arn = first["arn"].as_str().unwrap_or_default().to_string();
            let expected: Vec<String> = {
                let mut all = source_arns();
                all.push(PRIMARY_ARN.to_string());
                all.push(arn);
                all.sort();
                all
            };
            assert_eq!(
                arns, expected,
                "case {case:?}: a replay creates no second view, listed {arns:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_is_free_again_once_the_view_it_minted_is_deleted() {
    let router = emulator_holding_sources();
    let token = "tok-recycled";
    let first_body = json!({
        "name": "token-recycled-one",
        "sourceViews": [PRIMARY_ARN],
        "clientToken": token,
    });

    let (status, first) = call(&router, "CreateBillingView", &first_body).await;
    assert_eq!(
        status, 200,
        "case \"the first create\": got {status} {first:?}"
    );
    let arn = first["arn"].as_str().unwrap_or_default().to_string();

    let (status, deleted) = call(&router, "DeleteBillingView", &json!({ "arn": arn })).await;
    assert_eq!(status, 200, "case \"the delete\": got {status} {deleted:?}");

    // The record the token named is gone, so the token names no request any
    // more: a DIFFERENT request under it is a create of its own, not a conflict
    // with a view this store no longer holds.
    let second_body = json!({
        "name": "token-recycled-two",
        "description": "a different request",
        "sourceViews": [source_arns()[0]],
        "clientToken": token,
    });
    let (status, second) = call(&router, "CreateBillingView", &second_body).await;
    assert_eq!(
        status, 200,
        "case \"after the delete\": expected a create of its own, got {status} {second:?}"
    );
    let second_arn = second["arn"].as_str().unwrap_or_default().to_string();
    assert_ne!(
        second_arn, arn,
        "case \"after the delete\": expected a new view, got the deleted one's ARN {second_arn:?}"
    );
    let name = reported_name(&router, &second_arn).await;
    assert_eq!(
        name, "token-recycled-two",
        "case \"after the delete\": the new view holds what its own request asked for, got {name:?}"
    );
}

/// Eleven source views for the ordering table: ten of them fill a view's whole
/// modelled source list (`smithy_query(query="shape",
/// shape="BillingViewSourceViewsList")` — `@length(min:1,max:10)`), and the
/// eleventh is the one a row names INSTEAD of a held source, to ask for a
/// DIFFERENT set of the same size.
fn ordering_sources() -> Vec<String> {
    (0..11)
        .map(|index| format!("arn:aws:billing::{ACCOUNT_ID}:billingview/token-order-{index}"))
        .collect()
}

/// A router whose store already holds every source of [`ordering_sources`].
fn emulator_holding_ordering_sources() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    plant_source_views(&engine, &ordering_sources());
    router
}

/// The spellings of `sources` that name the very same SET of source views: the
/// same ARNs in another arrival order, and — where the modelled maximum of ten
/// entries leaves room — reordered with one of them named twice, so both of the
/// service's collecting rules apply at once.
fn same_set_spellings(sources: &[String]) -> Vec<(String, Vec<String>)> {
    let mut spellings: Vec<(String, Vec<String>)> = Vec::new();

    let mut reversed = sources.to_vec();
    reversed.reverse();
    spellings.push(("reversed".to_string(), reversed.clone()));

    let mut rotated = sources.to_vec();
    rotated.rotate_left(1);
    spellings.push(("rotated by one".to_string(), rotated));

    let mut swapped = sources.to_vec();
    swapped.swap(0, sources.len() - 1);
    spellings.push(("the first and last exchanged".to_string(), swapped));

    if sources.len() < 10 {
        let mut repeated = reversed;
        repeated.push(sources[0].clone());
        spellings.push(("reversed, with one named twice".to_string(), repeated));
    }

    spellings
}

#[tokio::test]
async fn a_replay_naming_the_same_source_set_in_another_order_replays_the_first_view() {
    // A view's source list is the SET of views it draws from, so the order the
    // ARNs arrive in carries nothing: a retry under a spent token that names the
    // same sources in another order asks for the same view and is answered with
    // the one the token already minted, exactly as a retry naming one of them
    // twice is. Spanning the count of sources (two, three, and the whole
    // modelled maximum of ten) and the form the reordering takes.
    let held = ordering_sources();

    for count in [2usize, 3, 10] {
        for (spelling, reordered) in same_set_spellings(&held[..count]) {
            let case = format!("{count} sources, {spelling}");
            let router = emulator_holding_ordering_sources();
            let token = "tok-source-order";

            let first_body = json!({
                "name": "token-source-order",
                "sourceViews": &held[..count],
                "clientToken": token,
            });
            let (status, first) = call(&router, "CreateBillingView", &first_body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first create must answer 200, got {status} {first:?}"
            );
            let arn = first["arn"].as_str().unwrap_or_default().to_string();

            let replay_body = json!({
                "name": "token-source-order",
                "sourceViews": reordered,
                "clientToken": token,
            });
            let (status, replayed) = call(&router, "CreateBillingView", &replay_body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the replay to answer 200 for {replay_body}, \
                 got {status} {replayed:?}"
            );
            assert_eq!(
                replayed, first,
                "case {case:?}: expected the first answer repeated, got {replayed:?}"
            );

            // The replay performed nothing further: no second view, and the
            // first one still draws from the set its own request named, in the
            // order that request first named them.
            let arns = listed_arns(&router).await;
            let expected: Vec<String> = {
                let mut all = held.clone();
                all.push(PRIMARY_ARN.to_string());
                all.push(arn.clone());
                all.sort();
                all
            };
            assert_eq!(
                arns, expected,
                "case {case:?}: a replay creates no second view, listed {arns:?}"
            );
            let (status, listed) =
                call(&router, "ListSourceViewsForBillingView", &json!({ "arn": arn })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the harness source listing must answer 200, got {listed:?}"
            );
            let sources: Vec<String> = listed["sourceViews"]
                .as_array()
                .expect("sourceViews is a list")
                .iter()
                .map(|entry| entry.as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                sources,
                held[..count].to_vec(),
                "case {case:?}: the view keeps the set its own request named, got {sources:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_replay_naming_a_different_source_set_of_the_same_size_is_refused() {
    // The set comparison is a comparison of the set and not merely of its size:
    // a second request naming as many sources as the first, one of them a view
    // the first never named, is a DIFFERENT request under a spent token.
    let held = ordering_sources();

    for count in [1usize, 2, 3, 10] {
        let case = format!("{count} sources, one of them exchanged for another view");
        let router = emulator_holding_ordering_sources();
        let token = "tok-source-set";

        let first_body = json!({
            "name": "token-source-set",
            "sourceViews": &held[..count],
            "clientToken": token,
        });
        let (status, first) = call(&router, "CreateBillingView", &first_body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must answer 200, got {status} {first:?}"
        );
        let arn = first["arn"].as_str().unwrap_or_default().to_string();

        let mut other = held[..count].to_vec();
        other[count - 1] = held[10].clone();
        let second_body = json!({
            "name": "token-source-set",
            "sourceViews": other,
            "clientToken": token,
        });
        let (status, refused) = call(&router, "CreateBillingView", &second_body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (409, "ConflictException"),
            "case {case:?}: expected 409 ConflictException for {second_body}, \
             got {status} {refused:?}"
        );
        assert_eq!(
            message(&refused),
            REUSED_TOKEN_MESSAGE,
            "case {case:?}: expected the fixed refusal sentence, got {refused:?}"
        );
        assert_eq!(
            refused["resourceId"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the conflict to name the view the token minted, \
             got {refused:?}"
        );
        assert_eq!(
            refused["resourceType"].as_str(),
            Some(VIEW_RESOURCE_TYPE),
            "case {case:?}: expected the modeled resource type, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn a_create_carrying_no_token_at_all_is_refused_and_mints_nothing() {
    let router = emulator_holding_sources();
    let body = json!({ "name": "token-less", "sourceViews": [PRIMARY_ARN] });

    // This create requires an idempotency token: without one there is no request
    // for a replay to be compared against, so the service refuses it for the
    // missing field instead of minting a view no token remembers. Sent twice,
    // because a refusal that depended on what an earlier call left behind would
    // not be a statement about the request.
    for attempt in ["once", "again"] {
        let case = format!("no token, {attempt}");
        let (status, refused) = call(&router, "CreateBillingView", &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some("Missing required field clientToken"),
            "case {case:?}: expected the missing-field refusal, got {refused:?}"
        );
        assert!(
            refused["arn"].is_null(),
            "case {case:?}: a refused create mints no view, got {refused:?}"
        );
    }
}
