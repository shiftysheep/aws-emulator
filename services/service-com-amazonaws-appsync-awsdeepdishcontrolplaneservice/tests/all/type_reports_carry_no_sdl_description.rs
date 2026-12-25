// SPDX-License-Identifier: CC0-1.0

//! What a report of a GraphQL type says about the DESCRIPTION its SDL was written with.
//!
//! RULE: AppSync keeps no description for a type a caller states. `Type$description` exists in
//! the model (`smithy_query(query="shape",shape="Type")`) but is not populated from the string
//! the SDL writes in front of the definition: every operation that reports a type — `GetType`
//! and the matching `ListTypes` entry, in either `TypeDefinitionFormat`, and the `CreateType`
//! and `UpdateType` answers that state a definition — carries no `description` member at all,
//! and the description appears in neither rendering of the definition: not in the introspection
//! JSON a `JSON` report answers with, and not in the SDL an `SDL` report answers with. A
//! description a MEMBER carries is the member's own and is kept, which is what tells the rule
//! apart from dropping descriptions wholesale.
//!
//! The rows differ along what the rule generalises over: the KIND of the definition (object,
//! interface, input object, enum, union, scalar — every kind the SDL grammar gives a
//! description to), the FORM the description is written in (a block string and a single-quoted
//! one), and how the type got into the API (created on its own, declared by a schema document,
//! and installed by an update). The member descriptions the same definitions carry are
//! asserted to survive in the same pass.
//!
//! The harness (`router`, `call`, `create_api`, the type calls) is the shared one the other
//! type suites use; the schema-creation helpers are `crate::schema_creation`'s.

use serde_json::Value;
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::graphql_api_lifecycle::router;
use crate::graphql_types::{call, create_api, create_type, get_type, Answer};
use crate::schema_creation::{await_creation, start_creation};
use crate::type_update::update_type;

/// One row: a definition written with a description of its own, and what a report of the type
/// it declares may carry.
struct Row {
    label: &'static str,
    name: &'static str,
    /// The definition as a request writes it, description and all.
    stated: &'static str,
    /// The description text the definition is written with, which no report may carry.
    description: &'static str,
    /// A description one of its MEMBERS carries, which every report does carry, or `None` for
    /// a definition whose kind holds no member that can carry one.
    member_description: Option<&'static str>,
}

/// The table: every kind the SDL grammar gives a description to, in both description forms.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "an object type described by a block string, with a described field",
            name: "Part",
            stated: "\"\"\"A part held in stock.\"\"\"\n\
                     type Part {\n\
                     \x20 \"\"\"What it is called.\"\"\"\n\
                     \x20 name: String\n\
                     }\n",
            description: "A part held in stock.",
            member_description: Some("What it is called."),
        },
        Row {
            label: "an interface type described by a single-quoted string",
            name: "Stocked",
            stated: "\"Anything held in stock.\"\n\
                     interface Stocked {\n  id: ID!\n}\n",
            description: "Anything held in stock.",
            member_description: None,
        },
        Row {
            label: "an input object type described by a block string, with a described input \
                    field",
            name: "PartInput",
            stated: "\"\"\"What a part is made from.\"\"\"\n\
                     input PartInput {\n\
                     \x20 \"\"\"How heavy it is.\"\"\"\n\
                     \x20 weight: Int\n\
                     }\n",
            description: "What a part is made from.",
            member_description: Some("How heavy it is."),
        },
        Row {
            label: "an enum type described by a block string, with a described value",
            name: "PartState",
            stated: "\"\"\"How a part is held.\"\"\"\n\
                     enum PartState {\n\
                     \x20 \"\"\"On the shelf.\"\"\"\n\
                     \x20 STOCKED\n\
                     \x20 ORDERED\n\
                     }\n",
            description: "How a part is held.",
            member_description: Some("On the shelf."),
        },
        Row {
            label: "a union type described by a block string",
            name: "Found",
            stated: "\"\"\"Whatever a search finds.\"\"\"\nunion Found = Part | PartInput\n",
            description: "Whatever a search finds.",
            member_description: None,
        },
        Row {
            label: "a scalar type described by a block string, which has no body at all",
            name: "Weight",
            stated: "\"\"\"How heavy a part is.\"\"\"\nscalar Weight\n",
            description: "How heavy a part is.",
            member_description: None,
        },
    ]
}

/// The whole schema document the rows declare together, in an order that lets every type
/// reference resolve.
fn schema_document() -> String {
    let mut document = String::from("type Query {\n  part: Part\n}\n\n");
    for row in rows() {
        document.push_str(row.stated);
        document.push('\n');
    }
    document
}

