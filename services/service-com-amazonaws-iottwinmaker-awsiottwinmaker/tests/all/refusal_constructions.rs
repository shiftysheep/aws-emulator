// SPDX-License-Identifier: CC0-1.0

//! How this service CONSTRUCTS its refusals, end to end over HTTP.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch`, the
//! same entry the served emulator uses — so a route, a label, a status code and
//! a serialized body are all exercised, not just a handler body.
//!
//! Two RULES, each asserted over a table rather than one recorded case:
//!
//! * a create whose id is already taken is refused 409 `ConflictException` with
//!   a message built from the request — the kind of resource and the id first,
//!   then the workspace that holds it where the resource lives inside one, then
//!   "already exists.";
//! * a `queryStatement` carrying a run of characters the query language's lexer
//!   cannot recognise as a token is refused 400 `ValidationException` naming the
//!   position of that token as a 1-BASED line and column and quoting the text
//!   the lexer consumed for it.
//!
//! Beside them, the classes of CONSTRAINT refusal: a value outside a constraint
//! the model declares for a member, a KEY outside the set its map's key shape
//! declares — the one constraint class no walk ahead of a handler reports, so a
//! request carrying such a key would otherwise be served and the resource created
//! under a name the real service refuses — and two about how a constraint clause
//! QUOTES the value it is about: the value the request carried, whole and with
//! none of the framework's own renderings in it, and a COLLECTION quoted element
//! by element with every structure element printed over the members its shape
//! declares.

use serde_json::{json, Value};

use crate::harness::{workspace_arn, Emulator, Resp};

/// The workspace the cases are created in.
const WORKSPACE: &str = "conflictWs";

/// The message an error body carries.
fn message(resp: &Resp) -> String {
    resp.member("message").as_str().unwrap_or_default().to_string()
}

/// RULE: a create whose id is already taken in its scope is refused 409
/// `ConflictException`, in the service's own construction — the resource and its
/// id, the workspace that holds it where there is one, then "already exists.".
///
/// The rows differ along the resource kind and along whether the resource nests
/// under a workspace at all, because that is what the construction generalises
/// over.
#[tokio::test]
async fn a_taken_id_is_refused_in_the_services_conflict_construction() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_workspace(WORKSPACE).await.status,
        200,
        "the workspace the cases are created in must exist"
    );

    // The resource each row re-creates has to exist first.
    let component_type = json!({"propertyDefinitions": {"Pressure": {"dataType": {"type": "DOUBLE"}}}});
    let entity = json!({"entityId": "takenEntity", "entityName": "Taken"});
    let scene = json!({"sceneId": "takenScene", "contentLocation": "s3://bucket/taken.json"});
    let job = json!({
        "metadataTransferJobId": "takenJob",
        "sources": [{
            "type": "s3",
            "s3Configuration": {"location": "arn:aws:s3:::metadata-bucket/taken.json"},
        }],
        "destination": {
            "type": "iottwinmaker",
            "iotTwinMakerConfiguration": {"workspace": workspace_arn(WORKSPACE)},
        },
    });
    for (case, status) in [
        (
            "component type",
            emulator
                .create_component_type(WORKSPACE, "com.example.taken", component_type.clone())
                .await
                .status,
        ),
        (
            "entity",
            emulator.create_entity(WORKSPACE, entity.clone()).await.status,
        ),
        (
            "scene",
            emulator.create_scene(WORKSPACE, scene.clone()).await.status,
        ),
        (
            "metadata transfer job",
            emulator.create_metadata_transfer_job(job.clone()).await.status,
        ),
    ] {
        assert_eq!(
            status, 200,
            "case {case:?}: the resource the row re-creates must be created first"
        );
    }

    // (case, the refused second create, the message AWS builds for it). A
    // second create differing from the first in its other members is still the
    // same conflict, which is why the rows change them.
    let rows: Vec<(&str, Resp, &str)> = vec![
        (
            "workspace",
            emulator.create_workspace(WORKSPACE).await,
            "Workspace conflictWs already exists.",
        ),
        (
            "component type",
            emulator
                .create_component_type(
                    WORKSPACE,
                    "com.example.taken",
                    json!({"propertyDefinitions": {"Other": {"dataType": {"type": "STRING"}}}}),
                )
                .await,
            "Component type com.example.taken in workspace conflictWs already exists.",
        ),
        (
            "entity",
            emulator
                .create_entity(
                    WORKSPACE,
                    json!({"entityId": "takenEntity", "entityName": "A different name"}),
                )
                .await,
            "Entity takenEntity in workspace conflictWs already exists.",
        ),
        (
            "scene",
            emulator
                .create_scene(
                    WORKSPACE,
                    json!({
                        "sceneId": "takenScene",
                        "contentLocation": "s3://bucket/other.json",
                        "description": "a different scene",
                    }),
                )
                .await,
            "Scene takenScene in workspace conflictWs already exists.",
        ),
        (
            "metadata transfer job",
            emulator
                .create_metadata_transfer_job(json!({
                    "metadataTransferJobId": "takenJob",
                    "sources": [{"type": "iotsitewise"}],
                    "destination": {
                        "type": "s3",
                        "s3Configuration": {
                            "location": "arn:aws:s3:::metadata-bucket-other",
                        },
                    },
                }))
                .await,
            "MetadataTransferJob takenJob already exists.",
        ),
    ];

    for (case, refused, expected) in &rows {
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (409, Some("ConflictException")),
            "case {case:?}: expected a 409 ConflictException, got {refused:?}"
        );
        assert_eq!(
            message(refused),
            *expected,
            "case {case:?}: expected the conflict construction, got {refused:?}"
        );
    }
}

