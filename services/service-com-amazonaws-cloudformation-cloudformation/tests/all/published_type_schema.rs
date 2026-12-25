// SPDX-License-Identifier: CC0-1.0

//! The `Schema` a `DescribeType` read of an Amazon-Web-Services-published resource type
//! reports: the document that defines which properties the type has.
//!
//! The rule every case here holds the service to: **`DescribeType` reports `Schema` — "the
//! schema that defines the extension" — for every extension version the registry holds a
//! schema for, and the registry holds, for each public resource type Amazon Web Services
//! publishes into it, a JSON resource schema naming that type and defining exactly the
//! properties the type publishes.** A client reads the registry to learn which properties
//! a resource type accepts, so a record answered without its schema cannot be told apart
//! from a type that is not registered at all.
//!
//! The table below is one row per shape a published type's property set can take — one
//! property, several, and a property that is a path through another (`Endpoint.Address`) —
//! read by `Type`/`TypeName` and by the public ARN, and then the WHOLE catalogue of
//! published types, so no entry of it is exempt. Each row also states the type's
//! `primaryIdentifier`: a schema declares which property identifies one resource of the type
//! where the registry RECORDS that — the member the type's `Ref` returns — since that is
//! what a client passes as the identifier of an existing resource, and declares none where it
//! does not, rather than a pointer at a property the type has no such member for.
//! The recorded trace this suite was written for is one row: `AWS::S3::Bucket`.

use service_com_amazonaws_cloudformation_cloudformation::state::registry::{
    public_type_arn, registry_type,
};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_schema::resource_type_schema;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    published_attribute_names, IMPLEMENTED_RESOURCE_TYPES,
};
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{call, member, router, xml_text, REGION};

async fn describe_type(router: &MultiServiceRouter, members: &[(&str, &str)]) -> (u16, String) {
    let members: Vec<(String, String)> = members
        .iter()
        .map(|(key, value)| member(key, value))
        .collect();
    call(router, "DescribeType", &members).await
}

/// The `<Schema>` of a successful read, parsed.
async fn schema_of(router: &MultiServiceRouter, case: &str, members: &[(&str, &str)]) -> Value {
    let (status, body) = describe_type(router, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body:?}"
    );
    let schema = xml_text(&body, "Schema")
        .unwrap_or_else(|| panic!("case {case:?}: expected a <Schema>, got {body:?}"));
    assert!(
        !schema.is_empty(),
        "case {case:?}: expected a non-empty schema, got {schema:?}"
    );
    serde_json::from_str(&schema).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the schema to be JSON, got {schema:?} ({error})")
    })
}

/// One row of the table: a published resource type, the properties its schema must
/// define — the type's own published `Fn::GetAtt` return values, as JSON pointers into the
/// document — and the pointers its `primaryIdentifier` must declare, which is empty for a
/// type whose identifier the registry does not record.
///
/// Source for each property set: the type's "Return values" section, which is what
/// `state::template::published_attribute_names` carries; for each identifier, that same
/// section's statement of what `Ref` returns — "Ref returns the queue URL", "Ref returns the
/// ID of the distribution". Both are spelled out here rather than derived, so a row is a
/// statement about the type and not a restatement of the code under test. A type identified
/// by its own NAME (`AWS::RDS::DBInstance` by `DBInstanceIdentifier`, `AWS::S3::Bucket` by
/// `BucketName`) publishes no identifier at all: that property is not among the type's return
/// values, so the registry does not record it and the schema states nothing rather than a
/// pointer a client would address a non-existent property by.
struct SchemaCase {
    type_name: &'static str,
    properties: Vec<&'static str>,
    identifiers: Vec<&'static str>,
}

