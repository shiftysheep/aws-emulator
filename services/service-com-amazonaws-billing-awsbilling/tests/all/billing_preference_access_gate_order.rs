// SPDX-License-Identifier: CC0-1.0

//! WHEN the billing-preference operations take their per-feature access
//! decision.
//!
//! ONE rule: the access decision is a function of the CALLER and the FEATURE
//! alone (`state::has_feature_access`, the decision both preference operations
//! share), so each handler takes it before it judges anything else the request
//! carries — a caller that cannot reach a feature is refused 403
//! `AccessDeniedException` whatever filters, page token or keys travel with the
//! request, and the handler's refusals of the request's CONTENT (400
//! `ValidationException`) are reachable only once the gate has let the caller
//! through. Because the decision is shared, the read and the write of one
//! feature take it in the same place and cannot disagree about it.
//!
//! The rows span what the rule generalises over: which operation asks (the read
//! and the write), which organization-wide feature it names (every member of
//! `state::ORGANIZATION_SCOPED_FEATURES`, the read-only history feature among
//! them), the caller's organization standing (none, an organization another
//! account manages, one the caller manages) and WHICH refusal of the request's
//! content it would otherwise have earned (a filter name the service does not
//! support in four spellings, a page token nothing issued, both at once, one key
//! named twice). Every row is asserted in both worlds, so a vacuous row — one
//! whose request is not refused at all once the caller reaches the feature —
//! fails the test.
//!
//! The READ's rows are asserted on the value the handler returns, called
//! directly with a typed input: a filter name outside the one value
//! `BillingFeatureFilterName` declares is refused by the boundary validator
//! before any handler runs, so the handler's own ordering of its own refusals is
//! observable only this side of that validator — the way
//! `service-com-amazonaws-aiops-aiops`'s `page_token_refusal_is_modelled` suite
//! observes a handler's refusal. The rows a request can carry past the boundary
//! (the page token, the write's duplicate key) are driven over the awsJson1_0
//! wire as well.
//!
//! The control is the feature whose preferences belong to one Reserved Instance
//! or Savings Plan: every caller reaches it, so its own required-filter refusal
//! still answers 400, which is what says the gate moved ahead of that validation
//! rather than past it.
//!
//! The harness (`call`, `error_code`, …) is the one `billing_views.rs` owns; the
//! gate's own per-feature decision and its message are pinned in
//! `billing_feature_access.rs`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_billing_awsbilling as billing;

use billing::ops::get_billing_preferences::GetBillingPreferences;
use billing::ops::types::{BillingFeatureFilter, GetBillingPreferencesInput};
use billing::state::ORGANIZATION_SCOPED_FEATURES;

// The feature-level constants this suite shares with the gate's own suite:
// `billing_feature_access.rs` derives them from the model and already exports
// them, so both suites span the same features and keys by construction.
use crate::billing_feature_access::{BENEFIT_FEATURE, BENEFIT_IDENTIFIER, PLAIN_KEY};
use crate::billing_views::{
    call, error_code, set_organization_management_account, standalone_emulator_with_engine,
    ACCOUNT_ID,
};

/// An account that is not the one these requests authenticate as — the
/// management account of the organization in the world where the caller manages
/// none.
const OTHER_ACCOUNT: &str = "111111111111";

/// A value inside the modelled `PageToken` (len 1..4095, pattern
/// `^[-a-zA-Z0-9+=/_]+$`) that no page of this service ever minted, so the walk
/// refuses it — once the gate has let the caller through.
const UNISSUED_TOKEN: &str = "aGVsbG8-dGhlcmU_";

/// The organization standings that leave an `ORGANIZATION_SCOPED_FEATURES`
/// feature out of the caller's reach: no organization at all — how a fresh
/// emulator stands up — and one another account manages.
const UNREACHABLE_STANDINGS: &[Option<&str>] = &[None, Some(OTHER_ACCOUNT)];

/// Every organization standing the rows below span, the one that reaches the
/// gated features included.
const STANDINGS: &[Option<&str>] = &[None, Some(OTHER_ACCOUNT), Some(ACCOUNT_ID)];

/// The modeled refusal of a caller that cannot reach the feature: HTTP 403 and
/// the shape the model declares for it.
const DENIED: (u16, &str) = (403, "AccessDeniedException");

/// The modeled refusal of a request whose content the handler rejects: HTTP 400
/// and the shape the model declares for it.
const REFUSED: (u16, &str) = (400, "ValidationException");

