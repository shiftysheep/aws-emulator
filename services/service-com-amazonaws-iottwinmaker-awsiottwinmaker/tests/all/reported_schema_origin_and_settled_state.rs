// SPDX-License-Identifier: CC0-1.0

//! Where a component's reported schema COMES FROM, which composite components it
//! HAS, and the state a settled update leaves it in — end to end over HTTP.
//!
//! Three RULES, each asserted over a TABLE of inputs:
//!
//! * `isInherited` marks INHERITANCE and nothing else: a definition or property
//!   group a reader reports for a component is inherited exactly when a component
//!   type the instantiated type EXTENDS declares it, and one the instantiated
//!   type declares itself is that type's own, whether or not the component also
//!   restates it. `PropertyDefinitionResponse$isInherited` is documented as "a
//!   Boolean value that specifies whether the property definition is inherited
//!   from a parent"
//!   (smithy_query(query="doc", shape="PropertyDefinitionResponse",
//!   member="isInherited")), and `ComponentPropertyGroupResponse$isInherited`
//!   says the same of a group;
//! * a composite component its component type DECLARES is one the component HAS:
//!   `CompositeComponentRequest` names no component type of its own
//!   (smithy_query(query="shape", shape="CompositeComponentRequest")), so
//!   declaring a `compositeComponentTypes` entry is what puts a composite
//!   component on every component of that type, and a read reports it — with its
//!   own name, the whole `componentPath` it is addressed by, the component type
//!   the declaration names and the holding entity's status — whether or not any
//!   create or update ever addressed it;
//! * an update LANDS inside the call that makes it: `UpdateEntity` answers the
//!   non-terminal `UPDATING` ("the current state of the entity update"), and
//!   every read afterwards — the first one included — reports the entity and
//!   each of its components `ACTIVE`, so a client that polls for `ACTIVE` before
//!   its next call is never left waiting.
//!
//! The rows differ along what each rule generalises over: for the flag, WHERE the
//! declaration sits (the instantiated type, a type it extends, two types up, the
//! component alone, a component type the workspace does not hold) and WHICH part
//! of the schema it is (a property definition, a property group); for the
//! composite components, WHERE the declaration sits (the instantiated type, a
//! type it extends) and how DEEP it reaches (one level, two); for the lifecycle,
//! WHICH member the update patched.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_iottwinmaker_awsiottwinmaker::state::{STATE_ACTIVE, STATE_UPDATING};

use crate::harness::Emulator;

/// The workspace every case below works in.
const WORKSPACE: &str = "reportedOrigin";

/// The component type at the root of the chain: it declares a property, a
/// property group over it, and one composite component type.
const BASE: &str = "com.example.base";
/// A component type extending [`BASE`]: it declares a property and a composite
/// component type of its own, and inherits [`BASE`]'s.
const MIDDLE: &str = "com.example.middle";
/// A component type extending [`MIDDLE`], so a declaration two types up is
/// reached.
const HEIR: &str = "com.example.heir";
/// The component type every declared composite component instantiates.
const LEAF: &str = "com.example.leaf";
/// A component type that declares a composite component type of its own, so a
/// declared composite component sits TWO levels below a component.
const DEEP: &str = "com.example.deep";
/// A component type that declares nothing at all: the boundary every rule sits
/// on.
const PLAIN: &str = "com.example.plain";
/// A `componentTypeId` this workspace holds no component type under: a component
/// of it inherits nothing and has no composite component.
const UNHELD: &str = "com.example.unheld";

