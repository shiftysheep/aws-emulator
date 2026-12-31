// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares one of the seven `AWS::AppStream::*`
//! APPLICATION-and-IDENTITY types deploys: the app block a virtual hard disk is stored as, the
//! application an Elastic fleet streams, the Directory Config object a streaming resource joins
//! a domain through, the entitlement that gates a stack's applications, the user of the
//! account's own pool and the two bindings — an application entitled to an entitlement and a
//! user entitled to a stack — are created in Amazon AppStream 2.0's own control plane, the
//! stack publishes the handle each resource is addressed by, a changed declaration reaches that
//! service's own `Update…` where it publishes one, and deleting the stack takes every one of
//! them away.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! what the stack publishes is a handle that service's own read resolves, and what that service
//! refuses is a failed resource with its own sentence rather than a template-format error.**
//!
//! The read-back rows differ along what the rule generalises over: which of the seven types the
//! resource is, how its owning service is asked about it (a read addressed by the ARN the stack
//! published, one narrowed by the declaration's own members, and one that reports a whole
//! pool), whether what identifies it is an ARN that service built, the one name it is keyed by,
//! or a pair or triple of declared values, and — for a type whose ARN is a value it HAS rather
//! than the handle it is addressed by — that the ARN the stack publishes is the one that
//! service's own read answers.
//!
//! The update rows differ along WHICH type takes a changed declaration in place and which
//! property changes: a Directory Config object's organizational units, an application's
//! description and an entitlement's attributes.
//!
//! Amazon AppStream 2.0 is mounted beside this service on ONE engine, in this suite's own
//! router, so every resource is read back through the wire that service really serves. The
//! suite lives in THIS crate rather than in the router's test target because it needs exactly
//! two service crates, and that target links every service crate of the workspace under a link
//! budget the merge gate measures.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_stack, member, settled_stack, xml_text, xml_texts, REGION};

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with, read
/// off the crate so the suite tracks what this service really joins with.
///
/// `pub(crate)` because the sibling suite over the four STREAMING types of this family reads the
/// same values and drives the same two services
/// ([`crate::appstream_streaming_estate_provisioning`]), and one reading of each is what keeps
/// the two from disagreeing.
pub(crate) const COMPOSITE_IDENTITY_SEPARATOR: &str =
    service_com_amazonaws_cloudformation_cloudformation::state::template::COMPOSITE_IDENTITY_SEPARATOR;

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with.
pub(crate) const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The only `AuthenticationType` the user pool operations manage ("You must specify USERPOOL").
const USER_POOL: &str = "USERPOOL";

/// The bucket the declarations below name. Nothing is fetched from it: the location is what the
/// declaration states and what the owning service records for the resource.
const SOURCE_BUCKET: &str = "appstream-packages";

/// This suite's own router: CloudFormation and the service that owns the seven types, on one
/// engine, exactly as `core/router/src/lib.rs` mounts them.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(engine),
    );
    router
}

