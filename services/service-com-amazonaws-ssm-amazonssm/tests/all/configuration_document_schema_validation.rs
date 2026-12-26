// SPDX-License-Identifier: CC0-1.0

//! The schema a document REQUIRES decides every version of that document's content.
//!
//! The rule under test, in one sentence:
//!
//! **A document whose `Requires` names an `ApplicationConfigurationSchema` document has every
//! version of its content — the one a create stores and every one an update appends — held to
//! the JSON Schema that required document version carries: a content the schema rejects is
//! refused `InvalidDocumentContent` (HTTP 400) carrying the validator's own bracketed report
//! of the offending node, no version is minted for it, and the document's `LatestVersion`
//! stays at the last version the schema admitted.**
//!
//! `Requires` "is used exclusively by AppConfig. When a user creates an AppConfig
//! configuration in an SSM document, the user must also specify a required document for
//! validation purposes. In this case, an ApplicationConfiguration document requires an
//! ApplicationConfigurationSchema document for validation purposes"
//! (`smithy_query(query="doc",shape="CreateDocumentRequest",member="Requires")`), and
//! `UpdateDocument` models `InvalidDocumentContent` ("the content for the document isn't
//! valid", HTTP 400) for exactly that — so the required document is the schema and not
//! metadata that merely round-trips.
//!
//! The tables span what the rule generalises over rather than the one body that motivated it:
//! the schema KEYWORD that fails (a numeric lower bound, a type, a required member, a
//! property the schema does not allow), the value that fails it (each of the schema's own
//! published bounds and values past them), the FORMAT the content is written in (`JSON`,
//! `YAML`, and `TEXT`, which carries no document tree at all), the call that supplies the
//! content (a create and an update), and the VERSION of the required document the requirement
//! is against — so the bound a report names is read off the schema the requirement resolves
//! to rather than being one body's number.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing here reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The document type whose content is an AppConfig configuration.
const CONFIGURATION: &str = "ApplicationConfiguration";

/// The document type whose content IS the JSON Schema a configuration is validated against.
const CONFIGURATION_SCHEMA: &str = "ApplicationConfigurationSchema";

/// The schema the rows below are held to: a draft-04 JSON Schema declaring an integer
/// `retries` with a lower bound, an optional string `name`, `retries` as required and no
/// property beyond those two.
///
/// Four keyword classes in one document, so the rows can differ along WHICH of them a body
/// fails rather than along which schema it was run against.
const RETRIES_SCHEMA: &str = r#"{"$schema":"http://json-schema.org/draft-04/schema#",
    "type":"object",
    "properties":{"retries":{"type":"integer","minimum":0},"name":{"type":"string"}},
    "required":["retries"],
    "additionalProperties":false}"#;

/// The same schema with a DIFFERENT lower bound, stored as a second version of the required
/// document: what a requirement against that version holds a configuration to.
const RETRIES_SCHEMA_SECOND_VERSION: &str = r#"{"$schema":"http://json-schema.org/draft-04/schema#",
    "type":"object",
    "properties":{"retries":{"type":"integer","minimum":10},"name":{"type":"string"}},
    "required":["retries"],
    "additionalProperties":false}"#;

/// The node a violation of the content as a whole is reported at.
const ROOT_NODE: &str = "/";

/// How a refusal carries one violation: the finding about the violating node, quoted, and the
/// node itself as a JSON pointer. The form the json-schema validator AWS embeds reports a
/// violation in.
fn violation_report(finding: &str, node: &str) -> String {
    format!("[message: \"{finding}\" - parent node: {node}]")
}

/// The finding the embedded validator states for a number below a schema's `minimum`: the
/// bound the schema declares and the number the content carries, both filled from the
/// documents the validation ran over.
fn below_minimum(minimum: i64, found: i64) -> String {
    format!(
        "numeric instance is lower than the required minimum (minimum: {minimum}, found: \
         {found})"
    )
}

/// The finding the embedded validator states for a value of the wrong primitive type: the
/// type the content carries and the ones the schema allows.
fn wrong_type(got: &str, allowed: &str) -> String {
    format!(
        "instance type ({got}) does not match any allowed primitive type (allowed: \
         [\\\"{allowed}\\\"])"
    )
}

/// What a row expects of the call its content drives.
enum Expect {
    /// The schema admits the content, so the version is minted.
    Admitted,
    /// It does not, so the call is refused. `node` is the node the refusal must name, and
    /// `finding` the full finding text where this keyword class has recorded wording — `None`
    /// leaves the evaluator's own report unasserted beyond the bracketed form.
    Refused {
        node: Option<&'static str>,
        finding: Option<String>,
    },
}

/// One row: a configuration body, the format it is written in, and what the schema the
/// document requires must do with it.
struct Row {
    case: &'static str,
    content: &'static str,
    format: &'static str,
    expect: Expect,
}

/// `CreateDocument` with `body`, returning `(status, body)`.
async fn create(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "CreateDocument", body).await
}

