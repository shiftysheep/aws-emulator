// SPDX-License-Identifier: CC0-1.0

//! Every AWS Glue resource type this emulator serves is one a template may DECLARE, and the
//! catalogue entries behind each say how a resource of it is identified.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted** — the half
//! of the rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`,
//! which pins the other direction: a type CloudFormation does NOT know is refused
//! `Template format error: Unrecognized resource types: [<types>]`, and that refusal must never
//! be the answer for a type AWS publishes.
//!
//! What the stack then DOES with each declaration — the call to AWS Glue's own create, the
//! entity that service holds afterwards, and its removal with the stack — needs that service
//! mounted beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_glue_catalog_resources.rs`). This suite
//! asserts admission and identity alone, which is what a client sees before any resource is
//! attempted.
//!
//! The rows differ along what the rule generalises over: the KIND of entity (a named resource
//! of AWS Glue, a resource identified by several values together, a record identified by what
//! it is ON, and one whose identifier that service MINTS), where the declaration states the
//! entity's name, and the template spelling (JSON and YAML).

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    composite_identity, identity_is_service_assigned,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text, ACCOUNT_ID};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// Every AWS Glue resource type the "AWS resource and property types reference" publishes and
/// this emulator serves, spelled as that reference spells it.
const GLUE_TYPES: &[&str] = &[
    "AWS::Glue::Classifier",
    "AWS::Glue::Connection",
    "AWS::Glue::ConnectionType",
    "AWS::Glue::Crawler",
    "AWS::Glue::CustomEntityType",
    "AWS::Glue::DataCatalogEncryptionSettings",
    "AWS::Glue::DataQualityRuleset",
    "AWS::Glue::Database",
    "AWS::Glue::IntegrationResourceProperty",
    "AWS::Glue::Job",
    "AWS::Glue::Partition",
    "AWS::Glue::Registry",
    "AWS::Glue::Schema",
    "AWS::Glue::SchemaVersion",
    "AWS::Glue::SchemaVersionMetadata",
    "AWS::Glue::SecurityConfiguration",
    "AWS::Glue::Table",
    "AWS::Glue::TableOptimizer",
    "AWS::Glue::Trigger",
    "AWS::Glue::UserDefinedFunction",
    "AWS::Glue::Workflow",
];

/// The AWS Glue types whose `Ref` is an identifier no naming rule computes a stand-in for: a
/// registry's and a schema set's ARN carry the five-character id AWS Glue assigns the registry,
/// a schema version carries the UUID its registration answered, a connector registration carries
/// the `ConnectionTypeArn` that service built, and a user-defined function carries the Data
/// Catalog's ARN for one, where the rules compute the function's NAME.
const MINTED_IDENTITY_TYPES: &[&str] = &[
    "AWS::Glue::ConnectionType",
    "AWS::Glue::Registry",
    "AWS::Glue::Schema",
    "AWS::Glue::SchemaVersion",
    "AWS::Glue::UserDefinedFunction",
];

/// The type whose identifier is SEVERAL values together — the catalog, the database, the table
/// and the partition's own values, which every AWS Glue call on one takes.
const PARTITION: &str = "AWS::Glue::Partition";

