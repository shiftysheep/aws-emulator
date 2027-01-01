// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that reports `CREATE_COMPLETE` has really created the AWS Glue
//! resources its template declares — the CLASSIFIER a crawler recognises a format with, the
//! CONNECTION a job reaches a data store through, the PARTITION of a catalog table, the schema
//! REGISTRY and the SCHEMA, SCHEMA VERSION and version METADATA inside it, the CUSTOM ENTITY
//! TYPE sensitive-data detection matches with, the DATA QUALITY RULESET an evaluation run
//! checks a table against, the USER-DEFINED FUNCTION of a database, and the one ENCRYPTION
//! CONFIGURATION of a Data Catalog.
//!
//! The rule under test: **a CloudFormation resource type for an AWS Glue entity is provisioned
//! by calling that service's own create for it, and the type's `Ref` is the identifier AWS Glue
//! addresses that entity by** — so a client that reads a stack's output and calls AWS Glue with
//! it finds the entity, rather than an `EntityNotFoundException` (or an empty list) for a
//! resource its own stack just reported complete, and rather than a CloudFormation-generated
//! `<stack>-<logical id>-<suffix>` nothing in AWS Glue is held under. The other side of the
//! rule is that AWS Glue's own REFUSAL is the deployment's: a schema name a registry already
//! holds is `AlreadyExistsException` there, so the resource fails and the stack rolls back
//! instead of two stacks each believing they own one schema.
//!
//! Two crates have to agree for that to hold (CloudFormation makes the calls, AWS Glue serves
//! them), so the suite lives here: a crate-local test can only ever see one side of it. The
//! catalogue half — that each type is one a template may DECLARE, and what identifies one —
//! is the CloudFormation crate's own
//! (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/glue_catalog_resource_types.rs`).
//!
//! The cases differ along what the rule generalises over: the KIND of entity (a named resource
//! of that service, a resource identified by several values together, a record identified by
//! what it is ON, and one whose identifier that service MINTS), where the declaration states
//! the entity's name (as a property, inside an input structure, inside one of four alternative
//! structures), and whether the entity is read back by a single read or found in a listing.
//!
//! The router, the two wire helpers over it and the XML readers are the test crate's own
//! ([`crate::cloudformation_provisions_glue_jobs`], [`crate::query_wire`]), not another copy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_glue_jobs::{
    build_router_and_engine, cloudformation, error_code, glue, ACCOUNT,
};
use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::{opt_element, outputs_of};

/// How many clock-owed spans one deploy of this estate is given: the resources depend on one
/// another (a registry before its schema before its version before that version's metadata), so
/// the stack owes one span per dependency level. Settling is driven rather than waited for, so
/// an extra pass costs nothing.
const DEPENDENCY_LEVELS: usize = 8;

/// The logical ids the estate template gives its resources, so each physical id is read from
/// the one resource it belongs to.
const CLASSIFIER_LOGICAL_ID: &str = "Cls";
const CONNECTION_LOGICAL_ID: &str = "Conn";
const PARTITION_LOGICAL_ID: &str = "Part";
const REGISTRY_LOGICAL_ID: &str = "Reg";
const SCHEMA_LOGICAL_ID: &str = "Sch";
const VERSION_LOGICAL_ID: &str = "Ver";
const ENTITY_TYPE_LOGICAL_ID: &str = "Ent";
const RULESET_LOGICAL_ID: &str = "Rules";
const FUNCTION_LOGICAL_ID: &str = "Func";

/// The grok pattern the declared classifier matches with, and the classification it reports.
const GROK_PATTERN: &str = "%{TIMESTAMP_ISO8601:ts} %{LOGLEVEL:level} %{GREEDYDATA:msg}";
const CLASSIFICATION: &str = "sim2real-log";

/// The JDBC connection the declared connection reaches, and the user it connects as.
const JDBC_URL: &str = "jdbc:postgresql://warehouse.example.internal:5432/analytics";
const JDBC_USER: &str = "analyst";

/// The Avro document the declared schema set and its second version carry.
const FIRST_DEFINITION: &str =
    r#"{"type":"record","name":"Event","fields":[{"name":"id","type":"long"}]}"#;
