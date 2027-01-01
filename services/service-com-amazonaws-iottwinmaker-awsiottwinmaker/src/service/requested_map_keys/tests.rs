// SPDX-License-Identifier: CC0-1.0

//! The rule [`super`] states, over a table of requests rather than one recorded case.
//!
//! Every row drives the real rule — the shared collecting walk over a BUILT input, this
//! model's own declared key sets, and the framework's own clause and envelope — so what a
//! case asserts is the message the wire carries.

use std::collections::HashMap;

use super::requested_map_key_violation;
use crate::ops::types::*;

/// The message the rule states for ONE offending map: the framework's envelope over one
/// clause naming the map, the member it sat at, and the key shape's whole declared set.
///
/// Spelled out here rather than reached through the renderer the rule itself calls, so a row
/// pins the text a client reads off the wire.
fn refused(value: &str, member: &str, max: i64, min: i64, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {max}, Member must have length greater than or equal to {min}, Member must \
         satisfy regular expression pattern: {pattern}]"
    )
}

/// The expression a clause about a `Name`-keyed map publishes: the model's
/// `^[a-zA-Z_\-0-9]+$` without the whole-value pair it is written inside.
const NAME_PATTERN: &str = r"[a-zA-Z_\-0-9]+";
/// The same for a `ComponentPath`-keyed map, which admits the path separator.
const COMPONENT_PATH_PATTERN: &str = r"[a-zA-Z_\-0-9/]+";
/// The same for a `TagKey`-keyed map, whose expression is a group and keeps it.
const TAG_KEY_PATTERN: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// A map of one entry, which is what a row that offends in one key sends.
fn one<V>(key: &str, value: V) -> Option<HashMap<String, V>> {
    Some(HashMap::from([(key.to_string(), value)]))
}

/// A component type create carrying `property_groups`.
fn component_type_with(
    property_groups: Option<HashMap<String, PropertyGroupRequest>>,
) -> CreateComponentTypeInput {
    CreateComponentTypeInput {
        workspace_id: "plantWs".to_string(),
        component_type_id: "com.example.motor".to_string(),
        property_groups,
        ..CreateComponentTypeInput::default()
    }
}

/// An entity create carrying `components`.
fn entity_with(components: Option<HashMap<String, ComponentRequest>>) -> CreateEntityInput {
    CreateEntityInput {
        workspace_id: "plantWs".to_string(),
        entity_name: "Pump 7".to_string(),
        components,
        ..CreateEntityInput::default()
    }
}

/// An entity update whose one component update carries one property update whose definition
/// carries `configuration` — the deepest map this model declares, reached through two maps
/// and a structure.
fn configuration_update(component: &str, property: &str, configuration: &str) -> UpdateEntityInput {
    UpdateEntityInput {
        workspace_id: "plantWs".to_string(),
        entity_id: "pump7".to_string(),
        component_updates: one(
            component,
            ComponentUpdateRequest {
                property_updates: one(
                    property,
                    PropertyRequest {
                        definition: Some(PropertyDefinitionRequest {
                            configuration: one(configuration, "plant-7".to_string()),
                            ..PropertyDefinitionRequest::default()
                        }),
                        ..PropertyRequest::default()
                    },
                ),
                ..ComponentUpdateRequest::default()
            },
        ),
        ..UpdateEntityInput::default()
    }
}

