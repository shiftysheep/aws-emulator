// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the job configuration SCHEMA this service publishes PER JOB
//! CATEGORY: the catalogue `ListJobSchemaVersions` walks, the schema
//! `DescribeJobSchemaVersion` reports and the schema `CreateJob` admits a
//! `JobConfigDocument` against.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses. The
//! harness (`Emulator`, `error_code`, `message`, `str_field`) is the one
//! `inference_deployment_lifecycle` already defines for this target.
//!
//! The RULE under test is `CreateJob`'s own documented workflow — "call
//! ListJobSchemaVersions and DescribeJobSchemaVersion to retrieve the configuration schema
//! for your job category. The JobConfigDocument must conform to the schema specified by
//! JobConfigSchemaVersion" — i.e. the schema a document is judged against is selected by the
//! (`JobCategory`, `JobConfigSchemaVersion`) PAIR the request carries. So:
//!
//! * a document built from the schema the service itself published for a pair is ACCEPTED
//!   under that pair, for every category the model declares;
//! * the same document is judged against the pair it is sent under, so it is refused under a
//!   category whose published schema requires a property it does not carry;
//! * a pair the service publishes no schema under is `ResourceNotFound` on the create and on
//!   the reader alike, in one sentence naming both halves of the pair.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// Every member of the `JobCategory` enum.
///
/// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];

/// The fixed text a refusal of a non-conforming configuration document opens with.
const SCHEMA_VALIDATION_FAILED: &str = "Job config document failed schema validation: ";

/// The versions one `ListJobSchemaVersions` answer reports for a category.
async fn listed_versions(emulator: &Emulator, category: &str) -> Vec<String> {
    let answer = emulator
        .ok("ListJobSchemaVersions", &json!({ "JobCategory": category }))
        .await;
    answer["JobConfigSchemas"]
        .as_array()
        .unwrap_or_else(|| panic!("case {category:?}: expected a JobConfigSchemas list, got {answer}"))
        .iter()
        .map(|summary| str_field(summary, "JobConfigSchemaVersion"))
        .collect()
}

/// The schema the service publishes for `(category, version)`, as
/// `DescribeJobSchemaVersion` reports it: the parsed `JobConfigSchema` document.
async fn reported_schema(emulator: &Emulator, category: &str, version: &str) -> Value {
    let reported = emulator
        .ok(
            "DescribeJobSchemaVersion",
            &json!({ "JobCategory": category, "JobConfigSchemaVersion": version }),
        )
        .await;
    serde_json::from_str(&str_field(&reported, "JobConfigSchema")).unwrap_or_else(|error| {
        panic!("case {category:?}/{version}: the reported schema must be JSON: {error}")
    })
}

/// What the schema the service publishes for `(category, version)` declares: the properties
/// a conforming document carries, and whether it allows any other — read off that schema
/// rather than assumed.
async fn published_schema(emulator: &Emulator, category: &str, version: &str) -> (Vec<String>, bool) {
    let schema = reported_schema(emulator, category, version).await;
    let required = schema["required"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {category:?}/{version}: the schema must list its required set")
        })
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let allows_other = schema["additionalProperties"].as_bool().unwrap_or_else(|| {
        panic!("case {category:?}/{version}: the schema must state additionalProperties")
    });
    (required, allows_other)
}

/// The properties the schema the service publishes for `(category, version)` requires.
async fn required_properties(emulator: &Emulator, category: &str, version: &str) -> Vec<String> {
    published_schema(emulator, category, version).await.0
}

/// A configuration document carrying exactly `properties`, each as an empty object.
fn document_of(properties: &[String]) -> String {
    let members: Vec<String> = properties
        .iter()
        .map(|property| format!("\"{property}\":{{}}"))
        .collect();
    format!("{{{}}}", members.join(","))
}

/// A `CreateJob` body.
fn create_body(name: &str, category: &str, version: &str, document: &str) -> Value {
    json!({
        "JobName": name,
        "JobCategory": category,
        "JobConfigSchemaVersion": version,
        "JobConfigDocument": document,
        "RoleArn": ROLE_ARN,
    })
}

