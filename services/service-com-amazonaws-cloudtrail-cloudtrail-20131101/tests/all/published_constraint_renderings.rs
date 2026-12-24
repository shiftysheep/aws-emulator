// SPDX-License-Identifier: CC0-1.0

//! What a CloudTrail constraint refusal STATES, over the renderings that are the service's
//! own rather than the framework's: the regular expression a `@pattern` clause quotes, the
//! order an enumerated type's value set is listed in, the member a constraint broken by one
//! of a MAP's values is stated at, and the refusal an unreadable `ResourceArn` takes ahead
//! of every other constraint the request broke.
//!
//! The rules under test, each grounded in this service's Smithy model and in the recorded
//! answers the emulator is measured against:
//!
//! * a `@pattern` clause quotes the expression this service PUBLISHES for the member's
//!   shape. That is the model's own text — the whole-value `^`…`$` pair included — bar the
//!   expressions this API publishes without that pair (`src/service.rs::PUBLISHED_UNANCHORED`),
//!   of which `AccountId`'s is the one the recordings name. One API publishes both forms, so
//!   the rows below span both and several shapes of each;
//! * a clause about a value outside an enumerated type lists that type's values SORTED,
//!   whatever order the model declares them in;
//! * a constraint broken by one of a map's VALUES is stated at the MAP MEMBER, carrying the
//!   value shape's whole declared constraint set in brackets — not at the entry the caller's
//!   key names, and not with the single bound that entry broke;
//! * a resource-policy operation judges the `ResourceArn` it was given before the policy
//!   document: an ARN this service cannot read is the modelled
//!   `ResourceARNNotValidException` even when another member of the request is outside its
//!   own modelled bound, while the member's OWN bounds stay in the validation envelope.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness, so what is
//! asserted is what a client sees: the HTTP status, the error code and the message.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    INSIGHTS_METRIC_DATA_TYPE_VALUES, INSIGHT_TYPE_VALUES, LIST_INSIGHTS_DATA_TYPE_VALUES,
    MAX_EVENT_SIZE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::{
    self, EventDataStoreRecord, EventDataStoreState,
};

use super::emulator::{Emulator, HOME_REGION};

/// The code and status this service answers an input-constraint violation with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The account every emulator ARN carries.
const ACCOUNT: &str = "000000000000";

