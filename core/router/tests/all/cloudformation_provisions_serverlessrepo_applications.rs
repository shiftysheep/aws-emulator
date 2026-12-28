// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::ServerlessRepo::Application` deploys: the
//! application is published in the AWS Serverless Application Repository's own catalogue, the
//! stack publishes the `ApplicationId` that service recorded, deleting the stack takes the
//! application away — and a declaration that service REFUSES fails the resource with its own
//! refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error.** Two crates have to agree for that to hold
//! (CloudFormation submits the template and makes the call, the Serverless Application
//! Repository serves it), so the suite lives here: a crate-local test can only ever see one
//! side of it. The admission half this crate's CloudFormation suite owns alone lives in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! serverlessrepo_application_resource_type.rs`.
//!
//! The rows of the deploy table differ along what the rule generalises over: which of the
//! type's properties the declaration carries (the three required ones alone; those plus the
//! published artefacts and a first `SemanticVersion`, which makes the publish create the
//! application's first version too; those plus the discovery `Labels` and a home page), the
//! template spelling (JSON with long-form intrinsics, YAML with the short-form tags), and how
//! many applications one stack declares.
//!
//! The UPDATE rows differ along which of the two calls a changed declaration reaches: the
//! metadata `UpdateApplication` carries, the `SemanticVersion` a new version is published
//! under, and a change NEITHER call can carry — which is reported as not applied rather than
//! as a success that dropped it.
//!
//! The refusal rows differ along the CLASS of declaration that service refuses: a `Name`
//! outside the character class an application name is keyed by, a `SemanticVersion` that is no
//! semantic version, and a `Description` past the length the member documents. Each is the
//! owning service's own refusal, reported on the resource that failed — never the
//! `Template format error: Unrecognized resource types` a type CloudFormation does not know is
//! refused with, which no row of either table may ever see.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML readers this test crate writes ONCE
// (`tests/all/query_wire.rs`).
use super::query_wire::{elements, form_encode, outputs_of};
// The SigV4 header builder is the crate's one too, and it signs for the same Region the two
// stack waits below are written against.
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::cloudformation_provisions_logs_log_groups::wait_for_stack_gone;
use crate::rds_docdb_neptune_signing_name_routing::authorization;

/// The Region every request here is signed for, and so the Region the stack's resources belong
/// to — the one the shared stack waits sign for.
const REGION: &str = "us-east-1";

/// The resource type under test, spelled as the AWS resource and property types reference
/// publishes it.
const SERVERLESSREPO_APPLICATION: &str = "AWS::ServerlessRepo::Application";

/// The `StackStatus` values the rule is stated in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The author every declaration below publishes under.
const AUTHOR: &str = "emulator";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_serverlessapplicationrepository_serverlessapplicationrepository::
            EmulatedService::new(engine),
    );
    router
}

use crate::cloudformation_query_wire::cloudformation;

/// Call one Serverless Application Repository operation over its restJson1 wire.
async fn serverlessrepo(router: &MultiServiceRouter, method: &str, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("serverlessrepo.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("serverlessrepo"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let document: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, document)
}

/// One application as that service's own `GetApplication` reports it, by the `ApplicationId`
/// the stack published, with the status the read answered.
async fn get_application(router: &MultiServiceRouter, application_id: &str) -> (u16, Value) {
    // The `ApplicationId` is a non-greedy `@httpLabel`: it carries `:` and `/` of its own, and
    // left literal they would address another path instead of one application. `form_encode` is
    // this crate's ONE escaper that leaves only RFC 3986's unreserved set literal, which is
    // exactly a single-segment escaping (`path_encode` beside it keeps `/`, so it is the wrong
    // one here).
    serverlessrepo(
        router,
        "GET",
        &format!("/applications/{}", form_encode(application_id)),
    )
    .await
}

/// The identifiers that service's own `ListApplications` reports for the account's catalogue.
async fn listed_application_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, document) = serverlessrepo(router, "GET", "/applications").await;
    assert_eq!(
        status, 200,
        "ListApplications: expected HTTP 200, got {status} with body {document}"
    );
    document
        .get("applications")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary.get("applicationId").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The semantic versions that service's own `ListApplicationVersions` reports for ONE