/// RULE: a `queryStatement` the lexer cannot tokenize is refused 400
/// `ValidationException`, naming the offending token's position as a 1-based
/// line and column of the statement and quoting the text consumed for it.
///
/// The rows differ along where in the statement the token sits (first
/// character, mid-line, on a later line), along how wide it is, and along
/// whether the statement is one line or several — the dimensions a line and a
/// column range over.
#[tokio::test]
async fn an_unrecognisable_token_is_refused_with_its_1_based_line_and_column() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_workspace(WORKSPACE).await.status,
        200,
        "the workspace the queries are run against must exist"
    );

    // (case, statement, line, column, the quoted token).
    let rows: Vec<(&str, &str, usize, usize, &str)> = vec![
        // The recorded statement: the `!` at offset 20 is column 21, and the
        // lexer had consumed it and the character that failed to complete it.
        ("recorded", "THIS IS NOT PARTIQL !!! ###", 1, 21, "!!"),
        ("firstCharacter", "### SELECT", 1, 1, "#"),
        ("midLine", "SELECT !x FROM EntityGraph", 1, 8, "!x"),
        ("lastCharacter", "SELECT entity #", 1, 15, "#"),
        (
            "secondLineStart",
            "SELECT entity\n@ FROM EntityGraph",
            2,
            1,
            "@",
        ),
        (
            "thirdLineMidLine",
            "SELECT entity\nFROM EntityGraph\nMATCH (entity) ###",
            3,
            16,
            "#",
        ),
    ];

    for (case, statement, line, column, token) in &rows {
        let refused = emulator
            .execute_query(json!({"workspaceId": WORKSPACE, "queryStatement": statement}))
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Invalid QueryStatement: at line {line}, column {column}: invalid token, \
                 token recognition error at: '{token}'"
            ),
            "case {case:?}: expected the position and the offending token, got {refused:?}"
        );
    }

    // A statement whose characters all tokenize but whose grammar does not hold
    // is the same refusal under the same prefix — the statement is what could
    // not be used — and a well-formed statement is still served.
    let unparsable = emulator
        .execute_query(json!({"workspaceId": WORKSPACE, "queryStatement": "SELECT FROM"}))
        .await;
    assert_eq!(
        (unparsable.status, unparsable.error_type.as_deref()),
        (400, Some("ValidationException")),
        "a statement the grammar rejects must be a 400 ValidationException, got {unparsable:?}"
    );
    assert!(
        message(&unparsable).starts_with("Invalid QueryStatement: "),
        "a refusal about the statement must name it, got {unparsable:?}"
    );

    let served = emulator
        .execute_query(json!({
            "workspaceId": WORKSPACE,
            "queryStatement": "SELECT entity FROM EntityGraph MATCH (entity)",
        }))
        .await;
    assert_eq!(
        served.status, 200,
        "a well-formed statement must still be served, got {served:?}"
    );
    assert_eq!(
        served.member("rows"),
        &json!([]),
        "the empty workspace selects no row, got {served:?}"
    );
}

