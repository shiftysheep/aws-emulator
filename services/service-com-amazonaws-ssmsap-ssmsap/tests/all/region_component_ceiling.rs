// SPDX-License-Identifier: CC0-1.0

//! The ceiling on how many components ONE Region can hold, and the two registration
//! ceilings it is derived from.
//!
//! The rule pinned here: the number of components a component listing of one Region can
//! ever walk is the product of the two ceilings `RegisterApplication` enforces — how many
//! applications an account may hold in a Region
//! (`service_com_amazonaws_ssmsap_ssmsap::state::APPLICATIONS_QUOTA`) and how many
//! components one registered application holds (`MAX_COMPONENTS_PER_APPLICATION`, the
//! components its `ComponentsInfo` may declare plus the SAP HANA component of its own SAP
//! system) — so a Region filled to both of them reports exactly
//! `MAX_COMPONENTS_PER_REGION` components and nothing a caller does can take it past
//! that: the registration that would exceed either ceiling is refused and writes nothing.
//!
//! That derivation is held in ONE place (`MAX_COMPONENTS_PER_REGION`, defined as the
//! product), and both halves of it are driven here through the operations that own them:
//! `RegisterApplication`, which refuses the application past the per-Region allotment and
//! the declaration past the per-application component bound, and `ListComponents`, which
//! states the derived ceiling as a debug-build assertion over the candidates it counts
//! before building any of them — so this suite drives that assertion at its boundary, with
//! the Region filled to exactly the ceiling.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state`: a registration is only
//! believed when `ListComponents` reports its components back.
//!
//! Nothing here waits a fixed time: a change the clock owes a registration is materialised
//! by the first request at or after its due instant, so every wait LOOKS AGAIN for the
//! condition until it holds or a generous deadline passes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    applications_quota_message, APPLICATIONS_QUOTA, DECLARABLE_COMPONENT_TYPE_VALUES,
    MAX_COMPONENTS_PER_APPLICATION, MAX_COMPONENTS_PER_REGION, MAX_DECLARED_COMPONENTS,
    MAX_PAGE_SIZE,
};

use crate::application_lifecycle::{valid_registration, Emulator};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// How long a poll for a change the clock owes a registration may go on before the case
/// fails. Generous by design: the loop waits for the CONDITION, so a slow host costs it
/// another turn rather than the case, and only a store that never settles runs it out.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// A `RegisterApplication` body for a HANA application declaring `declared` components.
///
/// The smallest body a HANA application is accepted with, plus one `ComponentsInfo` entry
/// per declared component: each carries a `ComponentType` the declaring member accepts
/// (`DECLARABLE_COMPONENT_TYPE_VALUES`), its own `Sid` inside the modelled
/// `^[A-Z][A-Z0-9]{2}$` and its own `Ec2InstanceId` inside the modelled `^i-[\w\d]{17}$`,
/// so no two components of one application share a `ComponentId`.
fn registration_body(id: &str, slot: usize, declared: usize) -> Value {
    let mut body = valid_registration(id, "HANA");
    let object = body.as_object_mut().expect("the body is a JSON object");
    object.insert(
        "ComponentsInfo".to_string(),
        Value::Array(
            (0..declared)
                .map(|index| {
                    let component_type =
                        DECLARABLE_COMPONENT_TYPE_VALUES[index % DECLARABLE_COMPONENT_TYPE_VALUES.len()];
                    json!({
                        "ComponentType": component_type,
                        "Sid": format!("C{index:02}"),
                        "Ec2InstanceId": format!("i-{:017}", slot * 100 + index),
                    })
                })
                .collect(),
        ),
    );
    body
}

/// Every `ComponentSummary` `ListComponents` reports for the signed Region, read by
/// following `NextToken` to the end: the Region holds more components than one page admits
/// (`MAX_PAGE_SIZE`), so the whole set is what the pages joined report.
async fn every_component(emulator: &Emulator, case: &str) -> Vec<Value> {
    let mut reported: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    // One turn per page the ceiling admits, plus one: a listing that kept handing out a
    // token past that has lost its place rather than paged.
    for _ in 0..=MAX_COMPONENTS_PER_REGION {
        let mut body = Map::new();
        if let Some(token) = &next {
            body.insert("NextToken".to_string(), json!(token));
        }
        let reply = emulator
            .send("/list-components", Value::Object(body))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from ListComponents, got {reply:?}"
        );
        let page = reply
            .member("Components")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            page.len() <= MAX_PAGE_SIZE as usize,
            "case {case:?}: expected at most {MAX_PAGE_SIZE} components per page, got {}",
            page.len()
        );
        reported.extend(page);
        match reply.member("NextToken").and_then(Value::as_str) {
            Some(token) => next = Some(token.to_string()),
            None => return reported,
        }
    }
    panic!(
        "case {case:?}: expected the pages to end within the Region's ceiling of \
         {MAX_COMPONENTS_PER_REGION} components, got {} and another NextToken",
        reported.len()
    );
}