/// application, in the order it lists them.
async fn listed_versions(router: &MultiServiceRouter, application_id: &str) -> Vec<String> {
    let (status, document) = serverlessrepo(
        router,
        "GET",
        &format!("/applications/{}/versions", form_encode(application_id)),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListApplicationVersions {application_id:?}: expected HTTP 200, got {status} with body \
         {document}"
    );
    document
        .get("versions")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary.get("semanticVersion").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Submit a template and wait for the stack to reach `wanted`, answering the `DescribeStacks`
/// body the status was read from.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
    wanted: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack \u{2014} an \
         {SERVERLESSREPO_APPLICATION} is a type a template may declare \u{2014} got {status} \
         with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the type to be recognised, got {body}"
    );
    let (reached, described) = wait_for_stack_status(router, stack_name, wanted).await;
    assert_eq!(
        reached, wanted,
        "case {case:?}: expected the stack to reach {wanted}, got {described}"
    );
    described
}

/// What one row expects of one application the stack declares.
struct Declared {
    /// The output key whose value is the application's published `ApplicationId`.
    id_output: &'static str,
    /// The name the declaration published under, which the ARN carries and the read reports.
    name: &'static str,
    /// The description the declaration states, which the read must report back.
    description: &'static str,
    /// The version the publish created in the same call, where the declaration asks for one.
    semantic_version: Option<&'static str>,
    /// The discovery labels the declaration states, in the order it states them.
    labels: &'static [&'static str],
}

/// One row: a template and the applications it declares.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    declared: Vec<Declared>,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: the three properties the type requires, with the published
        // identity read back through `Ref`, in JSON with a long-form intrinsic.
        Row {
            case: "the required properties alone, Ref read back, JSON spelling",
            stack_name: "sar-application-round-trip",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "App": {
                        "Type": SERVERLESSREPO_APPLICATION,
                        "Properties": {
                            "Author": AUTHOR,
                            "Description": "a published application",
                            "Name": "sar-round-trip",
                        }
                    }
                },
                "Outputs": {"AppId": {"Value": {"Ref": "App"}}}
            })
            .to_string(),
            declared: vec![Declared {
                id_output: "AppId",
                name: "sar-round-trip",
                description: "a published application",
                semantic_version: None,
                labels: &[],
            }],
        },
        // A declaration carrying the published artefacts and a FIRST semantic version, which
        // is what makes the publish create the application's first version in the same call.
        Row {
            case: "the published artefacts and a first semantic version",
            stack_name: "sar-application-versioned",
            template: json!({
                "Resources": {
                    "App": {
                        "Type": SERVERLESSREPO_APPLICATION,
                        "Properties": {
                            "Author": AUTHOR,
                            "Description": "a versioned application",
                            "Name": "sar-versioned",
                            "SemanticVersion": "1.0.0",
                            "SpdxLicenseId": "Apache-2.0",
                            "LicenseUrl": "https://example.invalid/LICENSE.txt",
                            "ReadmeUrl": "https://example.invalid/README.md",
                            "SourceCodeUrl": "https://example.invalid/src",
                            "TemplateUrl": "https://example.invalid/template.yaml",
                        }
                    }
                },
                "Outputs": {"AppId": {"Value": {"Ref": "App"}}}
            })
            .to_string(),
            declared: vec![Declared {
                id_output: "AppId",
                name: "sar-versioned",
                description: "a versioned application",
                semantic_version: Some("1.0.0"),
                labels: &[],
            }],
        },
        // The YAML spelling with the short-form intrinsic, carrying the discovery labels and
        // a home page.
        Row {
            case: "the YAML spelling, with the discovery labels and a home page",
            stack_name: "sar-application-labelled",
            template: "\
Resources:
  App:
    Type: AWS::ServerlessRepo::Application
    Properties:
      Author: emulator
      Description: a labelled application
      Name: sar-labelled
      HomePageUrl: https://example.invalid/home
      Labels:
        - serverless
        - emulator
Outputs:
  AppId:
    Value: !Ref App
"
            .to_string(),
            declared: vec![Declared {
                id_output: "AppId",
                name: "sar-labelled",
                description: "a labelled application",
                semantic_version: None,
                labels: &["serverless", "emulator"],
            }],
        },
        // Two applications in one stack, each publishing its OWN identifier.
        Row {
            case: "two applications in one stack",
            stack_name: "sar-application-pair",
            template: json!({
                "Resources": {
                    "First": {
                        "Type": SERVERLESSREPO_APPLICATION,
                        "Properties": {
                            "Author": AUTHOR,
                            "Description": "the first application",
                            "Name": "sar-pair-first",
                        }
                    },
                    "Second": {
                        "Type": SERVERLESSREPO_APPLICATION,
                        "Properties": {
                            "Author": AUTHOR,
                            "Description": "the second application",
                            "Name": "sar-pair-second",
                            "SemanticVersion": "2.1.3",
                        }
                    }
                },
                "Outputs": {
                    "FirstId": {"Value": {"Ref": "First"}},
                    "SecondId": {"Value": {"Ref": "Second"}}
                }
            })
            .to_string(),
            declared: vec![
                Declared {
                    id_output: "FirstId",
                    name: "sar-pair-first",
                    description: "the first application",
                    semantic_version: None,
                    labels: &[],
                },
                Declared {
                    id_output: "SecondId",
                    name: "sar-pair-second",
                    description: "the second application",
                    semantic_version: Some("2.1.3"),
                    labels: &[],
                },
            ],
        },
    ]
}

