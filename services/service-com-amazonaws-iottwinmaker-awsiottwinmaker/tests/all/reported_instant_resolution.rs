// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is rendered at.
//!
//! RULE: a reported instant is written as an epoch-seconds number carrying at
//! most MILLISECOND resolution — no more than three fractional digits — however
//! fine the clock the instant was read off. The service's `Timestamp` shape is
//! documented as "supports epoch seconds value" and declares no
//! `@timestampFormat`, so `restJson1` renders every member targeting it as a
//! JSON number whose precision is the precision of the value handed to the
//! encoder (`smithy_query(query="shape",shape="Timestamp")`).
//!
//! The rows span the operations that report one: a create, a read, an update and
//! a listing of each resource that carries an instant, the account's pricing
//! plan, and the row data of a query — since the defect was in the ONE
//! conversion all of them report through, and the rule holds for all of them.
//!
//! Each case asserts on the body exactly as it was serialized (`Resp::raw_body`)
//! rather than on a parsed number, because the divergence is the RENDERING of
//! the value and parsing it loses the digits it was written with.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{Emulator, Resp};

/// The workspace every case reads and writes in.
const WORKSPACE: &str = "instantWorkspace";
/// The component type, entity and scene the cases create in it.
const COMPONENT_TYPE: &str = "com.example.sensor";
const ENTITY: &str = "entity_0";
const SCENE: &str = "scene_0";

/// The most fractional digits a reported instant may carry.
const MOST_FRACTIONAL_DIGITS: usize = 3;

/// The fractional-second digits a rendered epoch-seconds number carries: the
/// digits that follow its decimal point.
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map(|(_, tail)| tail.chars().take_while(char::is_ascii_digit).count())
        .unwrap_or_default()
}

/// Every member name a response reports an instant under, at every depth: the
/// modelled members targeting `Timestamp` all spell their name `…DateTime`
/// (`creationDateTime`, `updateDateTime`, `effectiveDateTime`), inside a
/// structure and inside a list element alike.
fn instant_members(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(members) => {
            for (name, held) in members {
                if name.ends_with("DateTime") && held.is_number() {
                    found.insert(name.clone());
                }
                instant_members(held, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                instant_members(item, found);
            }
        }
        _ => {}
    }
}

/// Every number the member `member` is written with in `raw`, exactly as the
/// response serialized it.
fn rendered_numbers(raw: &str, member: &str) -> Vec<String> {
    let key = format!("\"{member}\":");
    raw.match_indices(&key)
        .map(|(at, _)| {
            raw[at + key.len()..]
                .chars()
                .take_while(|character| {
                    character.is_ascii_digit() || matches!(character, '.' | '-' | '+' | 'e' | 'E')
                })
                .collect()
        })
        .collect()
}

/// Assert every instant `resp` reports is rendered at millisecond resolution,
/// and that it reports at least one (so a case cannot pass by reporting none).
fn assert_millisecond_resolution(case: &str, resp: &Resp) {
    assert_eq!(
        resp.status, 200,
        "case {case:?}: expected 200, got {resp:?}"
    );

    let mut members = BTreeSet::new();
    instant_members(&resp.body, &mut members);
    assert!(
        !members.is_empty(),
        "case {case:?}: expected the response to report an instant, got {}",
        resp.raw_body
    );

    for member in &members {
        let rendered = rendered_numbers(&resp.raw_body, member);
        assert!(
            !rendered.is_empty(),
            "case {case:?}: expected {member} in the serialized body, got {}",
            resp.raw_body
        );
        for written in rendered {
            assert!(
                fractional_digits(&written) <= MOST_FRACTIONAL_DIGITS,
                "case {case:?}: expected {member} at no more than \
                 {MOST_FRACTIONAL_DIGITS} fractional digits, got {written:?}"
            );
        }
    }
}