/// One row: a template body declaring one or more of the types, and the stack name it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The catalog's singleton encryption configuration, a connector registration and a
        // custom entity type: three types with nothing in common but the namespace.
        Row {
            case: "catalog encryption settings, a connection type and a custom entity type",
            stack_name: "glue-catalog-settings",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Encryption": {{"Type": "AWS::Glue::DataCatalogEncryptionSettings",
                         "Properties": {{"CatalogId": "{ACCOUNT_ID}",
                           "DataCatalogEncryptionSettings": {{
                             "EncryptionAtRest": {{"CatalogEncryptionMode": "DISABLED"}}}}}}}},
                       "Connector": {{"Type": "AWS::Glue::ConnectionType",
                         "Properties": {{"ConnectionType": "SIM2REAL",
                           "IntegrationType": "ZERO_ETL",
                           "Description": "a registered connector"}}}},
                       "Entity": {{"Type": "AWS::Glue::CustomEntityType",
                         "Properties": {{"Name": "account-number",
                           "RegexString": "[0-9]{{3}}",
                           "ContextWords": ["account"]}}}}}},
                     "Outputs": {{"Catalog": {{"Value": {{"Ref": "Encryption"}}}}}}}}"#
            ),
        },
        // The schema registry family, with the version and the metadata pair on it.
        Row {
            case: "a registry, a schema, a schema version and the metadata on it",
            stack_name: "glue-schema-registry",
            template: r#"{"Resources": {
                     "Reg": {"Type": "AWS::Glue::Registry",
                       "Properties": {"Name": "contracts"}},
                     "Sch": {"Type": "AWS::Glue::Schema",
                       "Properties": {"Registry": {"Arn": {"Ref": "Reg"}},
                         "Name": "events", "DataFormat": "AVRO",
                         "SchemaDefinition": "{\"type\":\"string\"}"}},
                     "Ver": {"Type": "AWS::Glue::SchemaVersion",
                       "Properties": {"Schema": {"SchemaArn": {"Ref": "Sch"}},
                         "SchemaDefinition": "{\"type\":\"string\"}"}},
                     "Meta": {"Type": "AWS::Glue::SchemaVersionMetadata",
                       "Properties": {"SchemaVersionId": {"Ref": "Ver"},
                         "Key": "owner", "Value": "platform"}}}}"#
                .to_string(),
        },
        // The YAML spelling, with a partition, a user-defined function, a data quality ruleset
        // and an integration resource's processing properties.
        Row {
            case: "the YAML spelling of a partition, a function, a ruleset and resource properties",
            stack_name: "glue-yaml-estate",
            template: format!(
                "\
Resources:
  Part:
    Type: AWS::Glue::Partition
    Properties:
      CatalogId: \"{ACCOUNT_ID}\"
      DatabaseName: estate
      TableName: events
      PartitionInput:
        Values:
          - \"2026-01-01\"
  Func:
    Type: AWS::Glue::UserDefinedFunction
    Properties:
      CatalogId: \"{ACCOUNT_ID}\"
      DatabaseName: estate
      FunctionInput:
        FunctionName: redact
        ClassName: com.example.Redact
  Rules:
    Type: AWS::Glue::DataQualityRuleset
    Properties:
      Name: estate-rules
      Ruleset: 'Rules = [ IsComplete \"id\" ]'
  Props:
    Type: AWS::Glue::IntegrationResourceProperty
    Properties:
      ResourceArn: arn:aws:glue:us-east-1:{ACCOUNT_ID}:table/estate/events
Outputs:
  Partition:
    Value: !Ref Part
  Function:
    Value: !Ref Func
"
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring published types, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring these types,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_glue_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: every AWS Glue type this emulator serves is
/// published and recognised, and a near-miss spelling of one still is not.
#[test]
fn the_catalogue_publishes_every_glue_resource_type() {
    for resource_type in GLUE_TYPES {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "type {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "type {resource_type:?}: expected a type a template may declare, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does. Each is a spelling the resource
    // reference does NOT publish: a plural, a sub-entity of one of these, and one under the
    // namespace of a service that publishes no such type.
    for misspelled in [
        "AWS::Glue::Classifiers",
        "AWS::Glue::SchemaVersions",
        "AWS::Glue::UserDefinedFunctions",
        "AWS::Glue::PartitionIndex",
        "AWS::LakeFormation::Partition",
    ] {
        assert!(
            !is_recognized(misspelled),
            "type {misspelled:?}: expected it to stay unrecognised, it is recognised"
        );
    }
}

/// RULE: a type whose identifier AWS Glue MINTS carries a service-assigned identity, and one
/// identified by the name its declaration states does not — so a deployment keeps the minted
/// value the create answered for the first and the declared name for the second.
#[test]
fn only_the_minted_glue_identities_are_service_assigned() {
    for resource_type in GLUE_TYPES {
        let minted = MINTED_IDENTITY_TYPES.contains(resource_type);
        assert_eq!(
            identity_is_service_assigned(resource_type),
            minted,
            "type {resource_type:?}: expected a service-assigned identity: {minted}, got {}",
            identity_is_service_assigned(resource_type)
        );
    }
}

/// RULE: the physical id of an `AWS::Glue::Partition` is the catalog, the database, the table
/// and the partition's own values joined — the four every AWS Glue call on one takes — with the
/// catalog defaulting to the account's own, and a declaration that names no partition at all
/// keeping the identity the naming rules computed.
///
/// The rows differ along the number of partition values, how the catalog is named (stated or
/// left to its documented default), and which part of the address the declaration leaves out.
#[test]
fn a_partitions_physical_id_is_the_values_glue_keys_one_by() {
    let other_account = "210987654321";
    let cases: &[(&str, serde_json::Value, Option<String>)] = &[
        (
            "one partition value under a stated catalog",
            serde_json::json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "estate",
                "TableName": "events",
                "PartitionInput": { "Values": ["2026-01-01"] },
            }),
            Some(format!("{ACCOUNT_ID}|estate|events|2026-01-01")),
        ),
        (
            "two partition values, one per partition key",
            serde_json::json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "estate",
                "TableName": "events",
                "PartitionInput": { "Values": ["2026", "01"] },
            }),
            Some(format!("{ACCOUNT_ID}|estate|events|2026|01")),
        ),
        (
            "another catalog, database and table",
            serde_json::json!({
                "CatalogId": other_account,
                "DatabaseName": "warehouse",
                "TableName": "shipments",
                "PartitionInput": { "Values": ["eu"] },
            }),
            Some(format!("{other_account}|warehouse|shipments|eu")),
        ),
        (
            "no catalog stated, which is the account's own catalog",
            serde_json::json!({
                "DatabaseName": "estate",
                "TableName": "events",
                "PartitionInput": { "Values": ["2026-01-01"] },
            }),
            Some(format!("{ACCOUNT_ID}|estate|events|2026-01-01")),
        ),
        (
            "a declaration naming no table",
            serde_json::json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "estate",
                "PartitionInput": { "Values": ["2026-01-01"] },
            }),
            None,
        ),
        (
            "a declaration carrying an input with no values",
            serde_json::json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "estate",
                "TableName": "events",
                "PartitionInput": { "StorageDescriptor": {} },
            }),
            None,
        ),
        (
            "a declaration with no properties at all",
            serde_json::Value::Null,
            None,
        ),
    ];
    for (case, properties, expected) in cases {
        let identity = composite_identity(PARTITION, properties);
        assert_eq!(
            identity, *expected,
            "case {case:?}: expected the identity {expected:?}, got {identity:?}"
        );
    }
}