/// RULE: for every category the model declares, the schema the service publishes for a
/// listed version is the schema the create admits a document against — a document built from
/// that very schema is accepted, and the job reads back carrying the pair it was created
/// under.
#[tokio::test]
async fn a_document_built_from_a_categorys_published_schema_is_accepted() {
    let emulator = Emulator::new();

    // Rows differ along the job category asked about: every member of the modelled enum,
    // each with every version its own catalogue publishes.
    for category in JOB_CATEGORIES {
        let versions = listed_versions(&emulator, category).await;
        assert!(
            !versions.is_empty(),
            "case {category:?}: expected a published catalogue, got {versions:?}"
        );
        for version in &versions {
            let case = format!("{category}/{version}");
            let required = required_properties(&emulator, category, version).await;
            assert!(
                !required.is_empty(),
                "case {case:?}: expected the schema to require at least one property, got \
                 {required:?}"
            );
            let document = document_of(&required);
            let name = format!("job-{category}-{}", version.replace('.', ""));

            let (status, created) = emulator
                .call(
                    "CreateJob",
                    &create_body(&name, category, version, &document),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected a document built from the published schema to be \
                 accepted, got {status} with {created}"
            );
            assert_eq!(
                str_field(&created, "JobArn"),
                format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:job/{category}/{name}"),
                "case {case:?}: JobArn, got {created}"
            );

            // The created job replays the pair it was created under, so the create stored
            // what the caller validated against.
            let described = emulator
                .ok(
                    "DescribeJob",
                    &json!({ "JobName": name, "JobCategory": category }),
                )
                .await;
            assert_eq!(
                (
                    str_field(&described, "JobCategory"),
                    str_field(&described, "JobConfigSchemaVersion"),
                    str_field(&described, "JobConfigDocument"),
                ),
                (category.to_string(), version.clone(), document.clone()),
                "case {case:?}: the job must replay the pair it was created under, got \
                 {described}"
            );
        }
    }
}

/// RULE: the document is judged against the schema of the PAIR the request names, so a
/// document written for one category is refused under a category whose published schema
/// requires a property that document does not carry — and accepted under one whose schema it
/// does satisfy.
#[tokio::test]
async fn a_document_is_judged_against_the_schema_of_the_pair_it_is_sent_under() {
    let emulator = Emulator::new();

    // The document each category's own published schema calls for, read off that schema.
    let mut documents: Vec<(&str, String, Vec<String>, bool)> = Vec::new();
    for category in JOB_CATEGORIES {
        let version = listed_versions(&emulator, category)
            .await
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {category:?}: expected a published version"));
        let (required, allows_other) = published_schema(&emulator, category, &version).await;
        documents.push((category, version, required, allows_other));
    }

    // Rows are every ordered pair of categories: the document is built for the first and
    // sent under the second's own published pair.
    for (index, (written_for, _, required, _)) in documents.iter().enumerate() {
        let document = document_of(required);
        for (sent_under, version, judged_by, allows_other) in &documents {
            let case = format!("written for {written_for}, sent under {sent_under}/{version}");
            let name = format!("cross{index}-{sent_under}");
            let (status, answered) = emulator
                .call(
                    "CreateJob",
                    &create_body(&name, sent_under, version, &document),
                )
                .await;

            // The schema of the pair the request names decides: a required property the
            // document does not carry, or a property that schema does not allow.
            let missing: Vec<&String> = judged_by
                .iter()
                .filter(|property| !required.contains(property))
                .collect();
            let unallowed: Vec<&String> = required
                .iter()
                .filter(|property| !allows_other && !judged_by.contains(property))
                .collect();
            if missing.is_empty() && unallowed.is_empty() {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the document to satisfy that pair's schema, got \
                     {status} with {answered}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {answered}"
            );
            let stated = message(&answered);
            assert!(
                stated.starts_with(SCHEMA_VALIDATION_FAILED),
                "case {case:?}: expected the schema-validation opening, got {stated:?}"
            );
            for property in missing.iter().chain(unallowed.iter()) {
                assert!(
                    stated.contains(property.as_str()),
                    "case {case:?}: expected the findings to name {property:?}, got {stated:?}"
                );
            }

            // A refused create stores nothing: the reader cannot find the job it named.
            let (status, read) = emulator
                .call(
                    "DescribeJob",
                    &json!({ "JobName": name, "JobCategory": sent_under }),
                )
                .await;
            assert_eq!(
                (status, error_code(&read).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?}: a refused create must store nothing, got {status} with {read}"
            );
        }
    }
}