/// RULE: a key outside the set its map's KEY SHAPE declares is refused with one clause
/// stated at the map's own member path, quoting the whole map the request carried and
/// listing that shape's complete declared set.
///
/// The rows differ along what the rule generalises over: which operation carries the map,
/// which member it is, how deeply the map is nested (a top-level member, one inside a
/// structure inside two maps), which constraint the key broke (the `@pattern`, the `@length`
/// maximum, its minimum) and which key shape states the set (`Name`, `ComponentPath`,
/// `TagKey`).
#[test]
fn a_key_outside_its_declared_set_is_refused_at_its_own_member() {
    let past_the_name_maximum = "v".repeat(257);
    let past_the_tag_maximum = "t".repeat(129);
    let rows: Vec<(&str, Option<String>, String)> = vec![
        (
            "a property group named with a separator the Name shape refuses",
            requested_map_key_violation(
                &component_type_with(one(
                    "motor.readings",
                    PropertyGroupRequest {
                        group_type: Some("TABULAR".to_string()),
                        property_names: Some(vec!["Temp".to_string(), "Speed".to_string()]),
                    },
                )),
                CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
            ),
            refused(
                "{motor.readings=PropertyGroupRequest(groupType=TABULAR, propertyNames=[Temp, \
                 Speed])}",
                "propertyGroups",
                256,
                1,
                NAME_PATTERN,
            ),
        ),
        (
            "a component named one character past the Name maximum",
            requested_map_key_violation(
                &entity_with(one(
                    &past_the_name_maximum,
                    ComponentRequest {
                        component_type_id: Some("com.example.valve".to_string()),
                        ..ComponentRequest::default()
                    },
                )),
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
            refused(
                &format!(
                    "{{{past_the_name_maximum}=ComponentRequest(description=null, \
                     componentTypeId=com.example.valve, properties=null, propertyGroups=null)}}"
                ),
                "components",
                256,
                1,
                NAME_PATTERN,
            ),
        ),
        (
            "a property configuration key reached through two maps and a structure",
            requested_map_key_violation(
                &configuration_update("tag", "serial", "source.key"),
                UPDATE_ENTITY_INPUT_SCHEMA,
            ),
            refused(
                "{source.key=plant-7}",
                "componentUpdates.tag.member.propertyUpdates.serial.member.definition.\
                 configuration",
                256,
                1,
                NAME_PATTERN,
            ),
        ),
        (
            "a composite component path carrying a character the path shape refuses",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    composite_components: one(
                        "pump#1/inner",
                        CompositeComponentRequest {
                            description: Some("the inner composite".to_string()),
                            ..CompositeComponentRequest::default()
                        },
                    ),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
            refused(
                "{pump#1/inner=CompositeComponentRequest(description=the inner composite, \
                 properties=null, propertyGroups=null)}",
                "compositeComponents",
                2048,
                1,
                COMPONENT_PATH_PATTERN,
            ),
        ),
        (
            "a function named with the empty string, below the Name minimum",
            requested_map_key_violation(
                &CreateComponentTypeInput {
                    workspace_id: "plantWs".to_string(),
                    component_type_id: "com.example.motor".to_string(),
                    functions: one(
                        "",
                        FunctionRequest {
                            scope: Some("ENTITY".to_string()),
                            ..FunctionRequest::default()
                        },
                    ),
                    ..CreateComponentTypeInput::default()
                },
                CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
            ),
            refused(
                "{=FunctionRequest(requiredProperties=null, scope=ENTITY, implementedBy=null)}",
                "functions",
                256,
                1,
                NAME_PATTERN,
            ),
        ),
        (
            "a tag key one character past the TagKey maximum",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    tags: one(&past_the_tag_maximum, "controls".to_string()),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
            refused(
                &format!("{{{past_the_tag_maximum}=controls}}"),
                "tags",
                128,
                1,
                TAG_KEY_PATTERN,
            ),
        ),
    ];

    for (case, stated, expected) in rows {
        assert_eq!(
            stated.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE (the acceptance half): a key INSIDE the set its key shape declares is refused by
/// nothing, so this rule narrows no request the model admits.
///
/// The rows walk each key shape to its own published bounds — one character, the `@length`
/// maximum exactly — and over the characters each expression admits that a neighbouring
/// shape does not: the path separator in a `ComponentPath`, the separators and letters of any
/// script in a `TagKey`.
#[test]
fn a_key_inside_its_declared_set_is_refused_by_nothing() {
    let at_the_name_maximum = "v".repeat(256);
    let at_the_path_maximum = "p".repeat(2_048);
    let at_the_tag_maximum = "t".repeat(128);
    let rows: Vec<(&str, Option<String>)> = vec![
        (
            "a property group of one character",
            requested_map_key_violation(
                &component_type_with(one("g", PropertyGroupRequest::default())),
                CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
            ),
        ),
        (
            "a component named at the Name maximum exactly",
            requested_map_key_violation(
                &entity_with(one(&at_the_name_maximum, ComponentRequest::default())),
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a component name of every character class the Name shape admits",
            requested_map_key_violation(
                &entity_with(one("Valve_inlet-2", ComponentRequest::default())),
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a configuration key nested two maps deep",
            requested_map_key_violation(
                &configuration_update("tag", "serial", "sourceKey"),
                UPDATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a composite component path with the separator the path shape admits",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    composite_components: one(
                        "pump/inner",
                        CompositeComponentRequest::default(),
                    ),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a composite component path at the ComponentPath maximum exactly",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    composite_components: one(
                        &at_the_path_maximum,
                        CompositeComponentRequest::default(),
                    ),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a tag key at the TagKey maximum exactly",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    tags: one(&at_the_tag_maximum, "controls".to_string()),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a tag key of separators and letters outside the Latin script",
            requested_map_key_violation(
                &CreateEntityInput {
                    workspace_id: "plantWs".to_string(),
                    entity_name: "Pump 7".to_string(),
                    tags: one("工場:ライン/7=a+b@c.d", "controls".to_string()),
                    ..CreateEntityInput::default()
                },
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
        (
            "a request carrying no map at all",
            requested_map_key_violation(&entity_with(None), CREATE_ENTITY_INPUT_SCHEMA),
        ),
        (
            "a map carrying no entry at all",
            requested_map_key_violation(
                &entity_with(Some(HashMap::new())),
                CREATE_ENTITY_INPUT_SCHEMA,
            ),
        ),
    ];

    for (case, stated) in rows {
        assert_eq!(
            stated, None,
            "case {case:?}: a key inside its declared set is refused by nothing, got {stated:?}"
        );
    }
}

/// RULE: one offending MAP is ONE validation error however many of its keys are at fault,
/// because the clause names the member, the map and the whole declared set once — while two
/// offending maps are two, each stated at its own member.
#[test]
fn one_offending_map_is_one_error_and_two_maps_are_two() {
    let two_bad_keys = requested_map_key_violation(
        &component_type_with(Some(HashMap::from([
            ("motor.readings".to_string(), PropertyGroupRequest::default()),
            ("pump readings".to_string(), PropertyGroupRequest::default()),
        ]))),
        CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
    )
    .unwrap_or_default();
    assert!(
        two_bad_keys.starts_with("1 validation error detected: ")
            && two_bad_keys.matches("failed to satisfy constraint").count() == 1,
        "case \"twoKeysOfOneMap\": two offending keys of one map are one clause, got \
         {two_bad_keys:?}"
    );

    let two_maps = requested_map_key_violation(
        &CreateComponentTypeInput {
            workspace_id: "plantWs".to_string(),
            component_type_id: "com.example.motor".to_string(),
            property_groups: one("motor.readings", PropertyGroupRequest::default()),
            functions: one("read.temp", FunctionRequest::default()),
            ..CreateComponentTypeInput::default()
        },
        CREATE_COMPONENT_TYPE_INPUT_SCHEMA,
    )
    .unwrap_or_default();
    assert!(
        two_maps.starts_with("2 validation errors detected: ")
            && two_maps.contains("at 'propertyGroups'")
            && two_maps.contains("at 'functions'"),
        "case \"twoOffendingMaps\": each offending map is stated at its own member, got \
         {two_maps:?}"
    );
}