/// Create the workspace and the component types above, in reference order:
/// `extendsFrom` and `compositeComponentTypes` may only name a component type
/// the workspace already holds.
async fn seed(emulator: &Emulator) {
    let created = emulator.create_workspace(WORKSPACE).await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspace: expected 200, got {created:?}"
    );

    let component_types: Vec<(&str, Value)> = vec![
        (
            LEAF,
            json!({"propertyDefinitions": {"Reading": {"dataType": {"type": "DOUBLE"}}}}),
        ),
        (
            DEEP,
            json!({"compositeComponentTypes": {"leaf": {"componentTypeId": LEAF}}}),
        ),
        (PLAIN, json!({})),
        (
            BASE,
            json!({
                "propertyDefinitions": {"Serial": {"dataType": {"type": "STRING"}}},
                "propertyGroups": {"Readings": {"groupType": "TABULAR", "propertyNames": ["Serial"]}},
                "compositeComponentTypes": {"fromBase": {"componentTypeId": LEAF}},
            }),
        ),
        (
            MIDDLE,
            json!({
                "extendsFrom": [BASE],
                "propertyDefinitions": {"Mid": {"dataType": {"type": "DOUBLE"}}},
                "propertyGroups": {"Mids": {"groupType": "TABULAR", "propertyNames": ["Mid"]}},
                "compositeComponentTypes": {"nested": {"componentTypeId": DEEP}},
            }),
        ),
        (HEIR, json!({"extendsFrom": [MIDDLE]})),
    ];
    for (component_type_id, body) in component_types {
        let created = emulator
            .create_component_type(WORKSPACE, component_type_id, body)
            .await;
        assert_eq!(
            created.status, 200,
            "CreateComponentType {component_type_id:?}: expected 200, got {created:?}"
        );
    }
}

/// Create an entity carrying one component and answer the component `GetEntity`
/// reports for it.
async fn created_component(
    emulator: &Emulator,
    entity_id: &str,
    component_name: &str,
    component: Value,
) -> Value {
    let created = emulator
        .create_entity(
            WORKSPACE,
            json!({
                "entityId": entity_id,
                "entityName": entity_id,
                "components": {component_name: component},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {entity_id:?}: expected 200 from CreateEntity, got {created:?}"
    );

    let read = emulator.get_entity(WORKSPACE, entity_id).await;
    assert_eq!(
        read.status, 200,
        "case {entity_id:?}: expected 200 from GetEntity, got {read:?}"
    );
    read.member("components")[component_name].clone()
}

/// RULE: a property definition a reader reports for a component is `isInherited`
/// exactly when a component type the instantiated type EXTENDS declares the
/// property — never for one that type declares itself, however little or much the
/// component restated — and `ListProperties` reports the same flag as
/// `GetEntity`.
#[tokio::test]
async fn a_definition_is_inherited_only_through_the_extends_from_chain() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, component type instantiated, the component's own declaration for
    // the property, the property read, whether it must be reported inherited).
    let rows: Vec<(&str, &str, Option<Value>, &str, bool)> = vec![
        // The declaring type is the one the component instantiates.
        ("ownTypesDefinition", BASE, None, "Serial", false),
        // ... and restating it changes nothing: a refinement of a definition
        // that type declares is still that type's own.
        (
            "ownTypesDefinitionRefined",
            BASE,
            Some(json!({"isRequiredInEntity": true})),
            "Serial",
            false,
        ),
        // One type up the chain: `MIDDLE` extends `BASE`, which declares it.
        ("oneTypeUpTheChain", MIDDLE, None, "Serial", true),
        // The nearer type's own definition, on a type that inherits others.
        ("theNearerTypesOwnDefinition", MIDDLE, None, "Mid", false),
        // Two types up: `HEIR` extends `MIDDLE` extends `BASE`.
        ("twoTypesUpTheChain", HEIR, None, "Serial", true),
        ("oneTypeUpFromTheHeir", HEIR, None, "Mid", true),
        // A property no component type declares is the component's own.
        (
            "theComponentsOwnProperty",
            BASE,
            Some(json!({"dataType": {"type": "BOOLEAN"}})),
            "Spare",
            false,
        ),
        // A component type this workspace does not hold declares nothing, so
        // nothing reaches the component through inheritance.
        (
            "anUnheldComponentType",
            UNHELD,
            Some(json!({"dataType": {"type": "INTEGER"}})),
            "Only",
            false,
        ),
    ];

    for (case, component_type_id, declaration, property_name, is_inherited) in rows {
        let mut component = json!({"componentTypeId": component_type_id});
        if let Some(declaration) = &declaration {
            component["properties"] = json!({property_name: {"definition": declaration.clone()}});
        }
        let reported = created_component(&emulator, case, "Spec", component).await;
        let definition = &reported["properties"][property_name]["definition"];
        assert_eq!(
            definition["isInherited"].as_bool(),
            Some(is_inherited),
            "case {case:?}: expected isInherited {is_inherited:?} for {property_name:?}, \
             got {definition:?}"
        );

        // One property, one answer: the other reader of a component's properties
        // reports the same flag.
        let listed = emulator
            .list_properties(
                WORKSPACE,
                json!({"entityId": case, "componentName": "Spec"}),
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListProperties, got {listed:?}"
        );
        let row = listed
            .member("propertySummaries")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|row| row["propertyName"] == property_name)
            .unwrap_or_else(|| panic!("case {case:?}: expected a row for {property_name:?}, got {listed:?}"));
        assert_eq!(
            row["definition"]["isInherited"].as_bool(),
            Some(is_inherited),
            "case {case:?}: expected ListProperties to report isInherited {is_inherited:?}, \
             got {row:?}"
        );
    }
}