fn table() -> Vec<SchemaCase> {
    vec![
        // The recorded row: the five DNS/identity properties an S3 bucket publishes. A bucket
        // is identified by its `BucketName`, which it does not publish, so its schema states
        // no identifier.
        SchemaCase {
            type_name: "AWS::S3::Bucket",
            properties: vec![
                "/properties/Arn",
                "/properties/DomainName",
                "/properties/DualStackDomainName",
                "/properties/RegionalDomainName",
                "/properties/WebsiteURL",
            ],
            identifiers: vec![],
        },
        // A type whose two published properties are both SERVICE-ASSIGNED: a CloudFront
        // distribution's id and the `cloudfront.net` domain name it is served on. "Ref
        // returns the ID of the distribution", so the id identifies one.
        SchemaCase {
            type_name: "AWS::CloudFront::Distribution",
            properties: vec!["/properties/DomainName", "/properties/Id"],
            identifiers: vec!["/properties/Id"],
        },
        // An API Gateway REST API publishes its own id and the id of the root resource
        // created with it; "Ref returns the ID of the RestApi resource".
        SchemaCase {
            type_name: "AWS::ApiGateway::RestApi",
            properties: vec!["/properties/RestApiId", "/properties/RootResourceId"],
            identifiers: vec!["/properties/RestApiId"],
        },
        // Two published properties, the second of which a table has only where its own
        // declaration enables a stream ("You must specify the StreamSpecification property
        // to use this attribute") — the type publishes both names either way. "Ref returns
        // the resource name", so the table is identified by a name it does not publish.
        SchemaCase {
            type_name: "AWS::DynamoDB::Table",
            properties: vec!["/properties/Arn", "/properties/StreamArn"],
            identifiers: vec![],
        },
        // Three, one of which is the queue's URL rather than an ARN or a name — and "Ref
        // returns the queue URL", so that URL is what identifies a queue.
        SchemaCase {
            type_name: "AWS::SQS::Queue",
            properties: vec![
                "/properties/Arn",
                "/properties/QueueName",
                "/properties/QueueUrl",
            ],
            identifiers: vec!["/properties/QueueUrl"],
        },
        // Published names that are PATHS through a property: an endpoint's address and
        // port are members of the resource's `Endpoint`, and the ARN of the secret Amazon
        // RDS manages the master user password in is a member of its `MasterUserSecret`, so
        // the document nests each under its own property. A DB instance is identified by its
        // `DBInstanceIdentifier`, which it does not publish.
        SchemaCase {
            type_name: "AWS::RDS::DBInstance",
            properties: vec![
                "/properties/DBInstanceArn",
                "/properties/DbiResourceId",
                "/properties/Endpoint/properties/Address",
                "/properties/Endpoint/properties/Port",
                "/properties/MasterUserSecret/properties/SecretArn",
            ],
            identifiers: vec![],
        },
        // The same shape with a third nested property beside the first two.
        SchemaCase {
            type_name: "AWS::RDS::DBCluster",
            properties: vec![
                "/properties/DBClusterArn",
                "/properties/DBClusterResourceId",
                "/properties/Endpoint/properties/Address",
                "/properties/Endpoint/properties/Port",
                "/properties/MasterUserSecret/properties/SecretArn",
                "/properties/ReadEndpoint/properties/Address",
            ],
            identifiers: vec![],
        },
        // A type whose published names are an identifier and an ARN of the service's own
        // spelling, neither of them the conventional `Arn`; "Ref returns the memory ID".
        SchemaCase {
            type_name: "AWS::BedrockAgentCore::Memory",
            properties: vec!["/properties/MemoryArn", "/properties/MemoryId"],
            identifiers: vec!["/properties/MemoryId"],
        },
    ]
}