/// The ARN prefix an `ApplicationId` of this Region carries: the service's own `arnNamespace`,
/// the Region and the account, then the `applications/<name>` resource path that service
/// derives from the published name.
fn expected_application_id(name: &str) -> String {
    format!("arn:aws:serverlessrepo:{REGION}:000000000000:applications/{name}")
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_application_the_repository_recorded() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let described =
            create_and_settle(&router, case, row.stack_name, &row.template, CREATE_COMPLETE).await;
        let outputs: BTreeMap<String, String> = outputs_of(&described);

        for declared in &row.declared {
            let application_id = outputs
                .get(declared.id_output)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no {} output in {described}", declared.id_output)
                })
                .clone();
            assert_eq!(
                application_id,
                expected_application_id(declared.name),
                "case {case:?}: expected the Ref to be the ApplicationId built around the \
                 published name, got {application_id:?}"
            );

            // The identifier the stack published is one the OWNING service resolves, and the
            // application it resolves to is the one the template declared.
            let (status, reported) = get_application(&router, &application_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the repository to resolve the published \
                 {application_id:?}, got {status} with body {reported}"
            );
            for (member, expected) in [
                ("applicationId", application_id.as_str()),
                ("name", declared.name),
                ("author", AUTHOR),
                ("description", declared.description),
            ] {
                assert_eq!(
                    reported.get(member).and_then(Value::as_str),
                    Some(expected),
                    "case {case:?}: expected the reported {member} to be {expected:?}, got \
                     {reported}"
                );
            }
            let reported_labels: Vec<&str> = reported
                .get("labels")
                .and_then(Value::as_array)
                .map(|listed| listed.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            assert_eq!(
                reported_labels.as_slice(),
                declared.labels,
                "case {case:?}: expected the declared labels to reach the catalogue, got \
                 {reported}"
            );
            let reported_version = reported
                .get("version")
                .and_then(|version| version.get("semanticVersion"))
                .and_then(Value::as_str);
            assert_eq!(
                reported_version, declared.semantic_version,
                "case {case:?}: expected the published version to be \
                 {:?}, got {reported}",
                declared.semantic_version
            );
        }
    }
}