/// RULE (the same question, asked of a property GROUP): a group is `isInherited`
/// exactly when a component type the instantiated type extends declares it.
#[tokio::test]
async fn a_property_group_is_inherited_only_through_the_extends_from_chain() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, component type instantiated, the component's own restatement, the
    // group read, whether it must be reported inherited).
    let rows: Vec<(&str, &str, Option<Value>, &str, bool)> = vec![
        ("ownTypesGroup", BASE, None, "Readings", false),
        (
            "ownTypesGroupRestated",
            BASE,
            Some(json!({"groupType": "TABULAR"})),
            "Readings",
            false,
        ),
        ("oneTypeUpTheChain", MIDDLE, None, "Readings", true),
        ("theNearerTypesOwnGroup", MIDDLE, None, "Mids", false),
        ("twoTypesUpTheChain", HEIR, None, "Readings", true),
        (
            "theComponentsOwnGroup",
            BASE,
            Some(json!({"groupType": "TABULAR", "propertyNames": ["Serial"]})),
            "Spares",
            false,
        ),
    ];

    for (case, component_type_id, restatement, group_name, is_inherited) in rows {
        let mut component = json!({"componentTypeId": component_type_id});
        if let Some(restatement) = &restatement {
            component["propertyGroups"] = json!({group_name: restatement.clone()});
        }
        let reported = created_component(&emulator, case, "Spec", component).await;
        let group = &reported["propertyGroups"][group_name];
        assert_eq!(
            group["isInherited"].as_bool(),
            Some(is_inherited),
            "case {case:?}: expected isInherited {is_inherited:?} for group {group_name:?}, \
             got {group:?}"
        );
    }
}

/// One composite component a read has to report: its own name, the whole path it
/// is addressed by and the component type it instantiates.
type ReportedComposite = (String, String, String);