/// One emulator: the shared engine, the service mounted on a router (for the
/// callback a handler is given, and for the wire leg of each row) and the
/// request metadata a handler is called with.
struct Harness {
    engine: Arc<engine::InMemoryEngine>,
    service: billing::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Harness {
    /// A fresh emulator standing in the world `standing` describes: `None` is an
    /// account in no organization, `Some(account)` an organization that account
    /// manages.
    fn new(standing: Option<&str>) -> Self {
        let (router, engine) = standalone_emulator_with_engine();
        set_organization_management_account(&engine, standing);
        Self {
            service: billing::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts: request_parts(),
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// The read as the HANDLER answers it, reported as the (status, shape) pair
    /// of its refusal — `None` when the request was served.
    async fn read(&self, input: GetBillingPreferencesInput) -> Option<(u16, &'static str)> {
        GetBillingPreferences::new(Arc::clone(&self.engine))
            .handle(input, &self.ctx())
            .await
            .err()
            .map(|failed| (failed.http_status(), failed.shape_name()))
    }

    /// One call over the awsJson1_0 wire, as the same pair, paired with the body
    /// for the assertion message.
    async fn over_the_wire(&self, operation: &str, body: &Value) -> ((u16, String), Value) {
        let (status, answer) = call(&self.router, operation, body).await;
        ((status, error_code(&answer)), answer)
    }
}

/// The request metadata a handler called directly is given: the same POST an
/// awsJson1_0 client sends, so the handler reads its Region and headers off a
/// request that really could have reached it.
fn request_parts() -> http::request::Parts {
    http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", "AWSBilling.GetBillingPreferences")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/billing/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(())
        .expect("a well-formed request")
        .into_parts()
        .0
}

/// A read of `feature` whose `filters` carry one filter.
fn read_with_filter(
    feature: &str,
    name: Option<&str>,
    values: &[&str],
) -> GetBillingPreferencesInput {
    GetBillingPreferencesInput {
        features: vec![feature.to_string()],
        filters: Some(vec![BillingFeatureFilter {
            name: name.map(str::to_string),
            value: Some(values.iter().map(|value| value.to_string()).collect()),
        }]),
        ..Default::default()
    }
}

/// Every `GetBillingPreferences` request for `feature` that a caller WHICH
/// REACHES the feature is refused 400 `ValidationException` for, one row per way
/// the handler refuses what the request CARRIES.
fn refused_reads(feature: &str) -> Vec<(String, GetBillingPreferencesInput)> {
    // A filter name outside the one value `BillingFeatureFilterName` declares,
    // in the spellings a client gets wrong: a name of its own, the declared value
    // in another case, a plural of it, and no name text at all.
    let mut rows: Vec<(String, GetBillingPreferencesInput)> =
        ["BOGUS", "preference_key", "PREFERENCE_KEYS", ""]
            .iter()
            .map(|name| {
                (
                    format!("{feature} with the filter name {name:?}"),
                    read_with_filter(feature, Some(name), &[PLAIN_KEY]),
                )
            })
            .collect();
    rows.push((
        format!("{feature} with a page token nothing issued"),
        GetBillingPreferencesInput {
            features: vec![feature.to_string()],
            next_token: Some(UNISSUED_TOKEN.to_string()),
            ..Default::default()
        },
    ));
    rows.push((
        format!("{feature} with an unsupported filter name and an unissued page token"),
        GetBillingPreferencesInput {
            next_token: Some(UNISSUED_TOKEN.to_string()),
            ..read_with_filter(feature, Some("BOGUS"), &[PLAIN_KEY])
        },
    ));
    rows
}

/// An `UpdateBillingPreferences` request for `feature` that a caller WHICH
/// REACHES the feature is refused 400 `ValidationException` for.
///
/// One key named twice: "All keys in a single request … must not be duplicated"
/// (`smithy_query(query="doc", shape="UpdateBillingPreferencesRequest",
/// member="billingPreferencesPerKey")`) — a refusal of the request's content,
/// and for a history feature the read-only refusal of the feature itself; both
/// sit behind the gate.
fn refused_write(feature: &str) -> (String, Value) {
    (
        format!("{feature} with one key named twice"),
        json!({
            "feature": feature,
            "billingPreferencesPerKey": [
                { "key": PLAIN_KEY, "value": "ENABLED" },
                { "key": PLAIN_KEY, "value": "DISABLED" },
            ],
        }),
    )
}

#[tokio::test]
async fn the_read_gate_precedes_every_refusal_of_the_requests_content() {
    // Every organization-wide feature, every standing that leaves it out of
    // reach, every way the handler refuses the request's content: the answer is
    // the 403 — and the SAME request earns the 400 once the caller manages an
    // organization, so each row is about the ORDER of the two decisions rather
    // than about one of them being unreachable.
    for feature in ORGANIZATION_SCOPED_FEATURES {
        for (case, input) in refused_reads(feature) {
            for standing in UNREACHABLE_STANDINGS {
                let harness = Harness::new(*standing);
                let answered = harness.read(input.clone()).await;
                assert_eq!(
                    answered,
                    Some(DENIED),
                    "case {case:?}, organization managed by {standing:?}: expected the access \
                     refusal, got {answered:?}"
                );
            }

            let harness = Harness::new(Some(ACCOUNT_ID));
            let answered = harness.read(input).await;
            assert_eq!(
                answered,
                Some(REFUSED),
                "case {case:?}: once the caller reaches the feature the request's own content \
                 is refused, got {answered:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_read_gate_precedes_the_page_token_refusal_over_the_wire() {
    // The one refused read a client can get past the boundary validator, driven
    // as a client drives it: the token is refused only once the caller reaches
    // the feature.
    for feature in ORGANIZATION_SCOPED_FEATURES {
        let body = json!({ "features": [feature], "nextToken": UNISSUED_TOKEN });
        for standing in STANDINGS {
            let harness = Harness::new(*standing);
            let expected = if *standing == Some(ACCOUNT_ID) {
                REFUSED
            } else {
                DENIED
            };
            let (answered, answer) = harness.over_the_wire("GetBillingPreferences", &body).await;
            assert_eq!(
                (answered.0, answered.1.as_str()),
                expected,
                "case {feature:?}, organization managed by {standing:?}: expected \
                 {expected:?}, got {answered:?} {answer:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_write_gate_precedes_every_refusal_of_the_requests_content() {
    // The sibling writer takes the same shared decision, so the same rule holds
    // for it: a feature out of reach is the 403, and the identical request is the
    // 400 once the caller reaches the feature.
    for feature in ORGANIZATION_SCOPED_FEATURES {
        let (case, body) = refused_write(feature);
        for standing in STANDINGS {
            let harness = Harness::new(*standing);
            let expected = if *standing == Some(ACCOUNT_ID) {
                REFUSED
            } else {
                DENIED
            };
            let (answered, answer) = harness
                .over_the_wire("UpdateBillingPreferences", &body)
                .await;
            assert_eq!(
                (answered.0, answered.1.as_str()),
                expected,
                "case {case:?}, organization managed by {standing:?}: expected {expected:?}, \
                 got {answered:?} {answer:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_read_and_the_write_of_one_feature_answer_the_same_refusal() {
    // The decision is shared, so for one feature in one world the read and the
    // write never disagree about WHETHER the caller was let through: both answer
    // the access refusal, or both answer their own refusal of the request.
    for feature in ORGANIZATION_SCOPED_FEATURES {
        for standing in STANDINGS {
            let harness = Harness::new(*standing);
            let read = harness
                .read(read_with_filter(feature, Some("BOGUS"), &[PLAIN_KEY]))
                .await;
            let (_, write_body) = refused_write(feature);
            let (written, answer) = harness
                .over_the_wire("UpdateBillingPreferences", &write_body)
                .await;
            assert_eq!(
                read,
                Some((written.0, written.1.as_str())),
                "case {feature:?}, organization managed by {standing:?}: the read answered \
                 {read:?} and the write answered {written:?} {answer:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_feature_every_caller_reaches_still_meets_its_own_filter_rule() {
    // The control: the gate moved AHEAD of the filter validation, not past it.
    // This feature is outside the organization-wide set, so the gate lets every
    // caller through and the request's content is judged exactly as the model
    // states — the required benefit filter is still refused 400 when the request
    // names no benefit, and a request that names one is answered.
    for standing in STANDINGS {
        let harness = Harness::new(*standing);
        let case = format!("{BENEFIT_FEATURE}, organization managed by {standing:?}");

        for (shape, body) in [
            ("no filter at all", json!({ "features": [BENEFIT_FEATURE] })),
            (
                "a value identifying no benefit",
                json!({
                    "features": [BENEFIT_FEATURE],
                    "filters": [{ "name": "PREFERENCE_KEY", "value": [PLAIN_KEY] }],
                }),
            ),
            (
                "two values naming two benefits",
                json!({
                    "features": [BENEFIT_FEATURE],
                    "filters": [{
                        "name": "PREFERENCE_KEY",
                        "value": [BENEFIT_IDENTIFIER, "benefit/sp/BBB"],
                    }],
                }),
            ),
        ] {
            let (answered, answer) = harness.over_the_wire("GetBillingPreferences", &body).await;
            assert_eq!(
                (answered.0, answered.1.as_str()),
                REFUSED,
                "case {case:?}, {shape}: expected {REFUSED:?}, got {answered:?} {answer:?}"
            );
        }

        let (answered, answer) = harness
            .over_the_wire(
                "GetBillingPreferences",
                &json!({
                    "features": [BENEFIT_FEATURE],
                    "filters": [{ "name": "PREFERENCE_KEY", "value": [BENEFIT_IDENTIFIER] }],
                }),
            )
            .await;
        assert_eq!(
            (answered.0, answer["billingPreferences"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a request naming one benefit is answered, got {answered:?} {answer:?}"
        );
    }
}
