// SPDX-License-Identifier: CC0-1.0

//! How this service states a constraint one ELEMENT of a collection broke, end to end over
//! the awsJson1_0 wire.
//!
//! One rule, over a table that spans the class of requests it generalises over: a constraint
//! broken by a collection's element is stated at the COLLECTION MEMBER — the member path the
//! caller sent, with no element position and no collection step in it — and the requirement is
//! EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]` in the order a clause states them. So one element
//! breaking two of its shape's constraints, and two offending elements of one collection, are
//! ONE validation error about one member the model declares: the envelope counts members a
//! request got wrong, and `fieldList` carries one entry per clause whose `name` is the member
//! that clause names.
//!
//! A constraint on the collection ITSELF (its own `@length`) and one on a scalar member keep
//! their own single requirement, which the second test pins — the nesting is what an ELEMENT's
//! constraint earns, not what every refusal reads like.
//!
//! The harness (`call`, `emulator`, …) is the one `billing_views.rs` owns, and `message` is
//! `rejection_fidelity.rs`'s.

use serde_json::{json, Value};

use crate::billing_views::{call, emulator, error_code, PRIMARY_ARN};
use crate::rejection_fidelity::message;

/// Every requirement `Values`' element shape (`Value`: `@length(0, 1024)`, `@pattern`) declares,
/// as a clause nests them. Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#Values")`.
const VALUES_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length less \
                                  than or equal to 1024, Member must have length greater than \
                                  or equal to 0, Member must satisfy regular expression \
                                  pattern: [\\S\\s]*]";

/// Every requirement `BillingFeatureFilterValues`' element shape declares (`@length(1, 100)`,
/// `@pattern`). Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#BillingFeatureFilterValues")`.
const FILTER_VALUE_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have \
                                        length less than or equal to 100, Member must have \
                                        length greater than or equal to 1, Member must satisfy \
                                        regular expression pattern: [a-zA-Z0-9-/]+]";

/// Every requirement `ResourceTagKeyList`' element shape declares (`ResourceTagKey`:
/// `@length(1, 128)`). Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#ResourceTagKeyList")`.
const TAG_KEY_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length \
                                   less than or equal to 128, Member must have length greater \
                                   than or equal to 1]";

/// `BillingFeature`'s admissible values, in the order this service lists them — the order the
/// table holding them is walked, not the order the model declares them in. Source:
/// `smithy_query(query="shape", shape="com.amazonaws.billing#BillingFeature")` for the members.
const BILLING_FEATURE_VALUE_SET: &str = "CREDIT_PREFERENCE_OPTIONS, RI_SHARING_HISTORY, \
                                         CREDIT_SHARING_HISTORY, RI_SHARING, CREDIT_SHARING, \
                                         BENEFIT_LEVEL_SHARING, BILLING_ALERTS, \
                                         CREDIT_LEVEL_SHARING";

/// A `ResourceArn` naming a billing view of the emulated account, as `UntagResource` takes one.
const RESOURCE_ARN: &str = PRIMARY_ARN;