/// The envelope one violation is stated under.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// RULE: a `@pattern` clause quotes the expression the service publishes for the member's
/// shape — the model's own text, bar the one expression the recordings show published
/// without the whole-value pair the model wrote around it.
///
/// The rows span both forms over several shapes and operations: the `AccountId` expression
/// on the operation whose refusal is recorded and on a second operation that targets the
/// same shape (so the form belongs to the SHAPE, not the member), and three expressions
/// quoted as declared on three other operations.
#[tokio::test]
async fn a_pattern_clause_quotes_the_published_expression() {
    let emulator = Emulator::new();

    // (case, operation, request, member path, the expression the clause states). The model
    // text of each shape is in the comment beside the row
    // (`smithy_query(query="shape", shape="<Shape>")`).
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            // RECORDED: `AccountId` is `^\d+$` in the model and `\d+` in the refusal.
            "the account id of the recorded refusal",
            "DeregisterOrganizationDelegatedAdmin",
            json!({"DelegatedAdminAccountId": "abcdefghijkl"}),
            "delegatedAdminAccountId",
            r"\d+",
        ),
        (
            // The same shape on another operation: what is published belongs to the shape.
            "the same shape on the registering operation",
            "RegisterOrganizationDelegatedAdmin",
            json!({"MemberAccountId": "not-digits!!"}),
            "memberAccountId",
            r"\d+",
        ),
        (
            // RECORDED: `ErrorCode` is quoted with its pair.
            "an error code outside its expression",
            "ListInsightsMetricData",
            json!({
                "EventSource": "s3.amazonaws.com",
                "EventName": "PutObject",
                "InsightType": "ApiErrorRateInsight",
                "ErrorCode": "Access!Denied",
            }),
            "errorCode",
            r"^[\w\d\s_.,\-:\[\]]+$",
        ),
        (
            // RECORDED: `ResourceArn` is quoted with its pair as well.
            "an Insights source outside the ARN expression",
            "ListInsightsData",
            json!({"InsightSource": "a trail arn with spaces", "DataType": "InsightsEvents"}),
            "insightSource",
            r"^[a-zA-Z0-9._/\-:]+$",
        ),
        (
            // `UUID`, an expression no recording names: quoted as the model writes it.
            "an import id outside its expression",
            "StopImport",
            json!({"ImportId": "0F0F0F0F-1A2B-3C4D-5E6F-7A8B9C0D1E2F"}),
            "importId",
            r"^[a-f0-9\-]+$",
        ),
    ];

    for (case, operation, request, path, expression) in &rows {
        let reply = emulator.call(operation, request).await;
        reply.expect_error(case, 400, VALIDATION_EXCEPTION);
        let expected = one_error(&format!(
            "Value at '{path}' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: {expression}"
        ));
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// RULE: a clause about a value outside an enumerated type lists that type's values sorted,
/// whatever order the model declares them in.
///
/// Each row's expected set is the generated value list of the model's own enum, which this
/// service's code generator emits sorted — so a value an enum gains cannot leave a row
/// asserting a stale set. `MaxEventSize` is the row that PROVES the order is not the model's
/// own: the model declares it `Standard, Large` and the recorded refusal states
/// `[Large, Standard]`, which the literal below pins.
#[tokio::test]
async fn an_enum_clause_lists_the_value_set_sorted() {
    let emulator = Emulator::new();
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": "enum-order", "S3BucketName": "bucket-enum-order"}),
        )
        .await
        .expect_ok("CreateTrail enum-order");

    // (case, operation, request, member path, the value set the clause lists)
    let rows: Vec<(&str, &str, Value, &str, &[&str])> = vec![
        (
            // RECORDED: the model declares `Standard, Large`.
            "a MaxEventSize outside its enum",
            "PutEventConfiguration",
            json!({"TrailName": "enum-order", "MaxEventSize": "Huge"}),
            "maxEventSize",
            MAX_EVENT_SIZE_VALUES,
        ),
        (
            "an InsightType outside its enum",
            "ListInsightsMetricData",
            json!({
                "EventSource": "s3.amazonaws.com",
                "EventName": "PutObject",
                "InsightType": "ApiLatencyInsight",
            }),
            "insightType",
            INSIGHT_TYPE_VALUES,
        ),
        (
            "a metric DataType outside its enum",
            "ListInsightsMetricData",
            json!({
                "EventSource": "s3.amazonaws.com",
                "EventName": "PutObject",
                "InsightType": INSIGHT_TYPE_VALUES[0],
                "DataType": "FillWithOnes",
            }),
            "dataType",
            INSIGHTS_METRIC_DATA_TYPE_VALUES,
        ),
        (
            "a single-valued enum states its one value",
            "ListInsightsData",
            json!({
                "InsightSource": format!("arn:aws:cloudtrail:{HOME_REGION}:{ACCOUNT}:trail/enum-order"),
                "DataType": "NotAValidType",
            }),
            "dataType",
            LIST_INSIGHTS_DATA_TYPE_VALUES,
        ),
    ];

    for (case, operation, request, path, declared) in &rows {
        let mut sorted: Vec<&str> = declared.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            &sorted, declared,
            "case {case}: the generated value list is the sorted set this row expects"
        );
        let reply = emulator.call(operation, request).await;
        reply.expect_error(case, 400, VALIDATION_EXCEPTION);
        let expected = one_error(&format!(
            "Value at '{path}' failed to satisfy constraint: Member must satisfy enum value \
             set: [{}]",
            sorted.join(", ")
        ));
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }

    // The recorded sentence, written out: `MaxEventSize` is declared `Standard, Large` and
    // stated the other way round, so the order is the clause's own and not the model's.
    let reply = emulator
        .call(
            "PutEventConfiguration",
            &json!({"TrailName": "enum-order", "MaxEventSize": "Huge"}),
        )
        .await;
    assert_eq!(
        reply.message(),
        "1 validation error detected: Value at 'maxEventSize' failed to satisfy constraint: \
         Member must satisfy enum value set: [Large, Standard]",
        "case the recorded MaxEventSize refusal: got {:?}",
        reply.message()
    );
}