/// The members a `CreateEntity` refusal must not have written: nothing.
///
/// Kept beside the construction suites because the conflict rows above assert
/// what a refused create ANSWERS, and this one asserts that it also stored
/// nothing — the two halves of one refusal.
#[tokio::test]
async fn a_conflicting_create_leaves_the_stored_resource_alone() {
    let emulator = Emulator::new();
    assert_eq!(emulator.create_workspace(WORKSPACE).await.status, 200);
    let first: Value = json!({"entityId": "kept", "entityName": "The first name"});
    assert_eq!(
        emulator.create_entity(WORKSPACE, first.clone()).await.status,
        200,
        "the entity the second create conflicts with must exist"
    );
    let again = emulator
        .create_entity(
            WORKSPACE,
            json!({"entityId": "kept", "entityName": "The second name"}),
        )
        .await;
    assert_eq!(
        again.status, 409,
        "a taken entityId must conflict, got {again:?}"
    );
    let read = emulator.get_entity(WORKSPACE, "kept").await;
    assert_eq!(
        read.member("entityName").as_str(),
        first["entityName"].as_str(),
        "the refused create must not have rewritten the entity, got {read:?}"
    );
}

/// The workspace the map-key cases work in, so they share nothing with the
/// conflict rows above.
const KEY_WORKSPACE: &str = "mapKeyWs";