/// The `Type` a `ListTypes` page reports for `name`, in `format`.
async fn listed_type(
    router: &MultiServiceRouter,
    api_id: &str,
    name: &str,
    format: &str,
    case: &str,
) -> Value {
    let answer = call(
        router,
        "GET",
        &format!("/v1/apis/{api_id}/types?format={format}"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected ListTypes 200, got {answer:?}"
    );
    answer.body["types"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a types list, got {answer:?}"))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case {case}: expected the listing to report {name}, got {answer:?}"))
        .clone()
}

/// Assert `reported` carries no description of its own and no trace of `row`'s description
/// inside its definition, while the description its member carries survives.
fn assert_describes_nothing(row: &Row, reported: &Value, source: &str) {
    let case = format!("{} ({source})", row.label);
    assert!(
        reported["description"].is_null(),
        "case {case}: expected no description member at all, got {:?}",
        reported["description"]
    );
    let definition = reported["definition"].as_str().unwrap_or_default();
    assert!(
        !definition.contains(row.description),
        "case {case}: expected the definition to carry no description of the type, got \
         {definition:?}"
    );
    if let Some(member) = row.member_description {
        assert!(
            definition.contains(member),
            "case {case}: expected the definition to carry its member's own description \
             {member:?}, got {definition:?}"
        );
    }
}

/// Assert the type `row` declares reports no description of its own through every read, in
/// both formats.
async fn assert_reads_describe_nothing(
    router: &MultiServiceRouter,
    api_id: &str,
    row: &Row,
    source: &str,
) {
    for format in [state::SDL_FORMAT, state::JSON_FORMAT] {
        let read = get_type(router, api_id, row.name, format).await;
        assert_eq!(
            read.status, 200,
            "case {} ({source}, {format}): expected GetType 200, got {read:?}",
            row.label
        );
        assert_describes_nothing(row, &read.body["type"], &format!("{source}, GetType, {format}"));

        let listed = listed_type(
            router,
            api_id,
            row.name,
            format,
            &format!("{} ({source}, {format})", row.label),
        )
        .await;
        assert_eq!(
            listed, read.body["type"],
            "case {} ({source}, {format}): expected the listing entry to agree with GetType, \
             got {listed:?}",
            row.label
        );
    }
}

/// RULE on a type created on its own: neither the create's own answer nor any read of the type
/// carries the description the definition was written with.
#[tokio::test]
async fn a_created_type_reports_no_description_of_its_own() {
    let router = router();
    let api_id = create_api(&router, "type-descriptions-created").await;

    for row in rows() {
        let created = create_type(&router, &api_id, row.stated, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateType 200, got {created:?}",
            row.label
        );
        // The create answers the definition the request stated, so the description is in the
        // text it echoes; the MEMBER it reports is what the rule is about.
        assert!(
            created.body["type"]["description"].is_null(),
            "case {}: expected the create to carry no description member, got {:?}",
            row.label,
            created.body["type"]["description"]
        );
        assert_reads_describe_nothing(&router, &api_id, &row, "created on its own").await;
    }
}

/// RULE on a type a SCHEMA DOCUMENT declares: the same reports carry no description either.
#[tokio::test]
async fn a_type_declared_by_a_schema_document_reports_no_description_of_its_own() {
    let router = router();
    let api_id = create_api(&router, "type-descriptions-schema").await;
    start_creation(&router, &api_id, schema_document().as_bytes()).await;
    await_creation(&router, &api_id, "the described schema").await;

    for row in rows() {
        assert_reads_describe_nothing(&router, &api_id, &row, "declared by a schema document")
            .await;
    }
}

/// RULE on a type an UPDATE restated: the description the update's definition carries is kept
/// no more than the create's.
#[tokio::test]
async fn an_updated_type_reports_no_description_of_its_own() {
    let router = router();
    let api_id = create_api(&router, "type-descriptions-updated").await;

    for row in rows() {
        // The type is seeded WITHOUT a description, so what a report could carry afterwards
        // could only come from the update's own definition.
        let seeded = format!("scalar {}\n", row.name);
        let created = create_type(&router, &api_id, &seeded, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateType 200 for the seed, got {created:?}",
            row.label
        );

        let updated: Answer = update_type(
            &router,
            &api_id,
            row.name,
            Some(row.stated),
            state::SDL_FORMAT,
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {}: expected UpdateType 200, got {updated:?}",
            row.label
        );
        assert!(
            updated.body["type"]["description"].is_null(),
            "case {}: expected the update to carry no description member, got {:?}",
            row.label,
            updated.body["type"]["description"]
        );
        assert_reads_describe_nothing(&router, &api_id, &row, "installed by an update").await;
    }
}