/// Submit a revised template for a stack that exists and wait for it to reach `wanted`,
/// answering the `DescribeStacks` body the status was read from.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
    wanted: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "UpdateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    let (reached, described) = wait_for_stack_status(router, stack_name, wanted).await;
    assert_eq!(
        reached, wanted,
        "case {case:?}: expected the stack to reach {wanted}, got {described}"
    );
    described
}

/// One declaration of the application this suite's update rows revise, with the members each
/// row states.
fn revised_template(description: &str, semantic_version: Option<&str>, template_url: &str) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert("Author".to_string(), Value::String(AUTHOR.to_string()));
    properties.insert(
        "Description".to_string(),
        Value::String(description.to_string()),
    );
    properties.insert(
        "Name".to_string(),
        Value::String("sar-updated".to_string()),
    );
    properties.insert(
        "TemplateUrl".to_string(),
        Value::String(template_url.to_string()),
    );
    if let Some(semantic_version) = semantic_version {
        properties.insert(
            "SemanticVersion".to_string(),
            Value::String(semantic_version.to_string()),
        );
    }
    json!({
        "Resources": {
            "App": {"Type": SERVERLESSREPO_APPLICATION, "Properties": Value::Object(properties)}
        },
        "Outputs": {"AppId": {"Value": {"Ref": "App"}}}
    })
    .to_string()
}

/// A CHANGED declaration reaches the application the stack published: the metadata
/// `UpdateApplication` carries is rewritten in place, and a declaration naming a NEW
/// `SemanticVersion` publishes that version in the repository rather than being dropped.
#[tokio::test]
async fn a_changed_declaration_reaches_the_published_application() {
    let router = build_router();
    let stack_name = "sar-application-updated";
    let application_id = expected_application_id("sar-updated");
    let first_template = "https://example.invalid/v1/template.yaml";

    create_and_settle(
        &router,
        "the application the updates revise",
        stack_name,
        &revised_template("the first description", Some("1.0.0"), first_template),
        CREATE_COMPLETE,
    )
    .await;

    // (case, the revised declaration, the description it must report, the versions the
    // repository must then hold)
    let rows: Vec<(&str, String, &str, Vec<&str>)> = vec![
        (
            "a changed description, which UpdateApplication carries",
            revised_template("the second description", Some("1.0.0"), first_template),
            "the second description",
            vec!["1.0.0"],
        ),
        (
            "a bumped SemanticVersion, which publishes a new version",
            revised_template(
                "the second description",
                Some("1.1.0"),
                "https://example.invalid/v2/template.yaml",
            ),
            "the second description",
            vec!["1.0.0", "1.1.0"],
        ),
        (
            "a changed description beside a version the application already holds",
            revised_template(
                "the third description",
                Some("1.1.0"),
                "https://example.invalid/v2/template.yaml",
            ),
            "the third description",
            vec!["1.0.0", "1.1.0"],
        ),
    ];

    for (case, template, description, versions) in rows {
        update_and_settle(&router, case, stack_name, &template, "UPDATE_COMPLETE").await;
        let (status, reported) = get_application(&router, &application_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repository to still hold {application_id:?}, got \
             {status} with body {reported}"
        );
        assert_eq!(
            reported.get("description").and_then(Value::as_str),
            Some(description),
            "case {case:?}: expected the re-declared description to reach the application, got \
             {reported}"
        );
        let listed = listed_versions(&router, &application_id).await;
        assert_eq!(
            listed, versions,
            "case {case:?}: expected the repository to hold the versions {versions:?}, got \
             {listed:?}"
        );
    }
}