/// RULE: a (`JobCategory`, `JobConfigSchemaVersion`) pair the service publishes no schema
/// under names a resource it does not hold — `ResourceNotFound` on the reader and on the
/// create alike, in one sentence naming the version as sent and the category it was looked
/// up under.
#[tokio::test]
async fn a_pair_the_service_publishes_no_schema_under_is_not_found() {
    let emulator = Emulator::new();

    // Every version any category publishes, so a row can send a category a version that
    // belongs to ANOTHER category's catalogue.
    let mut published: Vec<(&str, Vec<String>)> = Vec::new();
    for category in JOB_CATEGORIES {
        published.push((category, listed_versions(&emulator, category).await));
    }
    let every_version: Vec<String> = {
        let mut all: Vec<String> = published
            .iter()
            .flat_map(|(_, versions)| versions.clone())
            .collect();
        all.sort();
        all.dedup();
        all
    };

    for (category, versions) in &published {
        // Rows differ along WHY the pair resolves to nothing: a version one patch past the
        // category's latest, a version far past every published one, and every version
        // another category publishes that this one does not — the pair-selection case.
        let latest = versions.first().expect("a published version");
        let mut unheld: Vec<String> = vec![one_patch_past(latest), "9.9.9".to_string()];
        unheld.extend(
            every_version
                .iter()
                .filter(|version| !versions.contains(version))
                .cloned(),
        );

        for version in unheld {
            let case = format!("{category}/{version}");
            let expected = format!("Schema version {version} not found for job category {category}");

            let (status, refused) = emulator
                .call(
                    "DescribeJobSchemaVersion",
                    &json!({ "JobCategory": category, "JobConfigSchemaVersion": version }),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?}: expected 400 ResourceNotFound from the reader, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?}: reader refusal sentence, got {refused}"
            );

            // The create judges the same pair against the same catalogue, so it reports the
            // same missing schema rather than a diagnostic against some other schema.
            let (status, refused) = emulator
                .call(
                    "CreateJob",
                    &create_body(
                        "unpublished-pair",
                        category,
                        &version,
                        &document_of(&required_properties(&emulator, category, latest).await),
                    ),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?}: expected 400 ResourceNotFound from the create, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?}: create refusal sentence, got {refused}"
            );
        }
    }
}