/// RULE: every operation that reports an instant renders it at no more than
/// millisecond resolution.
#[tokio::test]
async fn every_reported_instant_is_rendered_at_millisecond_resolution() {
    let emulator = Emulator::new();

    let created_workspace = emulator.create_workspace(WORKSPACE).await;
    let updated_workspace = emulator
        .update_workspace(WORKSPACE, json!({"description": "updated"}))
        .await;
    let read_workspace = emulator.get_workspace(WORKSPACE).await;
    let listed_workspaces = emulator.list_workspaces(json!({})).await;

    let created_component_type = emulator
        .create_component_type(WORKSPACE, COMPONENT_TYPE, json!({}))
        .await;
    let read_component_type = emulator
        .get_component_type(WORKSPACE, COMPONENT_TYPE)
        .await;
    let listed_component_types = emulator.list_component_types(WORKSPACE, json!({})).await;

    let created_entity = emulator
        .create_entity(
            WORKSPACE,
            json!({"entityId": ENTITY, "entityName": "Entity Zero"}),
        )
        .await;
    let read_entity = emulator.get_entity(WORKSPACE, ENTITY).await;
    let updated_entity = emulator
        .update_entity(WORKSPACE, ENTITY, json!({"description": "updated"}))
        .await;
    let listed_entities = emulator.list_entities(WORKSPACE, json!({})).await;

    let created_scene = emulator
        .create_scene(
            WORKSPACE,
            json!({"sceneId": SCENE, "contentLocation": "s3://bucket/scene.json"}),
        )
        .await;
    let read_scene = emulator.get_scene(WORKSPACE, SCENE).await;
    let updated_scene = emulator
        .update_scene(WORKSPACE, SCENE, json!({"description": "updated"}))
        .await;
    let listed_scenes = emulator.list_scenes(WORKSPACE, json!({})).await;

    let read_pricing_plan = emulator.get_pricing_plan().await;
    let updated_pricing_plan = emulator
        .update_pricing_plan(json!({"pricingMode": "BASIC"}))
        .await;

    let rows: [(&str, &Resp); 17] = [
        ("CreateWorkspace", &created_workspace),
        ("UpdateWorkspace", &updated_workspace),
        ("GetWorkspace", &read_workspace),
        ("ListWorkspaces", &listed_workspaces),
        ("CreateComponentType", &created_component_type),
        ("GetComponentType", &read_component_type),
        ("ListComponentTypes", &listed_component_types),
        ("CreateEntity", &created_entity),
        ("GetEntity", &read_entity),
        ("UpdateEntity", &updated_entity),
        ("ListEntities", &listed_entities),
        ("CreateScene", &created_scene),
        ("GetScene", &read_scene),
        ("UpdateScene", &updated_scene),
        ("ListScenes", &listed_scenes),
        ("GetPricingPlan", &read_pricing_plan),
        ("UpdatePricingPlan", &updated_pricing_plan),
    ];

    for (case, resp) in rows {
        assert_millisecond_resolution(case, resp);
    }
}

/// RULE: the same resolution holds for the instants a query reports as bare
/// numbers in its row data, which no modelled timestamp member names.
///
/// `creationDate` and `lastUpdateDate` are the entity members `ExecuteQuery`
/// reports an instant under (`smithy_query(query="operation",
/// operation="ExecuteQuery")` carries the row data as a `Document`, so the
/// rendering is the number's own).
#[tokio::test]
async fn a_query_reports_a_row_instant_at_millisecond_resolution() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_workspace(WORKSPACE).await.status,
        200,
        "the workspace the query runs in must exist"
    );
    assert_eq!(
        emulator
            .create_entity(
                WORKSPACE,
                json!({"entityId": ENTITY, "entityName": "Entity Zero"}),
            )
            .await
            .status,
        200,
        "the entity the query reports must exist"
    );

    let resp = emulator
        .execute_query(json!({
            "workspaceId": WORKSPACE,
            "queryStatement":
                "SELECT e.creationDate, e.lastUpdateDate FROM EntityGraph MATCH (e)",
        }))
        .await;
    assert_eq!(resp.status, 200, "expected 200, got {resp:?}");

    let reported: Vec<f64> = resp
        .member("rows")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|row| row["rowData"].as_array().cloned().unwrap_or_default())
        .filter_map(|cell| cell.as_f64())
        .collect();
    assert_eq!(
        reported.len(),
        2,
        "expected the two selected instants, got {resp:?}"
    );

    for instant in reported {
        let written = instant.to_string();
        assert!(
            fractional_digits(&written) <= MOST_FRACTIONAL_DIGITS,
            "case \"ExecuteQuery row data\": expected an instant at no more than \
             {MOST_FRACTIONAL_DIGITS} fractional digits, got {written:?}"
        );
    }
}