const SECOND_DEFINITION: &str = r#"{"type":"record","name":"Event","fields":[{"name":"id","type":"long"},{"name":"note","type":["null","string"],"default":null}]}"#;

/// The names the estate case asks AWS Glue for, each the identifier the stack then publishes.
struct Names {
    database: &'static str,
    table: &'static str,
    classifier: &'static str,
    connection: &'static str,
    registry: &'static str,
    schema: &'static str,
    entity_type: &'static str,
    ruleset: &'static str,
    function: &'static str,
    partition_value: &'static str,
}

/// The template the estate case deploys: every AWS Glue type this suite covers, in one stack,
/// each resource resolving the one it belongs to so CloudFormation creates them in dependency
/// order.
fn estate_template(names: &Names) -> String {
    let Names {
        database,
        table,
        classifier,
        connection,
        registry,
        schema,
        entity_type,
        ruleset,
        function,
        partition_value,
    } = *names;
    json!({
        "Resources": {
            "Db": {
                "Type": "AWS::Glue::Database",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseInput": { "Name": database },
                },
            },
            "Tbl": {
                "Type": "AWS::Glue::Table",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseName": { "Ref": "Db" },
                    "TableInput": {
                        "Name": table,
                        "TableType": "EXTERNAL_TABLE",
                        "PartitionKeys": [{ "Name": "dt", "Type": "string" }],
                        "StorageDescriptor": {
                            "Location": "s3://sim2real-lake/events/",
                            "Columns": [{ "Name": "id", "Type": "bigint" }],
                        },
                    },
                },
            },
            PARTITION_LOGICAL_ID: {
                "Type": "AWS::Glue::Partition",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseName": { "Ref": "Db" },
                    "TableName": { "Ref": "Tbl" },
                    "PartitionInput": {
                        "Values": [partition_value],
                        "StorageDescriptor": {
                            "Location": format!("s3://sim2real-lake/events/dt={partition_value}/"),
                            "Columns": [{ "Name": "id", "Type": "bigint" }],
                        },
                    },
                },
            },
            CLASSIFIER_LOGICAL_ID: {
                "Type": "AWS::Glue::Classifier",
                "Properties": {
                    "GrokClassifier": {
                        "Name": classifier,
                        "Classification": CLASSIFICATION,
                        "GrokPattern": GROK_PATTERN,
                    },
                },
            },
            CONNECTION_LOGICAL_ID: {
                "Type": "AWS::Glue::Connection",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "ConnectionInput": {
                        "Name": connection,
                        "ConnectionType": "JDBC",
                        "ConnectionProperties": {
                            "JDBC_CONNECTION_URL": JDBC_URL,
                            "USERNAME": JDBC_USER,
                            "PASSWORD": "not-a-real-password",
                        },
                    },
                },
            },
            REGISTRY_LOGICAL_ID: {
                "Type": "AWS::Glue::Registry",
                "Properties": { "Name": registry, "Description": "the estate's contracts" },
            },
            SCHEMA_LOGICAL_ID: {
                "Type": "AWS::Glue::Schema",
                "Properties": {
                    "Registry": { "Arn": { "Ref": REGISTRY_LOGICAL_ID } },
                    "Name": schema,
                    "DataFormat": "AVRO",
                    "Compatibility": "BACKWARD",
                    "SchemaDefinition": FIRST_DEFINITION,
                },
            },
            VERSION_LOGICAL_ID: {
                "Type": "AWS::Glue::SchemaVersion",
                "Properties": {
                    "Schema": { "SchemaArn": { "Ref": SCHEMA_LOGICAL_ID } },
                    "SchemaDefinition": SECOND_DEFINITION,
                },
            },
            "Meta": {
                "Type": "AWS::Glue::SchemaVersionMetadata",
                "Properties": {
                    "SchemaVersionId": { "Ref": VERSION_LOGICAL_ID },
                    "Key": "owner",
                    "Value": "platform",
                },
            },
            ENTITY_TYPE_LOGICAL_ID: {
                "Type": "AWS::Glue::CustomEntityType",
                "Properties": {
                    "Name": entity_type,
                    "RegexString": "[0-9]{3}-[0-9]{4}",
                    "ContextWords": ["account", "number"],
                },
            },
            RULESET_LOGICAL_ID: {
                "Type": "AWS::Glue::DataQualityRuleset",
                "Properties": {
                    "Name": ruleset,
                    "Ruleset": "Rules = [ IsComplete \"id\" ]",
                    "TargetTable": {
                        "DatabaseName": { "Ref": "Db" },
                        "TableName": { "Ref": "Tbl" },
                    },
                },
            },
            FUNCTION_LOGICAL_ID: {
                "Type": "AWS::Glue::UserDefinedFunction",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseName": { "Ref": "Db" },
                    "FunctionInput": {
                        "FunctionName": function,
                        "ClassName": "com.example.Redact",
                        "OwnerName": "platform",
                        "OwnerType": "USER",
                    },
                },
            },
            "Encryption": {
                "Type": "AWS::Glue::DataCatalogEncryptionSettings",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DataCatalogEncryptionSettings": {
                        "EncryptionAtRest": { "CatalogEncryptionMode": "DISABLED" },
                        "ConnectionPasswordEncryption": {
                            "ReturnConnectionPasswordEncrypted": false,
                        },
                    },
                },
            },
        },
        "Outputs": {
            CLASSIFIER_LOGICAL_ID: { "Value": { "Ref": CLASSIFIER_LOGICAL_ID } },
            CONNECTION_LOGICAL_ID: { "Value": { "Ref": CONNECTION_LOGICAL_ID } },
            PARTITION_LOGICAL_ID: { "Value": { "Ref": PARTITION_LOGICAL_ID } },
            REGISTRY_LOGICAL_ID: { "Value": { "Ref": REGISTRY_LOGICAL_ID } },
            SCHEMA_LOGICAL_ID: { "Value": { "Ref": SCHEMA_LOGICAL_ID } },
            VERSION_LOGICAL_ID: { "Value": { "Ref": VERSION_LOGICAL_ID } },
            ENTITY_TYPE_LOGICAL_ID: { "Value": { "Ref": ENTITY_TYPE_LOGICAL_ID } },
            RULESET_LOGICAL_ID: { "Value": { "Ref": RULESET_LOGICAL_ID } },
            FUNCTION_LOGICAL_ID: { "Value": { "Ref": FUNCTION_LOGICAL_ID } },
        },
    })
    .to_string()
}