/// Call one Amazon AppStream 2.0 operation over the awsJson1_1 wire its model declares.
pub(crate) async fn appstream(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("appstream2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("PhotonAdminProxyService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appstream/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The one template this suite deploys, with the entitlement's attribute value, the Directory
/// Config object's organizational unit and the application's description stated by the caller
/// so the update rows can restate them.
fn template(organizational_unit: &str, description: &str, attribute_value: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Directory": {
                "Type": "AWS::AppStream::DirectoryConfig",
                "Properties": {
                    "DirectoryName": "corp.example.com",
                    "OrganizationalUnitDistinguishedNames": [organizational_unit],
                    "ServiceAccountCredentials": {
                        "AccountName": "corp\\appstream",
                        "AccountPassword": "a-service-account-password",
                    },
                },
            },
            "Block": {
                "Type": "AWS::AppStream::AppBlock",
                "Properties": {
                    "Name": "demo-block",
                    "Description": "the demo app block",
                    "DisplayName": "Demo app block",
                    "PackagingType": "CUSTOM",
                    "SourceS3Location": {
                        "S3Bucket": SOURCE_BUCKET,
                        "S3Key": "disks/demo.vhdx",
                    },
                    "SetupScriptDetails": {
                        "ScriptS3Location": {
                            "S3Bucket": SOURCE_BUCKET,
                            "S3Key": "scripts/setup.ps1",
                        },
                        "ExecutablePath": "C:\\scripts\\setup.ps1",
                        "TimeoutInSeconds": 60,
                    },
                    "Tags": [{"Key": "team", "Value": "platform"}],
                },
            },
            "App": {
                "Type": "AWS::AppStream::Application",
                "Properties": {
                    "Name": "demo-app",
                    "Description": description,
                    "DisplayName": "Demo application",
                    "AppBlockArn": {"Fn::GetAtt": ["Block", "Arn"]},
                    "IconS3Location": {
                        "S3Bucket": SOURCE_BUCKET,
                        "S3Key": "icons/demo.png",
                    },
                    "LaunchPath": "C:\\demo\\demo.exe",
                    "LaunchParameters": "--demo",
                    "WorkingDirectory": "C:\\demo",
                    "Platforms": ["WINDOWS_SERVER_2019"],
                    "InstanceFamilies": ["GENERAL_PURPOSE"],
                },
            },
            "Stack": {
                "Type": "AWS::AppStream::Stack",
                "Properties": {"Name": "demo-stack"},
            },
            "Entitlement": {
                "Type": "AWS::AppStream::Entitlement",
                "Properties": {
                    "Name": "demo-entitlement",
                    "StackName": {"Ref": "Stack"},
                    "Description": "the demo entitlement",
                    "AppVisibility": "ASSOCIATED",
                    "Attributes": [{"Name": "department", "Value": attribute_value}],
                },
            },
            "EntitledApp": {
                "Type": "AWS::AppStream::ApplicationEntitlementAssociation",
                "Properties": {
                    "StackName": {"Ref": "Stack"},
                    "EntitlementName": "demo-entitlement",
                    "ApplicationIdentifier": {"Ref": "App"},
                },
                "DependsOn": ["Entitlement"],
            },
            "User": {
                "Type": "AWS::AppStream::User",
                "Properties": {
                    "UserName": "ada@example.com",
                    "AuthenticationType": USER_POOL,
                    "FirstName": "Ada",
                    "LastName": "Lovelace",
                    "MessageAction": "SUPPRESS",
                },
            },
            "UserOnStack": {
                "Type": "AWS::AppStream::StackUserAssociation",
                "Properties": {
                    "StackName": {"Ref": "Stack"},
                    "UserName": "ada@example.com",
                    "AuthenticationType": USER_POOL,
                    "SendEmailNotification": false,
                },
                "DependsOn": ["User"],
            },
        },
        "Outputs": {
            "DirectoryRef": {"Value": {"Ref": "Directory"}},
            "BlockRef": {"Value": {"Ref": "Block"}},
            "BlockArn": {"Value": {"Fn::GetAtt": ["Block", "Arn"]}},
            "AppRef": {"Value": {"Ref": "App"}},
            "AppArn": {"Value": {"Fn::GetAtt": ["App", "Arn"]}},
            "EntitlementRef": {"Value": {"Ref": "Entitlement"}},
            "EntitledAppRef": {"Value": {"Ref": "EntitledApp"}},
            "UserRef": {"Value": {"Ref": "User"}},
            "UserArn": {"Value": {"Fn::GetAtt": ["User", "Arn"]}},
            "UserOnStackRef": {"Value": {"Ref": "UserOnStack"}},
        },
    })
    .to_string()
}

/// The record of `member` whose `key` carries `wanted`, out of a read's answer.
pub(crate) fn one_of(answered: &Value, member: &str, key: &str, wanted: &str) -> Option<Value> {
    answered
        .get(member)
        .and_then(Value::as_array)
        .and_then(|records| {
            records
                .iter()
                .find(|record| record[key].as_str() == Some(wanted))
                .cloned()
        })
}

/// One output of the settled stack, which the deployment must have published.
pub(crate) fn output(described: &str, key: &str) -> String {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    keys.iter()
        .zip(&values)
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("no {key} output in {described}"))
}

/// Submit one template and wait for the deployment to settle. The submit itself must be
/// ACCEPTED: a published resource type is never refused as a template-format error.
pub(crate) async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    body: &str,
) -> String {
    let (status, answered) = create_stack(router, stack_name, body, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::AppStream::* type AWS \
         publishes is one a template may declare — got {status} with body {answered}"
    );
    assert!(
        !answered.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every declared type to be recognised, got {answered}"
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// Apply a changed template to the stack and wait for the update to settle.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    body: &str,
) -> String {
    let (status, answered) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack_name),
            member("TemplateBody", body),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {answered}"
    );
    settled_stack(case, router, REGION, stack_name).await
}