/// RULE: a constraint broken by one of a MAP's values is stated at the map MEMBER, carrying
/// the value shape's whole declared constraint set in brackets.
///
/// `ListInsightsDataDimensions` is a map whose value shape `ListInsightsDataDimensionValue`
/// is `@length 1..2000` (`smithy_query(query="shape",
/// shape="ListInsightsDataDimensions")`), so both bounds are bracketed however the entry
/// broke one of them. The rows vary what the rule generalises over — which bound is broken,
/// and which key carried the value — and the accepted rows sit ON each published bound, so
/// the refusals are about the values outside them.
#[tokio::test]
async fn a_map_value_clause_is_stated_at_the_map_member() {
    let emulator = Emulator::new();
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": "dimension-values", "S3BucketName": "bucket-dimension-values"}),
        )
        .await
        .expect_ok("CreateTrail dimension-values");
    let source = format!("arn:aws:cloudtrail:{HOME_REGION}:{ACCOUNT}:trail/dimension-values");

    /// The published bounds of the map's value shape.
    const VALUE_MIN_LEN: usize = 1;
    /// See [`VALUE_MIN_LEN`].
    const VALUE_MAX_LEN: usize = 2000;

    let bundled = one_error(
        "Value at 'dimensions' failed to satisfy constraint: Map value must satisfy \
         constraint: [Member must have length less than or equal to 2000, Member must have \
         length greater than or equal to 1]",
    );

    // (case, the key the entry is written under, the value it carries)
    let refused: Vec<(&str, &str, String)> = vec![
        (
            // RECORDED: one character past the maximum, under the key the recording used.
            "one character past the maximum",
            "EventName",
            "z".repeat(VALUE_MAX_LEN + 1),
        ),
        (
            "far past the maximum, under another key",
            "EventSource",
            "z".repeat(VALUE_MAX_LEN * 2),
        ),
        (
            "empty: one character below the minimum",
            "EventId",
            String::new(),
        ),
    ];

    for (case, key, value) in &refused {
        let reply = emulator
            .call(
                "ListInsightsData",
                &json!({
                    "InsightSource": source,
                    "DataType": "InsightsEvents",
                    "Dimensions": {*key: value},
                }),
            )
            .await;
        reply.expect_error(case, 400, VALIDATION_EXCEPTION);
        assert_eq!(
            reply.message(),
            bundled,
            "case {case}: expected the clause stated at the map member, got {:?}",
            reply.message()
        );
        assert!(
            !reply.message().contains(key),
            "case {case}: the clause names the map and not the entry's key, got {:?}",
            reply.message()
        );
    }

    // (case, the key, a value ON a published bound) — admitted, so the rows above are about
    // the values outside the bounds and not about the member.
    let accepted: Vec<(&str, &str, String)> = vec![
        ("exactly the maximum", "EventName", "z".repeat(VALUE_MAX_LEN)),
        ("exactly the minimum", "EventId", "z".repeat(VALUE_MIN_LEN)),
    ];

    for (case, key, value) in &accepted {
        let reply = emulator
            .call(
                "ListInsightsData",
                &json!({
                    "InsightSource": source,
                    "DataType": "InsightsEvents",
                    "Dimensions": {*key: value},
                }),
            )
            .await;
        reply.expect_ok(case);
    }

    // The clause is stated at the MEMBER, so two entries that break the same value
    // constraint state ONE clause and are counted once — the member is named once however
    // many entries the walk reported. (Two entries also break the map's own `@length 1..1`,
    // which is a clause of its own, so the envelope carries two in all.)
    let case = "two entries breaking the same value bound";
    let reply = emulator
        .call(
            "ListInsightsData",
            &json!({
                "InsightSource": source,
                "DataType": "InsightsEvents",
                "Dimensions": {
                    "EventName": "z".repeat(VALUE_MAX_LEN + 1),
                    "EventSource": "z".repeat(VALUE_MAX_LEN + 1),
                },
            }),
        )
        .await;
    reply.expect_error(case, 400, VALIDATION_EXCEPTION);
    let stated = reply.message();
    let bundled_clause = bundled
        .strip_prefix("1 validation error detected: ")
        .expect("the envelope this suite built states one clause");
    assert_eq!(
        stated.matches(bundled_clause).count(),
        1,
        "case {case}: the map's clause is stated once, got {stated:?}"
    );
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "case {case}: expected the map's own bound beside that one clause, got {stated:?}"
    );
}