/// Deploy `template` as `stack_name` and settle every span the stack owes, then report the
/// `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    region: &str,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    for _ in 0..DEPENDENCY_LEVELS {
        settle_the_stacks(router, engine, case).await;
    }
    let (_, described) =
        cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
    described
}

/// The one output `key` carries, or a panic naming the case: every assertion below reads the
/// identifier the stack PUBLISHED rather than the one the template asked for, because what the
/// rule is about is the value a client takes to AWS Glue.
fn published(case: &str, described: &str, key: &str) -> String {
    outputs_of(described)
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
}

/// RULE: every AWS Glue entity a stack declares exists in AWS Glue under the identifier the
/// stack publishes, found by that service's own read.
#[tokio::test]
async fn a_stack_creates_the_glue_entities_it_declares() {
    let (router, engine) = build_router_and_engine();
    let case = "one stack declaring the whole AWS Glue estate";
    let region = "eu-west-1";
    let stack_name = "glue-estate";
    let (database, table) = ("estate_db", "estate_events");
    let classifier = "estate-classifier";
    let connection = "estate-connection";
    let registry = "estate-registry";
    let schema = "estate-schema";
    let entity_type = "estate-entity";
    let ruleset = "estate-ruleset";
    let function = "estate_redact";
    let partition_value = "2026-01-01";
    let template = estate_template(&Names {
        database,
        table,
        classifier,
        connection,
        registry,
        schema,
        entity_type,
        ruleset,
        function,
        partition_value,
    });

    let described = deployed(
        &router, &engine, region, case, stack_name, &template,
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the estate to deploy, got {described}"
    );

    // A classifier is a NAMED resource of AWS Glue whose name its declaration states inside one
    // of four alternative structures: the `Ref` is that name, and the listing every client
    // reads classifiers through reports it.
    let classifier_ref = published(case, &described, CLASSIFIER_LOGICAL_ID);
    assert_eq!(
        classifier_ref, classifier,
        "case {case:?}: expected the classifier's Ref to be the declared name {classifier:?}, \
         got {classifier_ref:?}"
    );
    let (status, listed) = glue(&router, region, "GetClassifiers", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetClassifiers, got {status} with body {listed}"
    );
    let found = listed
        .get("Classifiers")
        .and_then(Value::as_array)
        .map(|classifiers| {
            classifiers
                .iter()
                .filter_map(|held| held.pointer("/GrokClassifier/Name").and_then(Value::as_str))
                .any(|name| name == classifier_ref)
        })
        .unwrap_or(false);
    assert!(
        found,
        "case {case:?}: expected GetClassifiers to report {classifier_ref:?}, got {listed}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetClassifier",
        &json!({ "Name": classifier_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetClassifier, got {status} with body {read}"
    );
    assert_eq!(
        read.pointer("/Classifier/GrokClassifier/GrokPattern")
            .and_then(Value::as_str),
        Some(GROK_PATTERN),
        "case {case:?}: expected the declared grok pattern, got {read}"
    );

    // A connection is a named resource whose name its declaration states inside the input
    // structure the owning API takes the definition in.
    let connection_ref = published(case, &described, CONNECTION_LOGICAL_ID);
    assert_eq!(
        connection_ref, connection,
        "case {case:?}: expected the connection's Ref to be the declared name {connection:?}, \
         got {connection_ref:?}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetConnection",
        &json!({ "CatalogId": ACCOUNT, "Name": connection_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetConnection, got {status} with body {read}"
    );
    assert_eq!(
        read.pointer("/Connection/ConnectionType")
            .and_then(Value::as_str),
        Some("JDBC"),
        "case {case:?}: expected the declared connection type, got {read}"
    );
    assert_eq!(
        read.pointer("/Connection/ConnectionProperties/JDBC_CONNECTION_URL")
            .and_then(Value::as_str),
        Some(JDBC_URL),
        "case {case:?}: expected the declared JDBC url, got {read}"
    );

    // A partition is identified by SEVERAL values together — the catalog, the database, the
    // table and its own values — so the `Ref` is those joined, and the partition is findable by
    // them.
    let partition_ref = published(case, &described, PARTITION_LOGICAL_ID);
    assert_eq!(
        partition_ref,
        format!("{ACCOUNT}|{database}|{table}|{partition_value}"),
        "case {case:?}: expected the partition's Ref to be the values AWS Glue keys one by, got \
         {partition_ref:?}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetPartition",
        &json!({
            "CatalogId": ACCOUNT,
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": [partition_value],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetPartition, got {status} with body {read}"
    );
    assert_eq!(
        read.pointer("/Partition/Values/0").and_then(Value::as_str),
        Some(partition_value),
        "case {case:?}: expected the declared partition values, got {read}"
    );

    // A registry, a schema set and a schema version carry the identity AWS Glue MINTED: an ARN
    // carrying the id that service assigned the registry, and a version's own UUID.
    let registry_ref = published(case, &described, REGISTRY_LOGICAL_ID);
    assert!(
        registry_ref.starts_with("arn:aws:glue:") && registry_ref.contains(registry),
        "case {case:?}: expected the registry's Ref to be the ARN AWS Glue minted, got \
         {registry_ref:?}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetRegistry",
        &json!({ "RegistryId": { "RegistryArn": registry_ref } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetRegistry, got {status} with body {read}"
    );
    assert_eq!(
        read.get("RegistryName").and_then(Value::as_str),
        Some(registry),
        "case {case:?}: expected the declared registry name, got {read}"
    );

    let schema_ref = published(case, &described, SCHEMA_LOGICAL_ID);
    assert!(
        schema_ref.starts_with("arn:aws:glue:") && schema_ref.contains(schema),
        "case {case:?}: expected the schema's Ref to be the ARN AWS Glue minted, got \
         {schema_ref:?}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetSchema",
        &json!({ "SchemaId": { "SchemaArn": schema_ref } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetSchema, got {status} with body {read}"
    );
    assert_eq!(
        read.get("SchemaName").and_then(Value::as_str),
        Some(schema),
        "case {case:?}: expected the declared schema name, got {read}"
    );
    assert_eq!(
        read.get("RegistryName").and_then(Value::as_str),
        Some(registry),
        "case {case:?}: expected the schema to live in the declared registry, got {read}"
    );

    let version_ref = published(case, &described, VERSION_LOGICAL_ID);
    let (status, read) = glue(
        &router,
        region,
        "GetSchemaVersion",
        &json!({ "SchemaVersionId": version_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetSchemaVersion, got {status} with body {read}"
    );
    assert_eq!(
        read.get("SchemaDefinition").and_then(Value::as_str),
        Some(SECOND_DEFINITION),
        "case {case:?}: expected the declared second definition, got {read}"
    );
    // The metadata pair the stack put ON that version.
    let (status, read) = glue(
        &router,
        region,
        "QuerySchemaVersionMetadata",
        &json!({ "SchemaVersionId": version_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from QuerySchemaVersionMetadata, got {status} with \
         body {read}"
    );
    assert_eq!(
        read.pointer("/MetadataInfoMap/owner/MetadataValue")
            .and_then(Value::as_str),
        Some("platform"),
        "case {case:?}: expected the declared metadata pair, got {read}"
    );

    // The three further NAMED resources, each read back by the name its `Ref` reports.
    let entity_ref = published(case, &described, ENTITY_TYPE_LOGICAL_ID);
    let (status, read) = glue(
        &router,
        region,
        "GetCustomEntityType",
        &json!({ "Name": entity_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetCustomEntityType, got {status} with body {read}"
    );
    assert_eq!(
        read.get("RegexString").and_then(Value::as_str),
        Some("[0-9]{3}-[0-9]{4}"),
        "case {case:?}: expected the declared pattern, got {read}"
    );

    let ruleset_ref = published(case, &described, RULESET_LOGICAL_ID);
    let (status, read) = glue(
        &router,
        region,
        "GetDataQualityRuleset",
        &json!({ "Name": ruleset_ref }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetDataQualityRuleset, got {status} with body \
         {read}"
    );
    assert_eq!(
        read.pointer("/TargetTable/TableName").and_then(Value::as_str),
        Some(table),
        "case {case:?}: expected the ruleset to target the stack's own table, got {read}"
    );

    let function_ref = published(case, &described, FUNCTION_LOGICAL_ID);
    assert_eq!(
        function_ref,
        format!("arn:aws:glue:{region}:{ACCOUNT}:userDefinedFunction/{database}/{function}"),
        "case {case:?}: expected the function's Ref to be the Data Catalog's ARN for one, got \
         {function_ref:?}"
    );
    let (status, read) = glue(
        &router,
        region,
        "GetUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT,
            "DatabaseName": database,
            "FunctionName": function,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetUserDefinedFunction, got {status} with body \
         {read}"
    );
    assert_eq!(
        read.pointer("/UserDefinedFunction/ClassName")
            .and_then(Value::as_str),
        Some("com.example.Redact"),
        "case {case:?}: expected the declared class name, got {read}"
    );
    // The same function is in the catalog's own LISTING of them. The listing's `Pattern` is a
    // regular expression, so the expression matching any run of characters selects every
    // function the database holds.
    let (status, listed) = glue(
        &router,
        region,
        "GetUserDefinedFunctions",
        &json!({ "CatalogId": ACCOUNT, "DatabaseName": database, "Pattern": ".*" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetUserDefinedFunctions, got {status} with body \
         {listed}"
    );
    assert_eq!(
        listed
            .pointer("/UserDefinedFunctions/0/FunctionName")
            .and_then(Value::as_str),
        Some(function),
        "case {case:?}: expected the listing to report the stack's function, got {listed}"
    );

    // The catalog's encryption configuration is the one the stack put there.
    let (status, read) = glue(
        &router,
        region,
        "GetDataCatalogEncryptionSettings",
        &json!({ "CatalogId": ACCOUNT }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetDataCatalogEncryptionSettings, got {status} \
         with body {read}"
    );
    assert_eq!(
        read.pointer("/DataCatalogEncryptionSettings/EncryptionAtRest/CatalogEncryptionMode")
            .and_then(Value::as_str),
        Some("DISABLED"),
        "case {case:?}: expected the declared encryption mode, got {read}"
    );

    // Deleting the stack releases what it created: the entities are gone from AWS Glue, which
    // is the other half of a stack really owning them.
    let (status, body) =
        cloudformation(&router, region, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    for _ in 0..DEPENDENCY_LEVELS {
        settle_the_stacks(&router, &engine, case).await;
    }
    for (operation, request) in [
        ("GetClassifier", json!({ "Name": classifier_ref })),
        (
            "GetConnection",
            json!({ "CatalogId": ACCOUNT, "Name": connection_ref }),
        ),
        ("GetCustomEntityType", json!({ "Name": entity_ref })),
        ("GetDataQualityRuleset", json!({ "Name": ruleset_ref })),
        (
            "GetUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT,
                "DatabaseName": database,
                "FunctionName": function,
            }),
        ),
    ] {
        let (status, read) = glue(&router, region, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to answer a miss after the stack was deleted, \
             got {status} with body {read}"
        );
        assert_eq!(
            error_code(&read),
            "EntityNotFoundException",
            "case {case:?}: expected {operation} to answer EntityNotFoundException after the \
             stack was deleted, got {read}"
        );
    }
}

/// RULE (the refusal half): a schema name the registry already holds is AWS Glue's own
/// `AlreadyExistsException`, so the resource fails and the stack rolls back rather than two
/// stacks each claiming one schema.
#[tokio::test]
async fn a_duplicate_glue_schema_name_rolls_the_stack_back() {
    let (router, engine) = build_router_and_engine();
    let case = "a second stack declaring a schema name the registry already holds";
    let region = "us-east-2";
    let registry = "contested-registry";
    let schema = "contested-schema";
    let template = |stack: &str| {
        json!({
            "Resources": {
                REGISTRY_LOGICAL_ID: {
                    "Type": "AWS::Glue::Registry",
                    "Properties": { "Name": registry },
                },
                SCHEMA_LOGICAL_ID: {
                    "Type": "AWS::Glue::Schema",
                    "Properties": {
                        "Registry": { "Name": registry },
                        "Name": schema,
                        "DataFormat": "AVRO",
                        "SchemaDefinition": FIRST_DEFINITION,
                    },
                },
            },
            "Outputs": {
                SCHEMA_LOGICAL_ID: { "Value": { "Ref": SCHEMA_LOGICAL_ID } },
                "Stack": { "Value": stack },
            },
        })
        .to_string()
    };

    // The first stack takes the name.
    let described = deployed(
        &router,
        &engine,
        region,
        case,
        "glue-schema-owner",
        &template("owner"),
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the first stack to deploy, got {described}"
    );

    // The second declares the same schema in a registry that now exists, so AWS Glue refuses
    // the create and the resource fails — which rolls the stack back.
    let second = json!({
        "Resources": {
            SCHEMA_LOGICAL_ID: {
                "Type": "AWS::Glue::Schema",
                "Properties": {
                    "Registry": { "Name": registry },
                    "Name": schema,
                    "DataFormat": "AVRO",
                    "SchemaDefinition": FIRST_DEFINITION,
                },
            },
        },
    })
    .to_string();
    let described = deployed(
        &router,
        &engine,
        region,
        case,
        "glue-schema-claimant",
        &second,
    )
    .await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the duplicate schema name to roll the stack back, got \
         {described}"
    );

    // The schema the FIRST stack owns is untouched: exactly one schema of that name exists, and
    // it is the one that stack created.
    let (status, read) = glue(
        &router,
        region,
        "GetSchema",
        &json!({ "SchemaId": { "RegistryName": registry, "SchemaName": schema } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the first stack's schema to survive, got {status} with body \
         {read}"
    );
    assert_eq!(
        read.get("SchemaStatus").and_then(Value::as_str),
        Some("AVAILABLE"),
        "case {case:?}: expected the surviving schema to be available, got {read}"
    );
}