/// A change NEITHER call can carry is reported as NOT APPLIED — the resource fails and the
/// stack rolls back — rather than as a success that dropped it: a changed packaged template in
/// a declaration that names no `SemanticVersion` names no version to publish it under.
#[tokio::test]
async fn a_change_neither_call_can_carry_is_reported_as_not_applied() {
    let router = build_router();
    let case = "a changed TemplateUrl with no SemanticVersion";
    let stack_name = "sar-application-unapplied";
    let application_id = expected_application_id("sar-unapplied");
    let declaration = |template_url: &str| {
        json!({
            "Resources": {
                "App": {
                    "Type": SERVERLESSREPO_APPLICATION,
                    "Properties": {
                        "Author": AUTHOR,
                        "Description": "an application with no version",
                        "Name": "sar-unapplied",
                        "TemplateUrl": template_url,
                    }
                }
            }
        })
        .to_string()
    };

    create_and_settle(
        &router,
        case,
        stack_name,
        &declaration("https://example.invalid/v1/template.yaml"),
        CREATE_COMPLETE,
    )
    .await;
    assert!(
        listed_versions(&router, &application_id).await.is_empty(),
        "case {case:?}: expected a publish naming no SemanticVersion to create no version"
    );

    update_and_settle(
        &router,
        case,
        stack_name,
        &declaration("https://example.invalid/v2/template.yaml"),
        "UPDATE_ROLLBACK_COMPLETE",
    )
    .await;

    let (_, events) =
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    let reasons = elements(&events, "ResourceStatusReason");
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("NotImplemented")
                && reason.contains(SERVERLESSREPO_APPLICATION)),
        "case {case:?}: expected the change to be reported as not applied, got {reasons:?}"
    );
    // ...and the application is still the one the create published, with no version behind it.
    let (status, reported) = get_application(&router, &application_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the repository to still hold {application_id:?}, got {status} \
         with body {reported}"
    );
    assert!(
        listed_versions(&router, &application_id).await.is_empty(),
        "case {case:?}: expected no version to have been published, got {reported}"
    );
}

#[tokio::test]
async fn deleting_the_stack_deletes_the_applications_it_published() {    let router = build_router();
    let case = "two applications deleted with their stack";
    let stack_name = "sar-application-deleted";
    let template = json!({
        "Resources": {
            "First": {
                "Type": SERVERLESSREPO_APPLICATION,
                "Properties": {
                    "Author": AUTHOR,
                    "Description": "the first application",
                    "Name": "sar-deleted-first",
                }
            },
            "Second": {
                "Type": SERVERLESSREPO_APPLICATION,
                "Properties": {
                    "Author": AUTHOR,
                    "Description": "the second application",
                    "Name": "sar-deleted-second",
                }
            }
        },
        "Outputs": {
            "FirstId": {"Value": {"Ref": "First"}},
            "SecondId": {"Value": {"Ref": "Second"}}
        }
    })
    .to_string();

    create_and_settle(&router, case, stack_name, &template, CREATE_COMPLETE).await;
    let published: Vec<String> = ["sar-deleted-first", "sar-deleted-second"]
        .iter()
        .map(|name| expected_application_id(name))
        .collect();
    let listed = listed_application_ids(&router).await;
    for application_id in &published {
        assert!(
            listed.contains(application_id),
            "case {case:?}: expected the repository to hold {application_id:?}, got {listed:?}"
        );
    }

    let (status, deleted) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let (gone, described) = wait_for_stack_gone(&router, stack_name).await;
    assert!(
        gone,
        "case {case:?}: expected the stack's deletion to finish, got {described}"
    );

    let listed = listed_application_ids(&router).await;
    for application_id in &published {
        assert!(
            !listed.contains(application_id),
            "case {case:?}: expected {application_id:?} to be gone from the repository, got \
             {listed:?}"
        );
        let (status, reported) = get_application(&router, application_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the repository to answer 404 for the deleted \
             {application_id:?}, got {status} with body {reported}"
        );
    }
}