/// RULE: a resource-policy operation judges the `ResourceArn` it was given before the policy
/// document — an ARN this service cannot read is the modelled `ResourceARNNotValidException`
/// even when another member of the request is outside its own modelled bound — while the
/// `ResourceArn` member's OWN bounds stay in the validation envelope.
///
/// The rows vary what the rule generalises over: whether the ARN can be read, and whether
/// the document is inside its modelled `@length` — plus the row that pins the member's own
/// bound, which the recorded answers state as a validation error.
#[tokio::test]
async fn an_unreadable_resource_arn_is_refused_before_the_policy_document() {
    let emulator = Emulator::new();

    // A channel whose id CloudTrail minted, reached the way a client reaches one: the
    // channel its own create returned.
    let store = {
        let state = emulator.state();
        let mut held = state.lock();
        let id = "0000a1b2-0000-4000-8000-000000000000".to_string();
        held.event_data_stores.insert(
            id.clone(),
            EventDataStoreRecord {
                id: id.clone(),
                name: "policy-order-store".to_string(),
                region: HOME_REGION.to_string(),
                status: EventDataStoreState::Enabled,
                ..EventDataStoreRecord::default()
            },
        );
        state::event_data_store_arn(HOME_REGION, &id)
    };
    let created = emulator
        .call(
            "CreateChannel",
            &json!({
                "Name": "policy-order-channel",
                "Source": "Custom",
                "Destinations": [{"Type": "EVENT_DATA_STORE", "Location": store}],
            }),
        )
        .await;
    let minted = created
        .expect_ok("CreateChannel policy-order-channel")
        .get("ChannelArn")
        .and_then(Value::as_str)
        .expect("CreateChannel reported a channel ARN")
        .to_string();

    // An ARN inside the member's modelled bounds whose channel id CloudTrail could never
    // have minted, so the service cannot read it.
    let unreadable =
        format!("arn:aws:cloudtrail:{HOME_REGION}:{ACCOUNT}:channel/not-a-minted-channel-id");
    let arn_invalid = format!("The ARN {unreadable} is invalid.");

    // (case, the ResourceArn, the ResourcePolicy, the code, the message)
    let rows: Vec<(&str, String, String, &str, String)> = vec![
        (
            // RECORDED: the document is past the modelled maximum AND the ARN cannot be
            // read; the ARN is what the refusal is about.
            "an unreadable ARN beside a document past the modelled maximum",
            unreadable.clone(),
            padded_policy(POLICY_MAX_LEN + 1),
            "ResourceARNNotValidException",
            arn_invalid.clone(),
        ),
        (
            "the same ARN with a document the model admits",
            unreadable.clone(),
            padded_policy(1_024),
            "ResourceARNNotValidException",
            arn_invalid.clone(),
        ),
        (
            // Once the ARN reads, the document is judged — so the ordering is an ordering
            // and not a document the service stopped checking.
            "a readable ARN beside a document past the modelled maximum",
            minted.clone(),
            padded_policy(POLICY_MAX_LEN + 1),
            VALIDATION_EXCEPTION,
            one_error(
                "Value at 'resourcePolicy' failed to satisfy constraint: Member must have \
                 length less than or equal to 8192",
            ),
        ),
        (
            // RECORDED: the member's OWN bound is a validation error, not an unreadable ARN.
            "an ARN past the member's own modelled maximum",
            format!("{unreadable}{}", "x".repeat(257 - unreadable.len())),
            padded_policy(1_024),
            VALIDATION_EXCEPTION,
            one_error(
                "Value at 'resourceArn' failed to satisfy constraint: Member must have \
                 length less than or equal to 256",
            ),
        ),
    ];

    for (case, resource_arn, policy, code, message) in &rows {
        let reply = emulator
            .call(
                "PutResourcePolicy",
                &json!({"ResourceArn": resource_arn, "ResourcePolicy": policy}),
            )
            .await;
        reply.expect_error(case, 400, code);
        assert_eq!(
            reply.message(),
            message,
            "case {case}: expected {message:?}, got {:?}",
            reply.message()
        );
    }

    // The readable channel takes the document the model admits, so the refusals above are
    // about what they say they are.
    emulator
        .call(
            "PutResourcePolicy",
            &json!({"ResourceArn": minted, "ResourcePolicy": padded_policy(1_024)}),
        )
        .await
        .expect_ok("a readable ARN with a document the model admits");
}

/// The published `@length` maximum of `ResourcePolicy` (`smithy_query(query="shape",
/// shape="ResourcePolicy")`: a string of 1..8192 characters).
const POLICY_MAX_LEN: usize = 8192;

/// A VALID policy document of exactly `len` characters, padded through its statement id, so
/// a row can sit on — or one past — a published length bound without stopping being a
/// policy.
fn padded_policy(len: usize) -> String {
    let document = |padding: usize| {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "A".repeat(padding),
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                "Action": "cloudtrail:GetResourcePolicy",
            }],
        })
        .to_string()
    };
    let unpadded = document(0).len();
    assert!(
        len >= unpadded,
        "a document of {len} character(s) cannot state what a policy states ({unpadded} \
         characters before any padding)"
    );
    let padded = document(len - unpadded);
    assert_eq!(
        padded.len(),
        len,
        "padding produced {} character(s), not {len}",
        padded.len()
    );
    padded
}