/// The whole message a refusal of one member states.
fn stated_message(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The `fieldList` entry beside it: the member, and the rule it broke with the value's place
/// in front of it rather than the value.
///
/// The entries are compared by those two members alone, because every entry of this surface
/// also carries the backend-type discriminator `refusal_field_discriminator.rs` pins.
fn stated_field(member: &str, requirement: &str) -> (String, String) {
    (
        member.to_string(),
        format!("Value [redacted] failed to satisfy constraint: {requirement}"),
    )
}

/// The `name` and `message` of every `fieldList` entry a refusal carries.
fn stated_fields(body: &Value) -> Vec<(String, String)> {
    body["fieldList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["name"].as_str().unwrap_or_default().to_string(),
                        entry["message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn an_element_constraint_is_stated_at_the_collection_with_the_whole_set() {
    let router = emulator();

    let over_long_value = "v".repeat(1025);
    let other_over_long_value = "w".repeat(2048);
    let over_long_tag_key = "k".repeat(129);
    let feature_element_set = format!(
        "Member must satisfy constraint: [Member must satisfy enum value set: \
         [{BILLING_FEATURE_VALUE_SET}]]"
    );

    // (case, operation, request, the member the refusal names, the requirement it states)
    //
    // The rows span the depth the collection is declared at (an input's own member, a member of
    // a structure the input nests, a member of a structure a LIST of the input nests), the
    // constraint class the element broke (a length ceiling, a length floor, an expression, an
    // enumerated value set), how MANY of the element shape's constraints one value broke, and
    // how many elements of one collection were at fault.
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a cost-category value over its element length ceiling",
            "CreateBillingView",
            json!({
                "name": "fine",
                "sourceViews": [PRIMARY_ARN],
                "dataFilterExpression": {
                    "costCategories": { "key": "department", "values": [over_long_value.clone()] }
                },
            }),
            "dataFilterExpression.costCategories.values",
            VALUES_ELEMENT_SET,
        ),
        (
            "a tag value of the same expression, at a later position",
            "CreateBillingView",
            json!({
                "name": "fine",
                "sourceViews": [PRIMARY_ARN],
                "dataFilterExpression": {
                    "tags": { "key": "env", "values": ["prod", over_long_value.clone()] }
                },
            }),
            "dataFilterExpression.tags.values",
            VALUES_ELEMENT_SET,
        ),
        (
            "two offending values of one collection",
            "CreateBillingView",
            json!({
                "name": "fine",
                "sourceViews": [PRIMARY_ARN],
                "dataFilterExpression": {
                    "costCategories": {
                        "key": "department",
                        "values": [over_long_value.clone(), other_over_long_value.clone()],
                    }
                },
            }),
            "dataFilterExpression.costCategories.values",
            VALUES_ELEMENT_SET,
        ),
        (
            "a preference-filter value outside its charset",
            "GetBillingPreferences",
            json!({
                "features": ["BILLING_ALERTS"],
                "filters": [{ "name": "PREFERENCE_KEY", "value": ["not a key!"] }],
            }),
            "filters.1.member.value",
            FILTER_VALUE_ELEMENT_SET,
        ),
        (
            "a preference-filter value under its length floor AND outside its charset",
            "GetBillingPreferences",
            json!({
                "features": ["BILLING_ALERTS"],
                "filters": [{ "name": "PREFERENCE_KEY", "value": [""] }],
            }),
            "filters.1.member.value",
            FILTER_VALUE_ELEMENT_SET,
        ),
        (
            "a tag key over its element length ceiling",
            "UntagResource",
            json!({ "resourceArn": RESOURCE_ARN, "resourceTagKeys": [over_long_tag_key.clone()] }),
            "resourceTagKeys",
            TAG_KEY_ELEMENT_SET,
        ),
        (
            "a tag key under its element length floor",
            "UntagResource",
            json!({ "resourceArn": RESOURCE_ARN, "resourceTagKeys": ["team", ""] }),
            "resourceTagKeys",
            TAG_KEY_ELEMENT_SET,
        ),
        (
            "a feature outside the enumerated set the element shape declares",
            "GetBillingPreferences",
            json!({ "features": ["NOT_A_FEATURE"] }),
            "features",
            &feature_element_set,
        ),
    ];

    for (case, operation, request, member, requirement) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {body:?}"
        );
        let stated = message(&body);
        let expected = stated_message(member, requirement);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            (body["reason"].as_str(), stated_fields(&body)),
            (
                Some("fieldValidationFailed"),
                vec![stated_field(member, requirement)]
            ),
            "case {case:?}: expected one fieldList entry naming {member:?}, got {body:?}"
        );
        assert!(
            !stated.contains('^') && !stated.contains('$'),
            "case {case:?}: a stated pattern carries no ^/$ anchors, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn an_enumerated_member_states_the_value_set_this_service_publishes() {
    let router = emulator();

    // (case, operation, request, the member the refusal names)
    //
    // An enumerated MEMBER states the set as its own requirement, with no nesting: the bracketed
    // set is what an element of a collection earns, and the ORDER is the same either way.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a feature no preference update admits",
            "UpdateBillingPreferences",
            json!({
                "feature": "NOT_A_FEATURE",
                "billingPreferencesPerKey": [{ "key": "open-sharing", "value": "ENABLED" }],
            }),
        ),
        (
            "a feature spelled in the wrong case",
            "UpdateBillingPreferences",
            json!({
                "feature": "ri_sharing",
                "billingPreferencesPerKey": [{ "key": "open-sharing", "value": "ENABLED" }],
            }),
        ),
    ];

    let requirement =
        format!("Member must satisfy enum value set: [{BILLING_FEATURE_VALUE_SET}]");
    for (case, operation, request) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {body:?}"
        );
        let stated = message(&body);
        let expected = stated_message("feature", &requirement);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            stated_fields(&body),
            vec![stated_field("feature", &requirement)],
            "case {case:?}: expected one fieldList entry naming the feature, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_constraint_on_the_collection_itself_states_its_own_requirement() {
    let router = emulator();

    // (case, operation, request, the member the refusal names, the requirement it states)
    //
    // The other side of the rule: a bound on the COLLECTION — how many elements it may hold —
    // and a bound on a SCALAR member are each one requirement about the member the walk
    // reported, with nothing nested inside them.
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a source-view list under its own length floor",
            "CreateBillingView",
            json!({ "name": "fine", "sourceViews": [] }),
            "sourceViews",
            "Member must have length greater than or equal to 1",
        ),
        (
            "a tag-key list the request named no member for",
            "UntagResource",
            json!({ "resourceArn": RESOURCE_ARN }),
            "resourceTagKeys",
            "Member must not be null",
        ),
        (
            "a scalar member over its own length ceiling",
            "CreateBillingView",
            json!({ "name": "n".repeat(129), "sourceViews": [PRIMARY_ARN] }),
            "name",
            "Member must have length less than or equal to 128",
        ),
    ];

    for (case, operation, request, member, requirement) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {body:?}"
        );
        let stated = message(&body);
        assert!(
            stated.contains(&format!(
                "at '{member}' failed to satisfy constraint: {requirement}"
            )),
            "case {case:?}: expected the member's own requirement {requirement:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("Member must satisfy constraint: ["),
            "case {case:?}: a constraint that is not an element's nests nothing, got {stated:?}"
        );
    }
}