#[tokio::test]
async fn the_application_and_identity_estate_round_trips_through_the_owning_service() {
    let case = "the whole application-and-identity estate in one body";
    let stack_name = "appstream-applications";
    let router = build_router();
    let body = create_and_settle(
        &router,
        case,
        stack_name,
        &template("OU=Streaming,DC=corp,DC=example,DC=com", "the demo app", "eng"),
    )
    .await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to settle complete, got {body}"
    );

    // The APP BLOCK: its `Ref` is the ARN that service built, which is the handle
    // `DescribeAppBlocks` resolves.
    let block_arn = output(&body, "BlockRef");
    assert_eq!(
        block_arn,
        output(&body, "BlockArn"),
        "case {case:?}: expected the app block's Ref and its Arn attribute to be one value"
    );
    assert!(
        block_arn.contains(":app-block/demo-block"),
        "case {case:?}: expected the app block's ARN to name it, got {block_arn:?}"
    );
    let (status, answered) =
        appstream(&router, "DescribeAppBlocks", &json!({"Arns": [block_arn]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the app block to be reported, got {status} {answered}"
    );
    let block = one_of(&answered, "AppBlocks", "Arn", &block_arn)
        .unwrap_or_else(|| panic!("case {case:?}: no app block reported for {block_arn}"));
    assert_eq!(
        block["PackagingType"].as_str(),
        Some("CUSTOM"),
        "case {case:?}: expected the declared packaging on the app block, got {block}"
    );
    assert_eq!(
        block["SetupScriptDetails"]["TimeoutInSeconds"].as_i64(),
        Some(60),
        "case {case:?}: expected the declared setup script on the app block, got {block}"
    );

    // The APPLICATION, bound to the app block the stack created in the same deployment.
    let app_arn = output(&body, "AppRef");
    assert_eq!(
        app_arn,
        output(&body, "AppArn"),
        "case {case:?}: expected the application's Ref and its Arn attribute to be one value"
    );
    let (_, answered) =
        appstream(&router, "DescribeApplications", &json!({"Arns": [app_arn]})).await;
    let application = one_of(&answered, "Applications", "Arn", &app_arn)
        .unwrap_or_else(|| panic!("case {case:?}: no application reported for {app_arn}"));
    assert_eq!(
        application["AppBlockArn"].as_str(),
        Some(block_arn.as_str()),
        "case {case:?}: expected the application bound to the stack's app block, got \
         {application}"
    );
    assert_eq!(
        application["Description"].as_str(),
        Some("the demo app"),
        "case {case:?}: expected the declared description, got {application}"
    );

    // The DIRECTORY CONFIG: its `Ref` is the directory name every call on one takes.
    assert_eq!(
        output(&body, "DirectoryRef"),
        "corp.example.com",
        "case {case:?}: expected the object's Ref to be the directory it is"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeDirectoryConfigs",
        &json!({"DirectoryNames": ["corp.example.com"]}),
    )
    .await;
    let directory = one_of(&answered, "DirectoryConfigs", "DirectoryName", "corp.example.com")
        .unwrap_or_else(|| panic!("case {case:?}: no Directory Config object reported"));
    assert_eq!(
        directory["OrganizationalUnitDistinguishedNames"],
        json!(["OU=Streaming,DC=corp,DC=example,DC=com"]),
        "case {case:?}: expected the declared organizational unit, got {directory}"
    );

    // The ENTITLEMENT: its `Ref` is the `(StackName, Name)` pair that service keys one by.
    assert_eq!(
        output(&body, "EntitlementRef"),
        format!("demo-stack{COMPOSITE_IDENTITY_SEPARATOR}demo-entitlement"),
        "case {case:?}: expected the entitlement's Ref to be the pair it is keyed by"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeEntitlements",
        &json!({"StackName": "demo-stack", "Name": "demo-entitlement"}),
    )
    .await;
    let entitlement = one_of(&answered, "Entitlements", "Name", "demo-entitlement")
        .unwrap_or_else(|| panic!("case {case:?}: no entitlement reported"));
    assert_eq!(
        entitlement["Attributes"],
        json!([{"Name": "department", "Value": "eng"}]),
        "case {case:?}: expected the declared attribute on the entitlement, got {entitlement}"
    );

    // The APPLICATION/ENTITLEMENT binding: its `Ref` is the triple it binds, and that service
    // reports the application as entitled through the entitlement.
    assert_eq!(
        output(&body, "EntitledAppRef"),
        format!(
            "demo-stack{COMPOSITE_IDENTITY_SEPARATOR}demo-entitlement\
             {COMPOSITE_IDENTITY_SEPARATOR}{app_arn}"
        ),
        "case {case:?}: expected the binding's Ref to be the triple it binds"
    );
    let (_, answered) = appstream(
        &router,
        "ListEntitledApplications",
        &json!({"StackName": "demo-stack", "EntitlementName": "demo-entitlement"}),
    )
    .await;
    assert!(
        one_of(
            &answered,
            "EntitledApplications",
            "ApplicationIdentifier",
            &app_arn
        )
        .is_some(),
        "case {case:?}: expected the application entitled through the entitlement, got \
         {answered}"
    );

    // The USER and the USER/STACK binding: each `Ref` is the identity its declaration states.
    assert_eq!(
        output(&body, "UserRef"),
        format!("ada@example.com{COMPOSITE_IDENTITY_SEPARATOR}{USER_POOL}"),
        "case {case:?}: expected the user's Ref to be the pool identity it is"
    );
    assert_eq!(
        output(&body, "UserOnStackRef"),
        format!(
            "demo-stack{COMPOSITE_IDENTITY_SEPARATOR}ada@example.com\
             {COMPOSITE_IDENTITY_SEPARATOR}{USER_POOL}"
        ),
        "case {case:?}: expected the binding's Ref to be the triple it binds"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeUsers",
        &json!({"AuthenticationType": USER_POOL}),
    )
    .await;
    let user = one_of(&answered, "Users", "UserName", "ada@example.com")
        .unwrap_or_else(|| panic!("case {case:?}: no user reported, body {answered}"));
    assert_eq!(
        user["FirstName"].as_str(),
        Some("Ada"),
        "case {case:?}: expected the declared first name on the pool user, got {user}"
    );
    // One user has ONE ARN: the `Arn` the stack publishes for the user is the same string that
    // service's own read answers for it, rather than one the stack derived.
    assert_eq!(
        output(&body, "UserArn"),
        user["Arn"].as_str().unwrap_or_default(),
        "case {case:?}: expected the user's Arn attribute to be the ARN DescribeUsers reports, \
         got {user}"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeUserStackAssociations",
        &json!({
            "StackName": "demo-stack",
            "UserName": "ada@example.com",
            "AuthenticationType": USER_POOL,
        }),
    )
    .await;
    assert!(
        one_of(&answered, "UserStackAssociations", "UserName", "ada@example.com").is_some(),
        "case {case:?}: expected the user/stack binding to be reported, got {answered}"
    );

    // A CHANGED declaration of a type that service publishes an `Update…` for is applied to the
    // resource the stack already has: each keeps the identity it was created under.
    let updated = update_and_settle(
        &router,
        case,
        stack_name,
        &template(
            "OU=Builders,DC=corp,DC=example,DC=com",
            "the demo app, revised",
            "research",
        ),
    )
    .await;
    assert_eq!(
        xml_text(&updated, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to settle complete, got {updated}"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeDirectoryConfigs",
        &json!({"DirectoryNames": ["corp.example.com"]}),
    )
    .await;
    let directory = one_of(&answered, "DirectoryConfigs", "DirectoryName", "corp.example.com")
        .unwrap_or_else(|| panic!("case {case:?}: no object after the update"));
    assert_eq!(
        directory["OrganizationalUnitDistinguishedNames"],
        json!(["OU=Builders,DC=corp,DC=example,DC=com"]),
        "case {case:?}: expected the changed organizational unit in place, got {directory}"
    );
    let (_, answered) =
        appstream(&router, "DescribeApplications", &json!({"Arns": [app_arn]})).await;
    let application = one_of(&answered, "Applications", "Arn", &app_arn)
        .unwrap_or_else(|| panic!("case {case:?}: no application after the update"));
    assert_eq!(
        application["Description"].as_str(),
        Some("the demo app, revised"),
        "case {case:?}: expected the changed description in place, got {application}"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeEntitlements",
        &json!({"StackName": "demo-stack", "Name": "demo-entitlement"}),
    )
    .await;
    let entitlement = one_of(&answered, "Entitlements", "Name", "demo-entitlement")
        .unwrap_or_else(|| panic!("case {case:?}: no entitlement after the update"));
    assert_eq!(
        entitlement["Attributes"],
        json!([{"Name": "department", "Value": "research"}]),
        "case {case:?}: expected the changed attribute in place, got {entitlement}"
    );

    // Deleting the stack takes every resource away in the service that held them.
    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    settled_stack(case, &router, REGION, stack_name).await;
    let (status, answered) =
        appstream(&router, "DescribeAppBlocks", &json!({"Arns": [block_arn]})).await;
    assert_ne!(
        status, 200,
        "case {case:?}: expected the app block to be gone after the stack was deleted, got \
         {answered}"
    );
    let (_, answered) = appstream(
        &router,
        "DescribeUsers",
        &json!({"AuthenticationType": USER_POOL}),
    )
    .await;
    assert!(
        one_of(&answered, "Users", "UserName", "ada@example.com").is_none(),
        "case {case:?}: expected the pool user to be gone after the stack was deleted, got \
         {answered}"
    );
}

#[tokio::test]
async fn a_declaration_the_owning_service_refuses_fails_the_resource() {
    // The rows differ along WHO refuses and over what: an application naming an app block
    // nothing created, an entitlement naming a stack nothing created, and a user/stack binding
    // naming a user the pool does not hold — which that service reports as a per-item error of
    // a BATCH rather than as a refusal of the call, so a success carrying one is a binding
    // nothing recorded.
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "an application naming an app block nothing created",
            "appstream-app-no-block",
            json!({
                "Resources": {
                    "App": {
                        "Type": "AWS::AppStream::Application",
                        "Properties": {
                            "Name": "doomed-app",
                            "AppBlockArn": format!(
                                "arn:aws:appstream:{REGION}:000000000000:app-block/never-made"
                            ),
                            "IconS3Location": {
                                "S3Bucket": SOURCE_BUCKET,
                                "S3Key": "icons/demo.png",
                            },
                            "LaunchPath": "C:\\demo\\demo.exe",
                            "Platforms": ["WINDOWS_SERVER_2019"],
                            "InstanceFamilies": ["GENERAL_PURPOSE"],
                        },
                    }
                }
            })
            .to_string(),
        ),
        (
            "an entitlement naming a stack nothing created",
            "appstream-entitlement-no-stack",
            json!({
                "Resources": {
                    "Entitlement": {
                        "Type": "AWS::AppStream::Entitlement",
                        "Properties": {
                            "Name": "doomed-entitlement",
                            "StackName": "never-made-stack",
                            "AppVisibility": "ALL",
                            "Attributes": [{"Name": "department", "Value": "eng"}],
                        },
                    }
                }
            })
            .to_string(),
        ),
        (
            "a user/stack binding naming a user the pool does not hold",
            "appstream-binding-no-user",
            json!({
                "Resources": {
                    "Stack": {
                        "Type": "AWS::AppStream::Stack",
                        "Properties": {"Name": "lonely-stack"},
                    },
                    "UserOnStack": {
                        "Type": "AWS::AppStream::StackUserAssociation",
                        "Properties": {
                            "StackName": {"Ref": "Stack"},
                            "UserName": "nobody@example.com",
                            "AuthenticationType": USER_POOL,
                        },
                    },
                }
            })
            .to_string(),
        ),
    ];

    for (case, stack_name, body) in rows {
        let router = build_router();
        let described = create_and_settle(&router, case, stack_name, &body).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the failed create to roll back, got {described}"
        );

        let (_, events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", stack_name)],
        )
        .await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = xml_texts(&events, "ResourceStatusReason");
        assert!(
            !reasons.is_empty(),
            "case {case:?}: expected the failed resource to carry the owning service's refusal, \
             got {events}"
        );
        assert!(
            !reasons.iter().any(|reason| reason.contains("NotImplemented")),
            "case {case:?}: expected the owning service's own refusal rather than an \
             unimplemented one, got {reasons:?}"
        );
    }
}