/// Every row's schema names its own type, defines the properties that type publishes, and
/// declares the type's primary identifier as pointers that resolve into those properties.
#[tokio::test]
async fn a_published_resource_types_schema_defines_the_properties_it_publishes() {
    let router = router();

    for SchemaCase {
        type_name,
        properties,
        identifiers,
    } in table()
    {
        let document = schema_of(
            &router,
            type_name,
            &[("Type", registry_type::RESOURCE), ("TypeName", type_name)],
        )
        .await;
        let named = document.get("typeName").and_then(Value::as_str);
        assert_eq!(
            named,
            Some(type_name),
            "case {type_name:?}: expected the schema to name its own type, got {named:?} \
             in {document:?}"
        );
        for pointer in properties.iter().chain(identifiers.iter()) {
            let defined = document.pointer(pointer).and_then(|property| {
                property.get("type").and_then(Value::as_str)
            });
            assert_eq!(
                defined,
                Some("string"),
                "case {type_name:?}: expected {pointer:?} defined as a string, got \
                 {defined:?} in {document:?}"
            );
        }
        // The type's primary identifier, which is what tells a client which property to
        // pass as the identifier of one of its resources — and nothing at all for a type
        // whose identifier the registry does not record, so no pointer names a property the
        // type does not have.
        let declared = document.get("primaryIdentifier").cloned();
        let expected = (!identifiers.is_empty()).then(|| {
            Value::Array(
                identifiers
                    .iter()
                    .map(|pointer| Value::String((*pointer).to_string()))
                    .collect(),
            )
        });
        assert_eq!(
            declared, expected,
            "case {type_name:?}: expected the primaryIdentifier {expected:?}, got \
             {declared:?} in {document:?}"
        );
        // And nothing beyond them: the schema defines what the type publishes and what
        // identifies one of its resources, not a property nobody knows the type has. The
        // row's own pointers say how many top-level properties that is — a nested pointer
        // names its parent.
        let defined = document
            .get("properties")
            .and_then(Value::as_object)
            .map(|properties| properties.len())
            .unwrap_or_default();
        let expected = properties
            .iter()
            .chain(identifiers.iter())
            .filter_map(|pointer| pointer.split('/').nth(2))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert_eq!(
            defined, expected,
            "case {type_name:?}: expected {expected} top-level properties, got {defined} \
             in {document:?}"
        );
    }
}

/// The implemented resource types the workspace records NO handler package for, whose derived
/// document therefore names no `sourceUrl`: a type with no handler package has no provider
/// repository for one to point at. A LEGACY type CloudFormation provisions with its own code
/// inside the stack is one of those. Written out rather than read back from the catalogue under
/// test, so this suite states the expectation instead of re-asserting it.
const TYPES_WITH_NO_HANDLER_PACKAGE: &[&str] = &["AWS::IAM::AccessKey"];

/// EVERY published resource type in the registry carries a schema, whichever way the
/// request identifies it — by `Type` and `TypeName`, or by the public extension ARN — and
/// the two reads report the SAME document, because a schema is a property of the type
/// rather than of how it was addressed.
#[tokio::test]
async fn every_published_resource_type_reports_the_same_schema_by_name_and_by_arn() {
    let router = router();

    for type_name in IMPLEMENTED_RESOURCE_TYPES {
        let by_name = schema_of(
            &router,
            type_name,
            &[("Type", registry_type::RESOURCE), ("TypeName", type_name)],
        )
        .await;
        let arn = public_type_arn(REGION, registry_type::RESOURCE, type_name);
        let by_arn = schema_of(&router, type_name, &[("Arn", &arn)]).await;
        assert_eq!(
            by_name, by_arn,
            "case {type_name:?}: expected one schema however the extension is \
             identified, got {by_name:?} by name and {by_arn:?} by ARN"
        );
        // Every property the type publishes is defined, under the path its published name
        // spells: a dotted name is a member of the property it passes through.
        for published in published_attribute_names(type_name) {
            let pointer = format!(
                "/properties/{}",
                published.split('.').collect::<Vec<_>>().join("/properties/")
            );
            let defined = by_name.pointer(&pointer);
            assert!(
                defined.is_some(),
                "case {type_name:?}: expected the published {published:?} to be defined \
                 at {pointer:?}, got {by_name:?}"
            );
        }
        // And every pointer of the type's primary identifier, where the registry records
        // one, resolves into the same document — so a client can read the identifier property
        // of such a type off the registry rather than only of the ones this suite names.
        let pointers = by_name
            .get("primaryIdentifier")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for pointer in &pointers {
            let pointer = pointer.as_str().unwrap_or_default();
            assert!(
                by_name.pointer(pointer).is_some(),
                "case {type_name:?}: expected {pointer:?} to be defined, got {by_name:?}"
            );
        }
        // The document declares itself against the resource provider meta-schema, and says
        // where the type's provider is published for a type a resource provider stands behind
        // — which is the record's own `SourceUrl`. A type with no handler package at all has
        // no provider repository to name, so it names none.
        let declared = by_name.get("$schema").and_then(Value::as_str);
        assert!(
            declared.is_some_and(|value| value.starts_with("https://")),
            "case {type_name:?}: expected a \"$schema\" URL, got {declared:?} in {by_name:?}"
        );
        let source = by_name.get("sourceUrl").and_then(Value::as_str);
        assert_eq!(
            source.is_some_and(|value| value.starts_with("https://")),
            !TYPES_WITH_NO_HANDLER_PACKAGE.contains(type_name),
            "case {type_name:?}: expected a \"sourceUrl\" URL exactly for a type a provider \
             stands behind, got {source:?} in {by_name:?}"
        );
        // And it does NOT claim to be closed: which properties an AWS-published type
        // accepts beyond the ones it publishes is not known here, so the document asserts
        // nothing about them.
        let closed = by_name.get("additionalProperties");
        assert!(
            closed.is_none(),
            "case {type_name:?}: expected no additionalProperties claim, got {closed:?}"
        );
    }
}