/// Create the document the configurations of a case are validated against, asserting it was
/// created: the schema document is not itself validated against anything.
async fn given_schema_document(router: &MultiServiceRouter, name: &str, content: &str) {
    let (status, response) = create(
        router,
        &json!({
            "Name": name,
            "Content": content,
            "DocumentType": CONFIGURATION_SCHEMA,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the required schema document {name:?} must be created, got {status} {response}"
    );
}

/// The `LatestVersion` a `DescribeDocument` of `name` reports.
async fn latest_version(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call(router, "DescribeDocument", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeDocument must succeed, got {status} {response}"
    );
    response["Document"]["LatestVersion"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Assert `response` is the modelled 400 `InvalidDocumentContent` carrying the bracketed
/// violation report the row expects.
fn assert_schema_refusal(
    case: &str,
    operation: &str,
    status: u16,
    response: &Value,
    node: Option<&str>,
    finding: Option<&str>,
) {
    assert_eq!(
        (status, error_code(response)),
        (400, "InvalidDocumentContent".to_string()),
        "case {case:?}: {operation} must answer the modelled 400 InvalidDocumentContent, got \
         {status} {response}"
    );
    let message = error_message(response);
    match (node, finding) {
        (Some(node), Some(finding)) => assert_eq!(
            message,
            violation_report(finding, node),
            "case {case:?}: {operation} must answer the validator's report, got {message:?}"
        ),
        (Some(node), None) => assert!(
            message.starts_with("[message: \"") && message.ends_with(&format!("- parent node: {node}]")),
            "case {case:?}: {operation} must carry the bracketed report naming {node:?}, got \
             {message:?}"
        ),
        (None, _) => assert!(
            message.starts_with("[message: \"") && message.ends_with(']'),
            "case {case:?}: {operation} must carry the bracketed report, got {message:?}"
        ),
    }
}

/// The rows every leg of the rule is driven over: the keyword that fails, the value that
/// fails it, and the format the body is written in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a number at the schema's own published lower bound, which bounds inclusively",
            content: r#"{"retries":0}"#,
            format: "JSON",
            expect: Expect::Admitted,
        },
        Row {
            case: "a number well inside the bound, beside the optional member",
            content: r#"{"retries":7,"name":"seven"}"#,
            format: "JSON",
            expect: Expect::Admitted,
        },
        Row {
            case: "a number one below the schema's published lower bound",
            content: r#"{"retries":-1}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: Some("/retries"),
                finding: Some(below_minimum(0, -1)),
            },
        },
        Row {
            case: "a number far below the schema's published lower bound",
            content: r#"{"retries":-42}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: Some("/retries"),
                finding: Some(below_minimum(0, -42)),
            },
        },
        Row {
            case: "a string where the schema declares an integer",
            content: r#"{"retries":"three"}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: Some("/retries"),
                finding: Some(wrong_type("string", "integer")),
            },
        },
        Row {
            case: "a number where the schema declares a string",
            content: r#"{"retries":1,"name":3}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: Some("/name"),
                finding: Some(wrong_type("integer", "string")),
            },
        },
        Row {
            case: "the member the schema requires missing",
            content: r#"{"name":"no retries"}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: Some(ROOT_NODE),
                finding: None,
            },
        },
        Row {
            case: "a property the schema does not allow",
            content: r#"{"retries":2,"extra":true}"#,
            format: "JSON",
            expect: Expect::Refused {
                node: None,
                finding: None,
            },
        },
        Row {
            // A top-level ARRAY is not a document tree this service stores at all, so it is
            // refused by the content reader before any required schema is applied — hence no
            // row here for one.
            case: "a conforming body written as YAML",
            content: "retries: 11\nname: eleven\n",
            format: "YAML",
            expect: Expect::Admitted,
        },
        Row {
            case: "a YAML body one below the schema's published lower bound",
            content: "retries: -2\n",
            format: "YAML",
            expect: Expect::Refused {
                node: Some("/retries"),
                finding: Some(below_minimum(0, -2)),
            },
        },
        Row {
            // A `TEXT` body carries no document tree, so there is nothing for a JSON Schema
            // to be applied to and nothing in such a body is refused for the schema.
            case: "a body written as free text, which carries no document tree at all",
            content: "retries = 1",
            format: "TEXT",
            expect: Expect::Admitted,
        },
    ]
}