/// RULE: the schema a caller is told to validate a document against is the service's own
/// document for that pair — it DESCRIBES every configuration section it names (the section's
/// type and the members it carries, with their types), so a client validating locally reaches
/// a verdict about a section's content — and the claims it makes about the document's TOP
/// LEVEL are exactly the ones `CreateJob` applies: the document has to be a JSON object, it
/// has to carry the properties the schema's `required` names, and it may carry another only
/// where its `additionalProperties` allows one. A section's own value is judged by the client
/// against the published subschema, not by the create.
#[tokio::test]
async fn the_published_schema_describes_each_section_and_claims_the_top_level_the_create_applies()
{
    let emulator = Emulator::new();

    // The pair each category publishes first, with the properties its schema requires.
    let mut published: Vec<(&str, String, Vec<String>)> = Vec::new();
    for category in JOB_CATEGORIES {
        let version = listed_versions(&emulator, category)
            .await
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {category:?}: expected a published version"));
        let (required, _) = published_schema(&emulator, category, &version).await;
        published.push((category, version, required));
    }

    // Every section the schema names is described: its own type, and the members it nests —
    // under `properties` for a section that is an object, under its items' `properties` for
    // one that is a list of entries — each with a type of its own.
    for (category, version, required) in &published {
        let schema = reported_schema(&emulator, category, version).await;
        for property in required {
            let case = format!("{category}/{version}: {property}");
            let section = &schema["properties"][property];
            assert!(
                section.get("type").is_some(),
                "case {case:?}: expected the section to declare its type, got {section}"
            );
            let members = section
                .get("properties")
                .or_else(|| section.get("items").and_then(|items| items.get("properties")))
                .and_then(Value::as_object)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the section's members to be described, got {section}")
                });
            assert!(
                !members.is_empty(),
                "case {case:?}: expected at least one described member, got {section}"
            );
            for (member, declared) in members {
                assert!(
                    declared.get("type").is_some(),
                    "case {case:?}/{member}: expected the member to declare its type, got \
                     {declared}"
                );
            }
        }
    }

    // Rows differ along the JSON kind every required property's value takes: a
    // configuration carries an object for one setting and a LIST for a set of inputs, and a
    // hand-written document can hold a scalar or a null. The create judges the document's top
    // level, so every row is accepted whatever a section holds.
    let value_kinds: [(&str, Value); 7] = [
        ("an empty object", json!({})),
        ("a populated object", json!({ "S3OutputPath": "s3://scorer-bucket/out/" })),
        (
            "a list of objects",
            json!([{ "DatasetArn": "arn:aws:sagemaker:us-east-1:000000000000:hub-content/catalog/DataSet/rows" }]),
        ),
        ("a string", json!("s3://scorer-bucket/out/")),
        ("a number", json!(4)),
        ("a boolean", json!(true)),
        ("null", Value::Null),
    ];
    for (index, (kind, value)) in value_kinds.iter().enumerate() {
        for (category, version, required) in &published {
            let case = format!("{category}/{version}: every property holds {kind}");
            let members: Vec<String> = required
                .iter()
                .map(|property| format!("\"{property}\":{value}"))
                .collect();
            let document = format!("{{{}}}", members.join(","));
            let name = format!("claims{index}-{category}");
            let (status, created) = emulator
                .call(
                    "CreateJob",
                    &create_body(&name, category, version, &document),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the create judges the document's top level, so it must accept \
                 this document, got {status} with {created}"
            );
        }
    }

    // The other side of the same rule: the one claim the schema DOES make about the
    // document as a whole — that it is a JSON object — is a claim the create enforces.
    let (category, version, _) = &published[0];
    // (case, the document sent, the instance type the finding names it by)
    let rows: [(&str, &str, &str); 5] = [
        ("a list", "[]", "array"),
        ("a quoted string", "\"a document\"", "string"),
        ("a number", "42", "integer"),
        ("a null", "null", "null"),
        ("text that is no JSON at all", "not a document", "string"),
    ];
    for (case, document, instance_type) in rows {
        let (status, refused) = emulator
            .call(
                "CreateJob",
                &create_body("claims-not-an-object", category, version, document),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "{SCHEMA_VALIDATION_FAILED}instance type ({instance_type}) does not match any \
                 allowed primitive type (allowed: [\"object\"])"
            ),
            "case {case:?}: the finding must name the instance type the document carried"
        );
    }
}

/// `version` with its patch component raised by one — the version a client reaches for when
/// it asks for the next revision of a published schema. `JobSchemaVersion` is
/// `^\d+\.\d+\.\d+$` (smithy_query shape=JobSchemaVersion), so each component is digits.
fn one_patch_past(version: &str) -> String {
    let parts: Vec<&str> = version.split('.').collect();
    assert_eq!(
        parts.len(),
        3,
        "case {version:?}: expected a three-component version"
    );
    let patch: u32 = parts[2]
        .parse()
        .unwrap_or_else(|error| panic!("case {version:?}: patch must be digits: {error}"));
    format!("{}.{}.{}", parts[0], parts[1], patch + 1)
}