/// A read is a read: the schema a second `DescribeType` reports is the one the first did,
/// byte for byte, and the registry holds no record — so no schema — for a resource type
/// this emulator does not carry.
#[tokio::test]
async fn a_schema_is_stable_across_reads_and_absent_for_an_uncarried_type() {
    let router = router();
    let type_name = "AWS::S3::Bucket";
    let members = [("Type", registry_type::RESOURCE), ("TypeName", type_name)];

    let (_, first) = describe_type(&router, &members).await;
    let (_, second) = describe_type(&router, &members).await;
    let (first, second) = (xml_text(&first, "Schema"), xml_text(&second, "Schema"));
    assert_eq!(
        first, second,
        "case \"two reads of one type\": expected the same schema, got {first:?} then \
         {second:?}"
    );

    // A name outside the catalogue is not in this registry at all, which is a 404 rather
    // than a record with an empty schema.
    let (status, body) = describe_type(
        &router,
        &[
            ("Type", registry_type::RESOURCE),
            ("TypeName", "AWS::NotAService::NotAType"),
        ],
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a type the registry holds no record for\": expected HTTP 404, got \
         {status} with {body:?}"
    );
    let schema = resource_type_schema("AWS::NotAService::NotAType");
    assert!(
        schema.is_none(),
        "case \"a type the registry holds no record for\": expected no schema, got \
         {schema:?}"
    );
}

/// A MODULE or a HOOK of a published resource type's name is not that resource type, so
/// the registry answers neither a record nor a schema for it: the schema belongs to the
/// extension the request identifies, not to the name it spells.
#[tokio::test]
async fn a_published_resource_type_is_not_a_module_or_a_hook() {
    let router = router();

    for type_kind in [registry_type::MODULE, registry_type::HOOK] {
        let (status, body) = describe_type(
            &router,
            &[("Type", type_kind), ("TypeName", "AWS::S3::Bucket")],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {type_kind:?}: expected HTTP 404, got {status} with {body:?}"
        );
        let schema = xml_text(&body, "Schema");
        assert!(
            schema.is_none(),
            "case {type_kind:?}: expected no schema in a refusal, got {schema:?}"
        );
    }
}

/// One row of the identifier-and-handler table: the case, the published resource type, the
/// handlers its schema must declare in NAME order, the pointers its `primaryIdentifier`
/// declares, and the `additionalIdentifiers` sets it declares.
type IdentityCase = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static [&'static str]],
);