/// RULE: every version `UpdateDocument` would append to a document that requires a schema
/// document is held to that schema — a content it rejects is refused
/// `InvalidDocumentContent` with the validator's bracketed report and leaves `LatestVersion`
/// at the last version the schema admitted.
#[tokio::test]
async fn an_update_is_held_to_the_schema_the_document_requires() {
    let router = router();
    let schema = "UpdateHeldToSchema";
    given_schema_document(&router, schema, RETRIES_SCHEMA).await;

    let document = "ConfigurationHeldToSchema";
    let (status, response) = create(
        &router,
        &json!({
            "Name": document,
            "Content": r#"{"retries":3}"#,
            "DocumentType": CONFIGURATION,
            "DocumentFormat": "JSON",
            "Requires": [{ "Name": schema, "Version": "1" }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the configuration the schema admits must be created, got {status} {response}"
    );

    // The version the create minted; each admitted row appends the next one, and each
    // refused row leaves it where it was.
    let mut minted = 1_u64;
    for row in rows() {
        let case = row.case;
        let (status, response) = call(
            &router,
            "UpdateDocument",
            &json!({
                "Name": document,
                "Content": row.content,
                "DocumentFormat": row.format,
                "DocumentVersion": "$LATEST",
            }),
        )
        .await;
        match &row.expect {
            Expect::Admitted => {
                minted += 1;
                assert_eq!(
                    (status, response["DocumentDescription"]["DocumentVersion"].clone()),
                    (200, json!(minted.to_string())),
                    "case {case:?}: the schema admits the content, so the version is minted, \
                     got {status} {response}"
                );
            }
            Expect::Refused { node, finding } => assert_schema_refusal(
                case,
                "UpdateDocument",
                status,
                &response,
                *node,
                finding.as_deref(),
            ),
        }
        assert_eq!(
            latest_version(&router, case, document).await,
            minted.to_string(),
            "case {case:?}: LatestVersion must stay at the last version the schema admitted"
        );
    }
}

/// RULE: the same schema decides the CREATE — a configuration whose content the document it
/// requires rejects is refused `InvalidDocumentContent` and mints no document at all, so the
/// name it was refused under is still free.
#[tokio::test]
async fn a_create_is_held_to_the_schema_the_document_requires() {
    let router = router();
    let schema = "CreateHeldToSchema";
    given_schema_document(&router, schema, RETRIES_SCHEMA).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("CreateHeldToSchema{index}");
        let (status, response) = create(
            &router,
            &json!({
                "Name": name,
                "Content": row.content,
                "DocumentType": CONFIGURATION,
                "DocumentFormat": row.format,
                "Requires": [{ "Name": schema }],
            }),
        )
        .await;
        match &row.expect {
            Expect::Admitted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the schema admits the content, so the document is created, \
                     got {status} {response}"
                );
                assert_eq!(
                    latest_version(&router, case, &name).await,
                    "1",
                    "case {case:?}: the created document holds the version the create minted"
                );
            }
            Expect::Refused { node, finding } => {
                assert_schema_refusal(
                    case,
                    "CreateDocument",
                    status,
                    &response,
                    *node,
                    finding.as_deref(),
                );
                let (read_status, read) =
                    call(&router, "DescribeDocument", &json!({ "Name": name })).await;
                assert_eq!(
                    (read_status, error_code(&read)),
                    (400, "InvalidDocument".to_string()),
                    "case {case:?}: a refused create mints no document, got {read_status} {read}"
                );
            }
        }
    }
}

/// RULE: the schema a content is held to is the one carried by the VERSION of the required
/// document the requirement is against — so the bound a refusal reports is read off that
/// version's schema rather than being any one body's number.
///
/// The required document is given a second version declaring a different lower bound and that
/// version is made its default, so one configuration requires version 1 and another the
/// version in force; the same content is admitted by one and refused by the other.
#[tokio::test]
async fn the_requirement_decides_which_version_of_the_schema_the_content_is_held_to() {
    let router = router();
    let schema = "VersionedRequiredSchema";
    given_schema_document(&router, schema, RETRIES_SCHEMA).await;
    let (status, response) = call(
        &router,
        "UpdateDocument",
        &json!({
            "Name": schema,
            "Content": RETRIES_SCHEMA_SECOND_VERSION,
            "DocumentVersion": "$LATEST",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the required document's second version must be appended, got {status} {response}"
    );
    let (status, response) = call(
        &router,
        "UpdateDocumentDefaultVersion",
        &json!({ "Name": schema, "DocumentVersion": "2" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the required document's default version must move to its second, got {status} \
         {response}"
    );

    // (case, the Requires list, the bound the schema that requirement resolves to declares)
    let rows: Vec<(&str, Value, i64)> = vec![
        (
            "a requirement against the first version, which declares the lower bound of 0",
            json!([{ "Name": schema, "Version": "1" }]),
            0,
        ),
        (
            "a requirement naming no version, which is against the version in force",
            json!([{ "Name": schema }]),
            10,
        ),
        (
            "a requirement against the second version by number",
            json!([{ "Name": schema, "Version": "2" }]),
            10,
        ),
    ];

    // One content, held to each requirement: inside the first version's bound and below the
    // second's.
    let content = r#"{"retries":5}"#;
    for (index, (case, requires, minimum)) in rows.iter().enumerate() {
        let name = format!("VersionedRequirement{index}");
        let (status, response) = create(
            &router,
            &json!({
                "Name": name,
                "Content": content,
                "DocumentType": CONFIGURATION,
                "Requires": requires,
            }),
        )
        .await;
        if *minimum <= 5 {
            assert_eq!(
                status, 200,
                "case {case:?}: the schema that version carries admits the content, got \
                 {status} {response}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "InvalidDocumentContent".to_string(),
                violation_report(&below_minimum(*minimum, 5), "/retries"),
            ),
            "case {case:?}: the refusal must report the bound that version's schema declares, \
             got {status} {response}"
        );
    }
}
