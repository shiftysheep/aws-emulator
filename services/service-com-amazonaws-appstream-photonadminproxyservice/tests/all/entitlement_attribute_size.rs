// SPDX-License-Identifier: CC0-1.0

//! How many user attributes ONE entitlement may carry.
//!
//! RULE: an entitlement carries exactly one `EntitlementAttribute`. The model states the
//! lower half (`EntitlementAttributeList` is `@length` min 1,
//! `smithy_query(query="shape", shape="EntitlementAttributeList")`); the maximum of one is
//! AppStream's own, and a request stating more is refused with HTTP 400 and the entirely
//! fixed sentence `Entitlement attributes size must be 1.` — which echoes nothing of the
//! request, not the count it carried and not the attributes themselves. The window belongs to
//! the entitlement rather than to one call, so it holds for `CreateEntitlement` and
//! `UpdateEntitlement` alike, and a refused call leaves the stack's entitlements exactly as
//! they stand.
//!
//! The rows differ along what the rule generalises over: how many attributes the list carries
//! (the admitted size, one past it, and the whole published catalog), which attribute names
//! fill it, and which of the two calls states them.

use serde_json::{json, Value};

use crate::entitlements::{
    attributes, emulator_with_stack, entitlements, one_attribute, STACK,
};
use crate::refusal_messages::refusal;
use crate::stack_fleet_lifecycle::Emulator;

/// AWS's sentence for a request stating more attributes than an entitlement may carry.
/// Written out here, independently of the service, so the assertion pins the text a client
/// reads: the sentence has no variable part at all.
const SIZE_SENTENCE: &str = "Entitlement attributes size must be 1.";

/// The entitlement the stack already holds, so every refusal below can be shown to have left
/// it as it stands.
const HELD: &str = "held-entitlement";

/// Attribute-list sizes a call may NOT state: one past the admitted size, and every size up
/// to the whole published catalog of attribute names.
const REFUSED_SIZES: &[usize] = &[2, 3, 7];

/// An emulator holding one stack with one valid entitlement on it.
async fn emulator_with_entitlement(case: &str) -> Emulator {
    let emulator = emulator_with_stack(case, &[STACK]).await;
    emulator
        .ok(
            case,
            "CreateEntitlement",
            json!({
                "Name": HELD,
                "StackName": STACK,
                "AppVisibility": "ALL",
                "Attributes": one_attribute(0),
            }),
        )
        .await;
    emulator
}

/// The entitlements the stack holds, by name.
async fn held_names(emulator: &Emulator, case: &str) -> Vec<String> {
    let answered = emulator
        .ok(case, "DescribeEntitlements", json!({ "StackName": STACK }))
        .await;
    entitlements(case, &answered)
        .iter()
        .filter_map(|entry| entry["Name"].as_str().map(str::to_string))
        .collect()
}

/// The attributes the held entitlement reports.
async fn held_attributes(emulator: &Emulator, case: &str) -> Value {
    let answered = emulator
        .ok(case, "DescribeEntitlements", json!({ "StackName": STACK }))
        .await;
    entitlements(case, &answered)
        .into_iter()
        .find(|entry| entry["Name"].as_str() == Some(HELD))
        .map(|entry| entry["Attributes"].clone())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_create_stating_more_than_one_attribute_is_refused_and_writes_nothing() {
    let case = "a second attribute";
    let emulator = emulator_with_entitlement(case).await;

    for size in REFUSED_SIZES {
        let case = format!("a create stating {size} attributes");
        let message = refusal(
            &emulator,
            &case,
            "CreateEntitlement",
            json!({
                "Name": format!("oversized{size}"),
                "StackName": STACK,
                "AppVisibility": "ASSOCIATED",
                "Attributes": attributes(*size),
            }),
            400,
            "ValidationException",
        )
        .await;
        assert_eq!(
            message, SIZE_SENTENCE,
            "case {case:?}: expected message {SIZE_SENTENCE:?}, got {message:?}"
        );
    }

    // The parent stack still lists only the valid entitlement: a refused create wrote none.
    let names = held_names(&emulator, case).await;
    assert_eq!(
        names,
        vec![HELD.to_string()],
        "expected the stack to hold only the valid entitlement, got {names:?}"
    );
}

#[tokio::test]
async fn an_update_stating_more_than_one_attribute_is_refused_and_changes_nothing() {
    let case = "a second attribute on an update";
    let emulator = emulator_with_entitlement(case).await;
    let before = held_attributes(&emulator, case).await;

    for size in REFUSED_SIZES {
        let case = format!("an update stating {size} attributes");
        let message = refusal(
            &emulator,
            &case,
            "UpdateEntitlement",
            json!({
                "Name": HELD,
                "StackName": STACK,
                "Attributes": attributes(*size),
            }),
            400,
            "ValidationException",
        )
        .await;
        assert_eq!(
            message, SIZE_SENTENCE,
            "case {case:?}: expected message {SIZE_SENTENCE:?}, got {message:?}"
        );
    }

    let after = held_attributes(&emulator, case).await;
    assert_eq!(
        after, before,
        "expected a refused update to leave the entitlement's attributes as they stand"
    );

    // An update stating exactly one attribute still applies, so the refusal is about the
    // SIZE rather than about updating the attributes at all.
    let replacement = one_attribute(5);
    emulator
        .ok(
            case,
            "UpdateEntitlement",
            json!({
                "Name": HELD,
                "StackName": STACK,
                "Attributes": replacement.clone(),
            }),
        )
        .await;
    assert_eq!(
        held_attributes(&emulator, case).await,
        replacement,
        "expected an update stating one attribute to replace the stored one"
    );
}