/// RULE: a key outside the set its map's KEY SHAPE declares is refused 400
/// `ValidationException`, in one clause stated at the map's own member path that
/// quotes the whole map the request carried and lists that shape's complete
/// declared set inside `Map keys must satisfy constraint: [ … ]` — and nothing is
/// written, so the id the refused request named is still free.
///
/// The rows differ along what the rule generalises over: WHICH operation carries
/// the map, which member it is, how deeply the map is nested (a top-level member,
/// one reached through two maps and a structure), which constraint the key broke
/// (the `@pattern`, the `@length` maximum) and which key shape states the set
/// (`Name`, `ComponentPath`). The bounds and patterns are the modelled ones
/// (`smithy_query(query="shape", shape="Name,ComponentPath")`).
#[tokio::test]
async fn a_map_key_outside_its_declared_set_is_refused_in_the_published_clause() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_workspace(KEY_WORKSPACE).await.status,
        200,
        "the workspace the map-key cases work in must exist"
    );
    assert_eq!(
        emulator
            .create_component_type(
                KEY_WORKSPACE,
                "com.example.valve",
                json!({"propertyDefinitions": {"Pressure": {"dataType": {"type": "DOUBLE"}}}}),
            )
            .await
            .status,
        200,
        "the component type the entity rows instantiate must exist"
    );

    // One key a character past `Name`'s maximum of 256.
    let over_long = "v".repeat(257);
    // The set every `Name`-keyed map states, as this endpoint publishes it.
    let name_keys = "Map keys must satisfy constraint: [Member must have length less than or \
                     equal to 256, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]";

    let rows = vec![
        Clause {
            case: "a propertyGroups key carrying a separator Name refuses",
            refused: emulator
                .create_component_type(
                    KEY_WORKSPACE,
                    "com.example.motor",
                    json!({
                        "propertyGroups": {"motor.readings": {
                            "groupType": "TABULAR",
                            "propertyNames": ["Temp", "Speed"],
                        }},
                    }),
                )
                .await,
            stated: format!(
                "1 validation error detected: Value '{{motor.readings=PropertyGroupRequest(\
                 groupType=TABULAR, propertyNames=[Temp, Speed])}}' at 'propertyGroups' failed \
                 to satisfy constraint: {name_keys}"
            ),
        },
        Clause {
            case: "a components key one character past Name's maximum",
            refused: emulator
                .create_entity(
                    KEY_WORKSPACE,
                    json!({
                        "entityId": "overLongComponent",
                        "entityName": "overLongComponent",
                        "components": {over_long.clone(): {"componentTypeId": "com.example.valve"}},
                    }),
                )
                .await,
            stated: format!(
                "1 validation error detected: Value '{{{over_long}=ComponentRequest(\
                 description=null, componentTypeId=com.example.valve, properties=null, \
                 propertyGroups=null)}}' at 'components' failed to satisfy constraint: \
                 {name_keys}"
            ),
        },
        Clause {
            case: "a compositeComponents key carrying a character ComponentPath refuses",
            refused: emulator
                .create_entity(
                    KEY_WORKSPACE,
                    json!({
                        "entityId": "offPathComposite",
                        "entityName": "offPathComposite",
                        "compositeComponents": {"valve#1/inner": {"description": "the inner one"}},
                    }),
                )
                .await,
            stated: "1 validation error detected: Value '{valve#1/inner=\
                     CompositeComponentRequest(description=the inner one, properties=null, \
                     propertyGroups=null)}' at 'compositeComponents' failed to satisfy \
                     constraint: Map keys must satisfy constraint: [Member must have length \
                     less than or equal to 2048, Member must have length greater than or equal \
                     to 1, Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9/]+]"
                .to_string(),
        },
        Clause {
            case: "a property definition's configuration key, two maps and a structure down",
            refused: emulator
                .update_entity(
                    KEY_WORKSPACE,
                    "patched",
                    json!({
                        "componentUpdates": {"tag": {"propertyUpdates": {"serial": {
                            "definition": {"configuration": {"source.key": "plant-7"}},
                        }}}},
                    }),
                )
                .await,
            stated: format!(
                "1 validation error detected: Value '{{source.key=plant-7}}' at \
                 'componentUpdates.tag.member.propertyUpdates.serial.member.definition.\
                 configuration' failed to satisfy constraint: {name_keys}"
            ),
        },
        Clause {
            case: "a sceneMetadata key carrying a separator Name refuses",
            refused: emulator
                .create_scene(
                    KEY_WORKSPACE,
                    json!({
                        "sceneId": "offKeyScene",
                        "contentLocation": "s3://bucket/scene.json",
                        "sceneMetadata": {"floor.3": "north"},
                    }),
                )
                .await,
            stated: format!(
                "1 validation error detected: Value '{{floor.3=north}}' at 'sceneMetadata' \
                 failed to satisfy constraint: {name_keys}"
            ),
        },
    ];

    for row in &rows {
        let case = row.case;
        assert_eq!(
            (row.refused.status, row.refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {:?}",
            row.refused
        );
        assert_eq!(
            message(&row.refused),
            row.stated,
            "case {case:?}: expected {:?}, got {:?}",
            row.stated,
            row.refused
        );
    }

    // The refusal is what keeps the namespace the real service's: the ids the
    // refused requests named are still free, so a probe finds nothing there and
    // the legitimate create of the SAME id is served rather than conflicting.
    let probed = emulator
        .get_component_type(KEY_WORKSPACE, "com.example.motor")
        .await;
    assert_eq!(
        (probed.status, probed.error_type.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "the refused create must have stored nothing, got {probed:?}"
    );
    assert_eq!(
        message(&probed),
        format!("Cannot find component type com.example.motor in workspace {KEY_WORKSPACE}."),
        "the probe must answer this service's not-found construction, got {probed:?}"
    );
    let probed_entity = emulator
        .get_entity(KEY_WORKSPACE, "overLongComponent")
        .await;
    assert_eq!(
        (probed_entity.status, probed_entity.error_type.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "the refused entity create must have stored nothing, got {probed_entity:?}"
    );
    assert_eq!(
        message(&probed_entity),
        format!("Entity overLongComponent in workspace {KEY_WORKSPACE} not found."),
        "the probe must answer this service's not-found construction, got {probed_entity:?}"
    );

    let created = emulator
        .create_component_type(
            KEY_WORKSPACE,
            "com.example.motor",
            json!({
                "propertyDefinitions": {"Temp": {"dataType": {"type": "DOUBLE"}}},
                "propertyGroups": {"motor_readings-1": {
                    "groupType": "TABULAR",
                    "propertyNames": ["Temp"],
                }},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the legitimate create of the same id must be served, got {created:?}"
    );
    let created_entity = emulator
        .create_entity(
            KEY_WORKSPACE,
            json!({
                "entityId": "overLongComponent",
                "entityName": "overLongComponent",
                "components": {"v".repeat(256): {"componentTypeId": "com.example.valve"}},
            }),
        )
        .await;
    assert_eq!(
        created_entity.status, 200,
        "a component named at the maximum exactly must be served, got {created_entity:?}"
    );
    let read = emulator
        .get_entity(KEY_WORKSPACE, "overLongComponent")
        .await;
    assert_eq!(
        read.member("components")["v".repeat(256)]["componentTypeId"].as_str(),
        Some("com.example.valve"),
        "the created component must be read back under its own name, got {read:?}"
    );
}

/// One boundary case: the request that breaks a constraint the model declares,
/// and the whole `ValidationException` message the refusal must state.
struct Clause {
    case: &'static str,
    /// The response the request earned.
    refused: Resp,
    /// The message the refusal states, envelope and clause together.
    stated: String,
}

/// RULE: a value outside a constraint the model declares is refused 400
/// `ValidationException` with the framework's envelope over a clause that quotes
/// the value the REQUEST carried — whole, however long it was — names the member
/// the value was sent as, and states the requirement as this endpoint publishes
/// it: a `@pattern` without the `^`…`$` pair a whole-value match is written
/// inside, an enumerated type's values in the order its own table is walked, and
/// a constraint broken by one ELEMENT of a list stated AT THE LIST, quoting the
/// whole collection and nesting every requirement the element shape declares.
///
/// The rows differ along what the rule generalises over: WHICH operation and
/// member carries the value, which CONSTRUCT the member sits in (a top-level
/// member, a value nested under two maps, an element of a list reached through
/// two maps), the CLASS of constraint it broke (`@pattern`, `@length`, an
/// enumerated value set), and the SIZE of the value (one a message states inside
/// the framework's own echo ceiling, and one past it). The bounds, patterns and
/// value sets are the modelled ones
/// (`smithy_query(query="shape", shape="Name,OrderByTime,PropertyNames")`).
#[tokio::test]
async fn a_value_outside_a_modelled_constraint_is_refused_in_the_published_clause() {
    let emulator = Emulator::new();

    // A `componentName` one character past the modelled maximum of 256: longer
    // than the framework's own echo ceiling, so a clause quoting it whole is the
    // half only the request can answer.
    let over_long = "nameplate_".to_string() + &"n".repeat(247);
    assert_eq!(over_long.chars().count(), 257);

    let rows = vec![
        Clause {
            case: "an off-pattern targetComponentName nested under two maps",
            refused: emulator
                .create_entity(
                    WORKSPACE,
                    json!({
                        "entityId": "outletEntity",
                        "entityName": "outletEntity",
                        "components": {"outlet": {
                            "componentTypeId": "com.example.flow",
                            "properties": {"feeds": {"value": {"relationshipValue": {
                                "targetEntityId": "inlet",
                                "targetComponentName": "inlet.port",
                            }}}},
                        }},
                    }),
                )
                .await,
            stated: "1 validation error detected: Value 'inlet.port' at 'components.outlet.member.\
                     properties.feeds.member.value.relationshipValue.targetComponentName' failed \
                     to satisfy constraint: Member must satisfy regular expression pattern: \
                     [a-zA-Z_\\-0-9]+"
                .to_string(),
        },
        Clause {
            case: "a componentName one character past its modelled maximum",
            refused: emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "entityId": "unit-1",
                        "componentName": over_long,
                        "selectedProperties": ["Reading"],
                    }),
                )
                .await,
            stated: format!(
                "1 validation error detected: Value '{over_long}' at 'componentName' failed to \
                 satisfy constraint: Member must have length less than or equal to 256"
            ),
        },
        Clause {
            case: "an orderByTime outside the enumerated type",
            refused: emulator
                .get_property_value_history(
                    WORKSPACE,
                    json!({
                        "entityId": "unit-1",
                        "componentName": "Sensor",
                        "selectedProperties": ["Reading"],
                        "startTime": "2026-03-01T07:00:00Z",
                        "endTime": "2026-03-01T09:00:00Z",
                        "orderByTime": "NEWEST_FIRST",
                    }),
                )
                .await,
            stated: "1 validation error detected: Value 'NEWEST_FIRST' at 'orderByTime' failed to \
                     satisfy constraint: Member must satisfy enum value set: [DESCENDING, \
                     ASCENDING]"
                .to_string(),
        },
        Clause {
            case: "an off-pattern element of a property group's propertyNames",
            refused: emulator
                .update_entity(
                    WORKSPACE,
                    "unit-1",
                    json!({
                        "componentUpdates": {"gauge": {"propertyGroupUpdates": {"readings": {
                            "groupType": "TABULAR",
                            "propertyNames": ["flow.rate"],
                        }}}},
                    }),
                )
                .await,
            stated: "1 validation error detected: Value '[flow.rate]' at 'componentUpdates.gauge.\
                     member.propertyGroupUpdates.readings.member.propertyNames' failed to satisfy \
                     constraint: Member must satisfy constraint: [Member must have length less \
                     than or equal to 256, Member must have length greater than or equal to 1, \
                     Member must satisfy regular expression pattern: [a-zA-Z_\\-0-9]+]"
                .to_string(),
        },
    ];

    for row in &rows {
        let case = row.case;
        assert_eq!(
            (row.refused.status, row.refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {:?}",
            row.refused
        );
        assert_eq!(
            message(&row.refused),
            row.stated,
            "case {case:?}: expected {:?}, got {:?}",
            row.stated,
            row.refused
        );
    }
}

/// Every member `DataValue` declares, in the order the model declares them
/// (`smithy_query(query="shape", shape="DataValue")`) — the member set a clause
/// prints one over, whichever of them the request happened to set.
const DATA_VALUE_MEMBERS: [&str; 9] = [
    "booleanValue",
    "doubleValue",
    "integerValue",
    "longValue",
    "stringValue",
    "listValue",
    "mapValue",
    "relationshipValue",
    "expression",
];

/// One `DataValue` as a clause prints it: the shape's name over EVERY member it
/// declares, in declaration order, the members `set` names carrying their own
/// rendering and every other one `null`.
fn printed_data_value(set: &[(&str, &str)]) -> String {
    let members: Vec<String> = DATA_VALUE_MEMBERS
        .iter()
        .map(|member| {
            let rendering = set
                .iter()
                .find(|(named, _)| named == member)
                .map_or("null", |(_, value)| *value);
            format!("{member}={rendering}")
        })
        .collect();
    format!("DataValue({})", members.join(", "))
}

/// The `@length` maximum `DataValueList` and `DataValueMap` both declare
/// (`smithy_query(query="shape", shape="DataValueList,DataValueMap")`), so a
/// collection of one more element than this is the smallest one that breaks it.
const DATA_VALUE_COLLECTION_MAX: usize = 50;

/// RULE: a clause quoting a COLLECTION quotes it element by element — a list in
/// brackets, a map as its entries in key order — and prints a STRUCTURE element
/// over every member its own shape declares, in declaration order, with a member
/// the request left unset printed as `null`; never a count of the elements and
/// never only the members one element happened to set.
///
/// The rows differ along what the rule generalises over: WHICH operation and
/// member path carries the collection, the KIND of collection (a `listValue`
/// list and a `mapValue` map), WHICH member each element sets (one member for
/// every row, and a row whose elements cycle through the scalar members), and
/// whether an element's own member is itself a STRUCTURE — a `relationshipValue`
/// with one of its two declared members unset, which is where the `null` the
/// form states shows up inside a nested shape.
#[tokio::test]
async fn a_clause_quoting_a_collection_prints_each_structure_over_its_declared_members() {
    let emulator = Emulator::new();

    let over_bound = DATA_VALUE_COLLECTION_MAX + 1;

    // One element per scalar member of `DataValue`, cycled over the collection,
    // so the same row covers every rendering a leaf of that shape has.
    let scalars: [(&str, Value, &str); 5] = [
        ("booleanValue", json!(true), "true"),
        ("doubleValue", json!(1.5), "1.5"),
        ("integerValue", json!(7), "7"),
        ("longValue", json!(42), "42"),
        ("stringValue", json!("north"), "north"),
    ];

    // Row 1: one list whose every element sets the same string member.
    let same_member: Vec<Value> = (0..over_bound)
        .map(|_| json!({"stringValue": "north"}))
        .collect();
    let same_member_printed = printed_collection(
        &(0..over_bound)
            .map(|_| printed_data_value(&[("stringValue", "north")]))
            .collect::<Vec<String>>(),
    );

    // Row 2: one list whose elements cycle through every scalar member.
    let cycled: Vec<Value> = (0..over_bound)
        .map(|index| {
            let (member, value, _) = &scalars[index % scalars.len()];
            json!({ *member: value.clone() })
        })
        .collect();
    let cycled_printed = printed_collection(
        &(0..over_bound)
            .map(|index| {
                let (member, _, rendering) = &scalars[index % scalars.len()];
                printed_data_value(&[(member, rendering)])
            })
            .collect::<Vec<String>>(),
    );

    // Row 3: one MAP, whose values each carry a nested structure with one of its
    // own two declared members unset.
    let nested: serde_json::Map<String, Value> = (0..over_bound)
        .map(|index| {
            (
                format!("k{index:02}"),
                json!({"relationshipValue": {"targetEntityId": "inlet"}}),
            )
        })
        .collect();
    let nested_printed = {
        let mut keys: Vec<String> = nested.keys().cloned().collect();
        keys.sort_unstable();
        let entries: Vec<String> = keys
            .iter()
            .map(|key| {
                format!(
                    "{key}={}",
                    printed_data_value(&[(
                        "relationshipValue",
                        "RelationshipValue(targetEntityId=inlet, targetComponentName=null)",
                    )])
                )
            })
            .collect();
        format!("{{{}}}", entries.join(", "))
    };

    // Row 4: one list whose elements each set the `expression` member, reached
    // through two maps on a create rather than through a read's filters.
    let expressions: Vec<Value> = (0..over_bound)
        .map(|_| json!({"expression": "${Parameters.limit}"}))
        .collect();
    let expressions_printed = printed_collection(
        &(0..over_bound)
            .map(|_| printed_data_value(&[("expression", "${Parameters.limit}")]))
            .collect::<Vec<String>>(),
    );

    let rows = vec![
        Clause {
            case: "a tabular filter's listValue, every element on one member",
            refused: emulator
                .get_property_value(
                    WORKSPACE,
                    json!({
                        "componentTypeId": "com.example.flow",
                        "selectedProperties": ["Reading"],
                        "tabularConditions": {"propertyFilters": [{
                            "propertyName": "zone",
                            "operator": "=",
                            "value": {"listValue": same_member},
                        }]},
                    }),
                )
                .await,
            stated: length_clause(
                &same_member_printed,
                "tabularConditions.propertyFilters.1.member.value.listValue",
            ),
        },
        Clause {
            case: "a history filter's listValue, elements cycling the scalar members",
            refused: emulator
                .get_property_value_history(
                    WORKSPACE,
                    json!({
                        "entityId": "unit-1",
                        "componentName": "gauge",
                        "selectedProperties": ["Reading"],
                        "propertyFilters": [{
                            "propertyName": "zone",
                            "operator": "=",
                            "value": {"listValue": cycled},
                        }],
                    }),
                )
                .await,
            stated: length_clause(
                &cycled_printed,
                "propertyFilters.1.member.value.listValue",
            ),
        },
        Clause {
            case: "a written value's mapValue, each entry a nested structure",
            refused: emulator
                .batch_put_property_values(
                    WORKSPACE,
                    json!([{
                        "entityPropertyReference": {
                            "entityId": "unit-1",
                            "componentName": "gauge",
                            "propertyName": "Feeds",
                        },
                        "propertyValues": [{
                            "time": "2026-03-01T07:00:00Z",
                            "value": {"mapValue": Value::Object(nested)},
                        }],
                    }]),
                )
                .await,
            stated: length_clause(
                &nested_printed,
                "entries.1.member.propertyValues.1.member.value.mapValue",
            ),
        },
        Clause {
            case: "a created component property's listValue of expressions",
            refused: emulator
                .create_entity(
                    WORKSPACE,
                    json!({
                        "entityId": "outletEntity",
                        "entityName": "outletEntity",
                        "components": {"outlet": {
                            "componentTypeId": "com.example.flow",
                            "properties": {"feeds": {"value": {"listValue": expressions}}},
                        }},
                    }),
                )
                .await,
            stated: length_clause(
                &expressions_printed,
                "components.outlet.member.properties.feeds.member.value.listValue",
            ),
        },
    ];

    for row in &rows {
        let case = row.case;
        assert_eq!(
            (row.refused.status, row.refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {:?}",
            row.refused
        );
        let reported = message(&row.refused);
        assert!(
            reported == row.stated,
            "case {case:?}: differs at {:?}",
            first_difference(&row.stated, &reported)
        );
        // The two renderings the framework's own walk leaves behind, and which no
        // AWS clause carries: a count of the collection's elements, and the
        // marker a value cut short at an echo ceiling ends in.
        for invented in [
            &format!("{over_bound} items"),
            &format!("{over_bound} entries"),
            &" bytes]".to_string(),
        ] {
            assert!(
                !reported.contains(invented.as_str()),
                "case {case:?}: the clause must not carry {invented:?}, got {reported:?}"
            );
        }
    }
}

/// `elements` as a clause quotes a LIST of them: comma-separated, in brackets.
fn printed_collection(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// A window around the first byte `expected` and `actual` disagree at, so a case
/// over a quoted collection names where it diverged instead of printing two
/// multi-kilobyte strings in full.
fn first_difference(expected: &str, actual: &str) -> String {
    let at = expected
        .bytes()
        .zip(actual.bytes())
        .position(|(left, right)| left != right)
        .unwrap_or_else(|| expected.len().min(actual.len()));
    let from = at.saturating_sub(60);
    format!(
        "byte {at} of {}/{}: expected {:?}, got {:?}",
        expected.len(),
        actual.len(),
        slice_from(expected, from),
        slice_from(actual, from)
    )
}

/// At most 180 bytes of `text` from `from`, cut on character boundaries.
fn slice_from(text: &str, from: usize) -> &str {
    let start = (from..=text.len())
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(text.len());
    let end = (start..=(start + 180).min(text.len()))
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(start);
    &text[start..end]
}

/// The whole message a `@length` ceiling broken at `member` is refused with:
/// the framework's envelope over a clause quoting `value` and naming the
/// modelled maximum.
fn length_clause(value: &str, member: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {DATA_VALUE_COLLECTION_MAX}"
    )
}