/// One refusal row: a declaration the Serverless Application Repository refuses, and what the
/// failed resource must report.
struct Refused {
    case: &'static str,
    stack_name: &'static str,
    /// The properties the declaration carries, which this row builds its template from.
    properties: Value,
    /// The FIXED text of the sentence that service words that class of refusal with, which the
    /// resource's failure reason has to carry.
    sentence: String,
    /// The error code that service answers, which the SDK diagnostic in the reason names, and
    /// the HTTP status that error carries from the model's own `@httpError`.
    code: &'static str,
    status: u16,
    /// The `HandlerErrorCode` class the provider files that refusal under.
    handler_error_code: &'static str,
}

fn refused() -> Vec<Refused> {
    vec![
        // The issue's own refusal: a `Name` outside the character class an application name is
        // keyed by, which is the resource segment of every `ApplicationId` that service mints.
        Refused {
            case: "a Name outside the application-name pattern",
            stack_name: "sar-application-bad-name",
            properties: json!({
                "Author": AUTHOR,
                "Description": "an application with an invalid name",
                "Name": "sar invalid name",
            }),
            sentence: "Name must follow pattern: [a-zA-Z0-9\\-]+".to_string(),
            code: "BadRequestException",
            status: 400,
            handler_error_code: "InvalidRequest",
        },
        // A `SemanticVersion` that is no semantic version: the publish would create the
        // application's first version under it, so it is held to that grammar.
        Refused {
            case: "a SemanticVersion that is no semantic version",
            stack_name: "sar-application-bad-version",
            properties: json!({
                "Author": AUTHOR,
                "Description": "an application with an invalid version",
                "Name": "sar-bad-version",
                "SemanticVersion": "one-point-oh",
            }),
            sentence: "not valid semantic version".to_string(),
            code: "BadRequestException",
            status: 400,
            handler_error_code: "InvalidRequest",
        },
        // A `Description` one character past the length the member documents, which is a bound
        // the model constrains nowhere and the owning service enforces itself.
        Refused {
            case: "a Description past its documented maximum length",
            stack_name: "sar-application-long-description",
            properties: json!({
                "Author": AUTHOR,
                "Description": "d".repeat(257),
                "Name": "sar-long-description",
            }),
            sentence: "Description must have length between 1 and 256".to_string(),
            code: "BadRequestException",
            status: 400,
            handler_error_code: "InvalidRequest",
        },
    ]
}

#[tokio::test]
async fn a_declaration_the_repository_refuses_rolls_the_stack_back() {
    for row in refused() {
        let router = build_router();
        let case = row.case;
        let template = json!({
            "Resources": {
                "App": {
                    "Type": SERVERLESSREPO_APPLICATION,
                    "Properties": row.properties,
                }
            },
            "Outputs": {"AppId": {"Value": {"Ref": "App"}}}
        })
        .to_string();

        let described =
            create_and_settle(&router, case, row.stack_name, &template, ROLLBACK_COMPLETE).await;
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        // The failure is the OWNING service's own refusal, on the resource that failed, and
        // never a refusal of the template: no event reports a template-format error at all.
        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", row.stack_name)]).await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        let expected_envelope = format!(
            "(Service: ServerlessApplicationRepository; Operation: CreateApplication; Status \
             Code: {}; Error Code: {};",
            row.status, row.code
        );
        let expected_suffix = format!("HandlerErrorCode: {}", row.handler_error_code);
        assert!(
            reasons.iter().any(|reason| reason.contains(&row.sentence)
                && reason.contains(&expected_envelope)
                && reason.contains(&expected_suffix)),
            "case {case:?}: expected a failure reason carrying {:?}, {expected_envelope:?} and \
             {expected_suffix:?}, got {reasons:?}",
            row.sentence
        );

        // And nothing was published: the repository's own catalogue holds no application.
        let listed = listed_application_ids(&router).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the repository to hold no application, got {listed:?}"
        );
    }
}