/// Every composite component a reported component carries, as those triples.
fn reported_composites(component: &Value) -> BTreeSet<ReportedComposite> {
    component["compositeComponents"]
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|(name, composite)| {
            (
                name,
                composite["componentPath"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                composite["componentTypeId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The triples a row expects, built from `(name, path, componentTypeId)`.
fn wanted_composites(rows: &[(&str, &str, &str)]) -> BTreeSet<ReportedComposite> {
    rows.iter()
        .map(|(name, path, component_type_id)| {
            (
                (*name).to_string(),
                (*path).to_string(),
                (*component_type_id).to_string(),
            )
        })
        .collect()
}

/// One row of the composite-component rule: the case name, the component type the
/// component instantiates, and the composite components a read must report for it
/// as `(name, componentPath, componentTypeId)`.
type CompositeRow = (
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str, &'static str)>,
);

/// RULE: a component reports every composite component its component type
/// DECLARES — its own declarations and the ones its `extendsFrom` chain
/// contributes, at every depth they reach — whether or not a create or update
/// ever addressed one, each with the holding entity's status.
#[tokio::test]
async fn a_component_reports_the_composite_components_its_type_declares() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // (case, the component type instantiated, the composite components a read
    // must report as `(name, componentPath, componentTypeId)`).
    let rows: Vec<CompositeRow> = vec![
        // One declaration of the type the component instantiates.
        (
            "ownDeclaration",
            BASE,
            vec![("fromBase", "Spec/fromBase", LEAF)],
        ),
        // Its own declaration beside an INHERITED one, and the declaration one
        // level below that one: three composite components for a create that
        // addressed none.
        (
            "inheritedAndNested",
            MIDDLE,
            vec![
                ("fromBase", "Spec/fromBase", LEAF),
                ("nested", "Spec/nested", DEEP),
                ("leaf", "Spec/nested/leaf", LEAF),
            ],
        ),
        // Every declaration reached two types up the chain.
        (
            "throughTwoTypes",
            HEIR,
            vec![
                ("fromBase", "Spec/fromBase", LEAF),
                ("nested", "Spec/nested", DEEP),
                ("leaf", "Spec/nested/leaf", LEAF),
            ],
        ),
        // A type that declares none: the boundary the rule sits on.
        ("noDeclaration", PLAIN, vec![]),
        // A component type the workspace does not hold declares nothing it could
        // read.
        ("unheldType", UNHELD, vec![]),
    ];

    for (case, component_type_id, expected) in rows {
        let reported = created_component(
            &emulator,
            case,
            "Spec",
            json!({"componentTypeId": component_type_id}),
        )
        .await;
        assert_eq!(
            reported_composites(&reported),
            wanted_composites(&expected),
            "case {case:?}: expected exactly these composite components, got {reported:?}"
        );
        for (name, _, _) in &expected {
            let composite = &reported["compositeComponents"][name];
            assert_eq!(
                (
                    composite["status"]["state"].as_str(),
                    composite["status"]["error"].as_object().map(|_| true),
                ),
                (Some(STATE_ACTIVE), Some(true)),
                "case {case:?} {name:?}: expected the holding entity's settled status, \
                 got {composite:?}"
            );
        }
        // Nothing was truncated: every composite component the component has
        // fits a map keyed by its own name.
        assert_eq!(
            reported["areAllCompositeComponentsReturned"].as_bool(),
            Some(true),
            "case {case:?}: expected the flag to report a complete map, got {reported:?}"
        );
    }
}

/// RULE: `UpdateEntity` answers the non-terminal `UPDATING` while the change
/// lands inside the call, so the entity and every component of it read `ACTIVE`
/// straight afterwards — no caller has to poll for a transition.
#[tokio::test]
async fn a_settled_update_leaves_the_entity_and_its_components_active() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // The rows differ in which member the patch names, because the lifecycle is
    // the call's and not the patch's.
    let rows: Vec<(&str, Value)> = vec![
        ("description", json!({"description": "patched"})),
        ("entityName", json!({"entityName": "patched"})),
        (
            "componentProperty",
            json!({"componentUpdates": {"Spec": {"propertyUpdates": {"Serial": {
                "value": {"stringValue": "sn-1"},
            }}}}}),
        ),
        (
            "componentCreate",
            json!({"componentUpdates": {"Added": {
                "updateType": "CREATE",
                "componentTypeId": PLAIN,
            }}}),
        ),
        (
            "compositeComponent",
            json!({"compositeComponentUpdates": {"Spec/fromBase": {
                "updateType": "UPDATE",
                "description": "patched",
            }}}),
        ),
        ("emptyPatch", json!({})),
    ];

    for (case, patch) in rows {
        let created = emulator
            .create_entity(
                WORKSPACE,
                json!({
                    "entityId": case,
                    "entityName": case,
                    "components": {"Spec": {"componentTypeId": MIDDLE}},
                    "compositeComponents": {"Spec/fromBase": {}},
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateEntity, got {created:?}"
        );

        let updated = emulator.update_entity(WORKSPACE, case, patch).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateEntity, got {updated:?}"
        );
        assert_eq!(
            updated.member("state").as_str(),
            Some(STATE_UPDATING),
            "case {case:?}: the update the call accepted answers UPDATING, got {updated:?}"
        );

        // The FIRST read after the update, with nothing waited for.
        let read = emulator.get_entity(WORKSPACE, case).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from GetEntity, got {read:?}"
        );
        assert_eq!(
            read.member("status")["state"].as_str(),
            Some(STATE_ACTIVE),
            "case {case:?}: expected the entity to be ACTIVE once the update returned, \
             got {read:?}"
        );
        let components = read
            .member("components")
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(
            !components.is_empty(),
            "case {case:?}: expected the entity's components, got {read:?}"
        );
        for (component_name, component) in &components {
            assert_eq!(
                component["status"]["state"].as_str(),
                Some(STATE_ACTIVE),
                "case {case:?} component {component_name}: expected ACTIVE, got {component:?}"
            );
            for (composite_name, composite) in component["compositeComponents"]
                .as_object()
                .cloned()
                .unwrap_or_default()
            {
                assert_eq!(
                    composite["status"]["state"].as_str(),
                    Some(STATE_ACTIVE),
                    "case {case:?} composite component {composite_name}: expected ACTIVE, \
                     got {composite:?}"
                );
            }
        }
    }
}
