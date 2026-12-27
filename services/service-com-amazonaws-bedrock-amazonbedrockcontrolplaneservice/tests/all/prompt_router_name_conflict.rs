// SPDX-License-Identifier: CC0-1.0

//! What a `CreatePromptRouter` asking for a name the account already holds in the region is
//! answered with, driven end to end over the same `MultiServiceRouter` the emulator boots.
//!
//! RULE under test: **a create asking for a name the account already holds in the region is
//! refused with HTTP 400 `ValidationException`, stating the name asked for**
//! (`smithy_query(query="operation",operation="CreatePromptRouter")`
//! declares `ValidationException` with `@httpError 400`, documented "Input validation failed.
//! Check your request parameters and retry the request"): the name is taken by a router that
//! is already there, so the create cannot have it whatever else the request carries.
//! `promptRouterName` "must be
//! unique within your
//! Amazon Web Services account in the current region"
//! (`smithy_query(query="doc",shape="CreatePromptRouterRequest",member="promptRouterName")`),
//! which is the rule the refusal reports; the class and the wording are the recorded
//! answer's, which
//! [`crate::prompt_router_name_collision_is_a_conflict`] holds over the whole shape of
//! the member.
//!
//! The rows span what the rule generalises over: the FORM and LENGTH of the name (one word,
//! a name carrying the separators the member's pattern admits, a single character), the
//! router the name is held by (each row mints its own), and the region the second create
//! addresses — the same one (a refusal) and another (no refusal at all, since the name is
//! unique per region).

use serde_json::{json, Value};

use crate::support::{emulator, error_code, label, Emulator, REGION};

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits.
const MODEL_ARN: &str = "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0";
const FALLBACK_MODEL_ARN: &str = "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0";

/// The class a create under a `promptRouterName` another router already holds is refused
/// under.
const REFUSAL: &str = "ValidationException";

/// A create body carrying only the required members.
fn create_body(name: &str) -> Value {
    create_body_at(name, 5.0)
}

/// The same body at a chosen `responseQualityDifference`, so a second create can ask for a
/// DIFFERENT router under one name.
fn create_body_at(name: &str, quality_difference: f64) -> Value {
    json!({
        "promptRouterName": name,
        "models": [{ "modelArn": MODEL_ARN }],
        "fallbackModel": { "modelArn": FALLBACK_MODEL_ARN },
        "routingCriteria": { "responseQualityDifference": quality_difference },
    })
}

/// The router id inside `arn`: the resource half, which is what a read is taken by.
fn router_id(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// RULE: the second create of one name is the conflict with the router holding it, whatever
/// else the request carries — the create that repeats the holder's members and the one asking
/// for a router of its own alike.
#[tokio::test]
async fn a_duplicate_name_is_refused_and_names_the_name_already_taken() {
    let emu = emulator();

    for name in ["router one", "router_two-3", "R"] {
        let first = emu
            .call("POST", "/prompt-routers", Some(create_body(name)))
            .await;
        assert_eq!(
            first.status, 200,
            "case {name:?}: the first create must be admitted, got {} {:?}",
            first.status, first.body
        );
        let held_by = router_id(&first.text("promptRouterArn"));
        assert!(
            !held_by.is_empty(),
            "case {name:?}: the first create must mint a router id, got {:?}",
            first.body
        );

        let again = emu
            .call("POST", "/prompt-routers", Some(create_body(name)))
            .await;
        assert_eq!(
            again.status, 400,
            "case {name:?}: expected HTTP 400 for a name the account holds, got {} {:?}",
            again.status, again.body
        );
        let code = error_code(again.error.as_deref().unwrap_or_default());
        assert_eq!(
            code, REFUSAL,
            "case {name:?}: expected {REFUSAL}, got {code:?} in {:?}",
            again.body
        );
        let expected = format!(
            "Failed to create the resource because the prompt router with name {name} already \
             exists."
        );
        let stated = again.text("message");
        assert_eq!(
            stated, expected,
            "case {name:?}: expected {expected:?}, got {stated:?}"
        );

        // A create asking for a DIFFERENT router under the same name collides with the same
        // router, so it is answered the same way: the name is taken, which is what the
        // sentence states.
        let other = emu
            .call("POST", "/prompt-routers", Some(create_body_at(name, 20.0)))
            .await;
        assert_eq!(
            (
                other.status,
                error_code(other.error.as_deref().unwrap_or_default())
            ),
            (400, REFUSAL),
            "case {name:?}: a create asking for another router under the held name collides \
             with the router holding it, got {} {:?}",
            other.status,
            other.body
        );
        let stated = other.text("message");
        assert_eq!(
            stated, expected,
            "case {name:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(&held_by),
            "case {name:?}: that sentence states nothing of the router holding the name, got \
             {stated:?}"
        );

        // The refused create changed nothing: the router holding the name still reads back.
        let read = read_back(&emu, &first.text("promptRouterArn")).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: the router holding the name must read back, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.text("promptRouterName"),
            name,
            "case {name:?}: the refusal must be about the router holding the name, got {:?}",
            read.body
        );
    }
}

/// The CONTROL: the name is unique per REGION, so the same name in another region names
/// another router and is refused nowhere.
#[tokio::test]
async fn the_same_name_in_another_region_is_no_conflict() {
    let emu = emulator();
    let name = "router across regions";

    let here = emu
        .call("POST", "/prompt-routers", Some(create_body(name)))
        .await;
    assert_eq!(
        here.status, 200,
        "case {REGION}: the first create must be admitted, got {} {:?}",
        here.status, here.body
    );

    let elsewhere = emu
        .call_in_region("eu-central-1", "POST", "/prompt-routers", Some(create_body(name)))
        .await;
    assert_eq!(
        elsewhere.status, 200,
        "case eu-central-1: the same name in another region must be minted, got {} {:?}",
        elsewhere.status, elsewhere.body
    );
    assert_ne!(
        elsewhere.text("promptRouterArn"),
        here.text("promptRouterArn"),
        "case eu-central-1: the two regions must hold two routers, got one ARN twice"
    );
}

/// Read a router back by the ARN it was minted under.
async fn read_back(emu: &Emulator, arn: &str) -> crate::support::Reply {
    emu.call("GET", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}