/// Look at `ListComponents` until it reports `wanted` components, which is when the
/// discovery every registration runs has produced them.
async fn wait_for_components(emulator: &Emulator, case: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let reported = every_component(emulator, case).await;
        if reported.len() == wanted {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} components once every registration had \
             settled, got {}",
            reported.len()
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The `(ApplicationId, ComponentId)` pair each reported summary is addressed by.
fn keys(reported: &[Value]) -> Vec<(String, String)> {
    reported
        .iter()
        .map(|item| {
            let read = |name: &str| {
                item.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (read("ApplicationId"), read("ComponentId"))
        })
        .collect()
}

/// RULE: how many components one Region can hold is the product of the two ceilings
/// `RegisterApplication` enforces — the applications an account is allotted there and the
/// components one application holds — so a Region filled to both reports exactly that many
/// components to `ListComponents`, and the registration that would exceed either ceiling
/// is refused and writes nothing.
#[tokio::test]
async fn the_region_component_ceiling_is_the_two_registration_ceilings_it_is_derived_from() {
    // The derivation itself, held in one place rather than restated per caller.
    assert_eq!(
        MAX_COMPONENTS_PER_REGION,
        APPLICATIONS_QUOTA * MAX_COMPONENTS_PER_APPLICATION,
        "case {:?}: expected the per-Region ceiling to be the two registration ceilings \
         multiplied, got {MAX_COMPONENTS_PER_REGION}",
        "derivation"
    );
    assert_eq!(
        MAX_COMPONENTS_PER_APPLICATION,
        MAX_DECLARED_COMPONENTS + 1,
        "case {:?}: expected one application to hold its declared components plus the SAP \
         HANA component of its own SAP system, got {MAX_COMPONENTS_PER_APPLICATION}",
        "per application"
    );

    let emulator = Emulator::new();

    // A declaration past the per-application ceiling is refused and leaves nothing behind,
    // so no application can contribute more than `MAX_COMPONENTS_PER_APPLICATION`.
    let over_declared = "ceiling-over-declared";
    let reply = emulator
        .send(
            "/register-application",
            registration_body(over_declared, 99, MAX_DECLARED_COMPONENTS + 1),
        )
        .await;
    assert_eq!(
        (reply.status, reply.code()),
        (400, VALIDATION_EXCEPTION),
        "case {over_declared:?}: expected 400 {VALIDATION_EXCEPTION} for a declaration of \
         {} components, got {reply:?}",
        MAX_DECLARED_COMPONENTS + 1
    );
    let fetched = emulator
        .send("/get-application", json!({"ApplicationId": over_declared}))
        .await;
    assert!(
        fetched.status >= 400 && fetched.member("Application").is_none(),
        "case {over_declared:?}: a refused registration creates nothing, got {fetched:?}"
    );

    // The Region filled to BOTH ceilings: the allotment of applications, each declaring
    // every component one `ComponentsInfo` may carry.
    let held: Vec<String> = (0..APPLICATIONS_QUOTA)
        .map(|index| format!("ceiling-{index:02}"))
        .collect();
    for (slot, application_id) in held.iter().enumerate() {
        let reply = emulator
            .send(
                "/register-application",
                registration_body(application_id, slot, MAX_DECLARED_COMPONENTS),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {application_id:?}: a registration inside the allotment is served, got \
             {reply:?}"
        );
    }

    let reported = wait_for_components(&emulator, "filled", MAX_COMPONENTS_PER_REGION).await;
    let reported_keys = keys(&reported);
    let distinct: BTreeSet<(String, String)> = reported_keys.iter().cloned().collect();
    assert_eq!(
        distinct.len(),
        MAX_COMPONENTS_PER_REGION,
        "case {:?}: expected {MAX_COMPONENTS_PER_REGION} distinct (ApplicationId, \
         ComponentId) pairs, got {reported_keys:?}",
        "filled"
    );
    for application_id in &held {
        let own = reported_keys
            .iter()
            .filter(|(id, _)| id == application_id)
            .count();
        assert_eq!(
            own, MAX_COMPONENTS_PER_APPLICATION,
            "case {application_id:?}: expected {MAX_COMPONENTS_PER_APPLICATION} components \
             for it, got {own}"
        );
    }

    // The application past the allotment is refused, writes nothing, and leaves the
    // listing exactly at the ceiling: nothing a caller does takes the Region past it.
    for application_id in ["ceiling-over", "ceiling-over-again"] {
        let reply = emulator
            .send(
                "/register-application",
                registration_body(application_id, 50, MAX_DECLARED_COMPONENTS),
            )
            .await;
        assert_eq!(
            (reply.status, reply.code()),
            (400, VALIDATION_EXCEPTION),
            "case {application_id:?}: expected 400 {VALIDATION_EXCEPTION} past the \
             allotment, got {reply:?}"
        );
        assert_eq!(
            message(&reply),
            applications_quota_message(APPLICATIONS_QUOTA),
            "case {application_id:?}: expected the quota refusal, got {:?}",
            message(&reply)
        );
    }
    let after = keys(&every_component(&emulator, "past the ceiling").await);
    assert_eq!(
        after, reported_keys,
        "case {:?}: expected the refused registrations to leave the listing at the \
         ceiling, got {after:?}",
        "past the ceiling"
    );
}
