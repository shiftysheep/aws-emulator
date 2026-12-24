// SPDX-License-Identifier: CC0-1.0

//! What identifies an `AWS::AppSync::GraphQLSchema` a stack deployed — end to end over the
//! awsQuery wire.
//!
//! RULE: a property a resource type's schema states as its PRIMARY IDENTIFIER, and for which the
//! owning service assigns no value, is an input a declaration may state — so the deployment
//! carries it out as written and the stack publishes exactly that value for the resource,
//! through `Ref` and through the attribute the type publishes it as, while a declaration that
//! states none is published under the identifier the type's own rule builds (for a schema, the
//! API it is installed on with the type's own segment appended, AWS AppSync addressing a schema
//! by its API alone). Either way the document the declaration states is installed on the API it
//! names.
//!
//! Why it matters: a template that carries a resource's own id beside its inputs — what a
//! generator, an exported stack or a hand-edited template routinely does — deploys on AWS. A
//! deployment that refused it would refuse a template AWS accepts, leaving no resource at all,
//! every dependent output unavailable and the whole stack rolled back.
//!
//! The rows differ along what the rule generalises over: whether the declaration states the
//! identifier, the form the stated value takes (plain text, text an `Fn::Sub` composes), and
//! whether the stack carries another schema of its own beside it — so a stack mixing both kinds
//! publishes each resource under its own identity.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_event_and_merged_api_resources::appsync;
use crate::harness::{
    create_stack, physical_resource_id, router, settled_stack, xml_blocks, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The segment the identifier of a schema whose declaration states none ends in. Source:
/// `state::template::APPSYNC_GRAPHQL_SCHEMA_ID_SUFFIX`.
const GRAPHQL_SCHEMA_SUFFIX: &str = "GraphQLSchema";

/// The logical ids the template declares its two APIs and their two schemas under.
const PLAIN_API: &str = "Plain";
const PLACED_API: &str = "Placed";
const PLAIN_SCHEMA: &str = "PlainSchema";
const PLACED_SCHEMA: &str = "PlacedSchema";

/// The field each API's own schema declares, so the document installed on one API is told from
/// the document installed on the other.
const PLAIN_FIELD: &str = "plain";
const PLACED_FIELD: &str = "placed";

/// One row: how the schema that carries an identifier states it, and the value the stack must
/// then publish for that resource.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Id` property the placed schema declares, as the template writes it.
    stated: Value,
    /// The text that declaration resolves to, which is what the stack must publish.
    identifier: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an identifier stated as plain text",
            stack: "appsync-schema-id-plain-text",
            stated: json!("placed-schema-id"),
            identifier: "placed-schema-id",
        },
        Row {
            case: "an identifier composed by an expression this service evaluates",
            stack: "appsync-schema-id-substituted",
            stated: json!({ "Fn::Sub": "${AWS::Region}-placed-schema" }),
            identifier: "us-east-1-placed-schema",
        },
    ]
}

/// A template declaring two GraphQL APIs and a schema on each: one schema stating the identifier
/// `stated`, the other stating none at all.
fn template(stated: &Value) -> String {
    json!({
        "Resources": {
            PLAIN_API: {
                "Type": "AWS::AppSync::GraphQLApi",
                "Properties": { "Name": "schema-id-plain", "AuthenticationType": "API_KEY" },
            },
            PLACED_API: {
                "Type": "AWS::AppSync::GraphQLApi",
                "Properties": { "Name": "schema-id-placed", "AuthenticationType": "API_KEY" },
            },
            PLAIN_SCHEMA: {
                "Type": "AWS::AppSync::GraphQLSchema",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": [PLAIN_API, "ApiId"] },
                    "Definition": format!("type Query {{ {PLAIN_FIELD}: String }}"),
                },
            },
            PLACED_SCHEMA: {
                "Type": "AWS::AppSync::GraphQLSchema",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": [PLACED_API, "ApiId"] },
                    "Id": stated,
                    "Definition": format!("type Query {{ {PLACED_FIELD}: String }}"),
                },
            },
        },
        "Outputs": {
            "PlainApiIdOut": { "Value": { "Fn::GetAtt": [PLAIN_API, "ApiId"] } },
            "PlacedApiIdOut": { "Value": { "Fn::GetAtt": [PLACED_API, "ApiId"] } },
            "PlainSchemaRef": { "Value": { "Ref": PLAIN_SCHEMA } },
            "PlainSchemaId": { "Value": { "Fn::GetAtt": [PLAIN_SCHEMA, "Id"] } },
            "PlacedSchemaRef": { "Value": { "Ref": PLACED_SCHEMA } },
            "PlacedSchemaId": { "Value": { "Fn::GetAtt": [PLACED_SCHEMA, "Id"] } },
        },
    })
    .to_string()
}