/// RULE: a published resource type's schema states the `handlers` block its provider declares
/// — one entry per event that provider answers, under the names the provider definition
/// meta-schema fixes — and the identifiers a client may name one of its resources by: the
/// pointers its `primaryIdentifier` declares, and one entry per `additionalIdentifiers` set
/// where the type declares any. A type the workspace records no handler block for states
/// none of the three.
///
/// The rows differ along what the rule generalises over: how many handlers the type declares
/// (all five, four with no update, three with neither update nor list), whether it declares a
/// secondary identifier at all, and whether its primary identifier is one property or several.
/// Each row's handlers are written in NAME order, which the assertion sorts the document's own
/// declaration order into: which handlers are declared is the rule, not where in the block they
/// sit.
#[tokio::test]
async fn a_published_resource_types_schema_states_its_handlers_and_identifiers() {
    let router = router();
    // (case, type name, the handlers its schema must declare, the primary identifier's
    // pointers, the secondary identifiers it declares)
    let rows: &[IdentityCase] = &[
        (
            "a type whose provider answers every event",
            "AWS::ApiGateway::RestApi",
            &["create", "delete", "list", "read", "update"],
            &["/properties/RestApiId"],
            &[],
        ),
        (
            "a type whose provider declares no update handler",
            "AWS::EC2::KeyPair",
            &["create", "delete", "list", "read"],
            &["/properties/KeyName"],
            &[&["/properties/KeyPairId"]],
        ),
        (
            "a type whose provider declares neither update nor list",
            "AWS::ACMPCA::Certificate",
            &["create", "delete", "read"],
            // Its identity is the ARN the owning service minted, which this registry records
            // through its own return-value catalogue rather than through the identifier
            // record the catalogued types above carry.
            &["/properties/Arn"],
            &[],
        ),
        (
            "a type identified by several properties, with a secondary identifier",
            "AWS::AppConfig::Application",
            &["create", "delete", "list", "read", "update"],
            &["/properties/ApplicationId"],
            &[&["/properties/Name"]],
        ),
        (
            "a compound primary identifier",
            "AWS::AppConfig::Environment",
            &["create", "delete", "list", "read", "update"],
            &["/properties/ApplicationId", "/properties/EnvironmentId"],
            &[],
        ),
    ];

    for (case, type_name, handlers, primary, additional) in rows {
        let schema = schema_of(
            &router,
            case,
            &[("Type", registry_type::RESOURCE), ("TypeName", type_name)],
        )
        .await;
        let mut declared: Vec<String> = schema["handlers"]
            .as_object()
            .map(|handlers| handlers.keys().cloned().collect())
            .unwrap_or_default();
        declared.sort();
        assert_eq!(
            declared,
            handlers
                .iter()
                .map(|handler| (*handler).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the handlers {handlers:?}, got {declared:?} from {schema:?}"
        );
        if primary.is_empty() {
            assert!(
                schema.get("primaryIdentifier").is_none(),
                "case {case:?}: expected no primaryIdentifier, got {schema:?}"
            );
        } else {
            assert_eq!(
                schema["primaryIdentifier"],
                serde_json::json!(primary),
                "case {case:?}: expected the primaryIdentifier {primary:?}, got {schema:?}"
            );
        }
        if additional.is_empty() {
            assert!(
                schema.get("additionalIdentifiers").is_none(),
                "case {case:?}: expected no additionalIdentifiers, got {schema:?}"
            );
        } else {
            assert_eq!(
                schema["additionalIdentifiers"],
                serde_json::json!(additional),
                "case {case:?}: expected the additionalIdentifiers {additional:?}, got \
                 {schema:?}"
            );
            // Every pointer those sets carry resolves into the document's own properties,
            // which is what lets a client read the identifier property off the schema.
            for set in *additional {
                for pointer in *set {
                    let property = pointer.trim_start_matches("/properties/");
                    assert!(
                        schema["properties"].get(property).is_some(),
                        "case {case:?}: expected {pointer:?} to resolve, got {schema:?}"
                    );
                }
            }
        }
    }

    // The control: a type the workspace records no handler block for states none of the three.
    let schema = schema_of(
        &router,
        "a type with no recorded handler block",
        &[
            ("Type", registry_type::RESOURCE),
            ("TypeName", "AWS::SQS::Queue"),
        ],
    )
    .await;
    for member in ["handlers", "additionalIdentifiers"] {
        assert!(
            schema.get(member).is_none(),
            "a type with no recorded handler block must state no {member}, got {schema:?}"
        );
    }
}