/// The stack's outputs keyed by `OutputKey`.
fn outputs_of(case: &str, described: &str) -> BTreeMap<String, String> {
    let outputs = xml_blocks(described, "Outputs").first().cloned().unwrap_or_default();
    let read: BTreeMap<String, String> = xml_blocks(&outputs, "member")
        .into_iter()
        .filter_map(|entry| {
            Some((
                xml_text(&entry, "OutputKey")?,
                xml_text(&entry, "OutputValue").unwrap_or_default(),
            ))
        })
        .collect();
    assert!(
        !read.is_empty(),
        "case {case:?}: expected the stack to publish its outputs, got {described}"
    );
    read
}

/// One output's value, or a panic naming the case and what was there.
fn output(outputs: &BTreeMap<String, String>, key: &str, case: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the output {key:?}, got {outputs:?}"))
}

/// The one field AWS AppSync reports on the `Query` type of the API `api_id`, read back through
/// that service's own `GetType` — which is how the document installed on one API is told from the
/// document installed on the other.
async fn served_query(router: &MultiServiceRouter, case: &str, api_id: &str) -> String {
    let uri = format!("/v1/apis/{api_id}/types/Query?format=SDL");
    let (code, read) = appsync(router, &uri).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetType({uri:?}) must answer 200, got {code} {read}"
    );
    read.get("type")
        .and_then(|declared| declared.get("definition"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every row: the stack deploys, the schema that stated an identifier is published under exactly
/// that value — by `Ref`, by `Fn::GetAtt Id` and as its physical id — the schema that stated none
/// is published under the identifier built on its own API, and each API serves the document its
/// own schema resource declared.
#[tokio::test]
async fn a_declared_schema_identifier_is_what_the_stack_publishes() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &template(&row.stated), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {settled:?} ({described})"
        );

        let outputs = outputs_of(case, &described);
        let plain_api = output(&outputs, "PlainApiIdOut", case);
        let placed_api = output(&outputs, "PlacedApiIdOut", case);

        // THE RULE: the stated identifier is what the stack publishes for that resource, through
        // every one of the three ways a client reads it.
        let published = (
            output(&outputs, "PlacedSchemaRef", case),
            output(&outputs, "PlacedSchemaId", case),
            physical_resource_id(&router, case, row.stack, PLACED_SCHEMA).await,
        );
        let expected = (
            row.identifier.to_string(),
            row.identifier.to_string(),
            row.identifier.to_string(),
        );
        assert_eq!(
            published, expected,
            "case {case:?}: expected the declared identifier {expected:?}, got {published:?}"
        );

        // ...and the schema that stated none is published under the identifier its type's own
        // rule builds: the API it is installed on, with the type's segment appended.
        let built = format!("{plain_api}{GRAPHQL_SCHEMA_SUFFIX}");
        let published = (
            output(&outputs, "PlainSchemaRef", case),
            output(&outputs, "PlainSchemaId", case),
            physical_resource_id(&router, case, row.stack, PLAIN_SCHEMA).await,
        );
        let expected = (built.clone(), built.clone(), built.clone());
        assert_eq!(
            published, expected,
            "case {case:?}: expected the identifier built on the API {expected:?}, got \
             {published:?}"
        );
        assert_ne!(
            placed_api, plain_api,
            "case {case:?}: expected two APIs of their own, got {outputs:?}"
        );

        // Each API serves the document its OWN schema resource declared: the stated identifier
        // addresses the resource, it does not move the schema anywhere.
        for (api_id, field, other) in [
            (&plain_api, PLAIN_FIELD, PLACED_FIELD),
            (&placed_api, PLACED_FIELD, PLAIN_FIELD),
        ] {
            let served = served_query(&router, case, api_id).await;
            assert!(
                served.contains(field) && !served.contains(other),
                "case {case:?}: expected the API {api_id} to serve the field {field:?} alone, \
                 got {served:?}"
            );
        }
    }
}
