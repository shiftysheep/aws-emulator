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
//! Two crates have to agree for that to hold (CloudFormation submits the template and makes the
//! calls, Amazon AppStream 2.0 serves them), so the suite lives here: a crate-local test can
//! only ever see one side of it. Its sibling
//! (`cloudformation_provisions_appstream_estate.rs`) pins the same rule for the four streaming
//! types, and the cloudformation crate's own `appstream_resource_types.rs` pins the half that
//! crate owns alone.
//!
//! The read-back rows differ along what the rule generalises over: which of the seven types the
//! resource is, how its owning service is asked about it (a read addressed by the ARN the stack
//! published, one narrowed by the declaration's own members, and one that reports a whole
//! pool), and whether what identifies it is an ARN that service built, the one name it is keyed
//! by, or a pair or triple of declared values.
//!
//! The update rows differ along WHICH type takes a changed declaration in place and which
//! property changes: a Directory Config object's organizational units, an application's
//! description and an entitlement's attributes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{elements, opt_element, outputs_of};

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with, read
/// off the crate so the test tracks what this service really joins with.
const COMPOSITE_IDENTITY_SEPARATOR: &str =
    service_com_amazonaws_cloudformation_cloudformation::state::template::COMPOSITE_IDENTITY_SEPARATOR;

/// The region every request here is signed for, and so the region the stacks belong to.
const REGION: &str = "us-east-1";

/// How long a wait for a condition may run before the test gives up. Generous on purpose: what
/// is asserted is the condition, never the wall clock.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long to leave between two looks at a condition that has not held yet.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for the seven types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The only `AuthenticationType` the user pool operations manage ("You must specify USERPOOL").
const USER_POOL: &str = "USERPOOL";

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
        service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(engine),
    );
    router
}

use crate::cloudformation_query_wire::{authorization, cloudformation};

/// Call one Amazon AppStream 2.0 operation over the awsJson1_1 wire its model declares.
async fn appstream(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("appstream2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("PhotonAdminProxyService.{operation}"),
        )
        .header("authorization", authorization("appstream"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `DescribeStacks` answer for a stack whose operation has settled in a terminal status.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never left {reported}, last body {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Submit one template and wait for the deployment to settle, answering the `DescribeStacks`
/// body. The submit itself must be ACCEPTED: a published resource type is never refused as a
/// template-format error.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::AppStream::* type AWS \
         publishes is one a template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every declared type to be recognised, got {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// Apply a changed template to the stack and wait for the update to settle.
async fn update_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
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
    settled_stack(router, case, stack_name).await
}

/// The S3 location the declarations below name — the bucket and keys the app block's disk, its
/// setup script and the application's icon live under. Nothing is fetched from them here: the
/// location is what the declaration states and what the owning service records for the
/// resource.
const SOURCE_BUCKET: &str = "appstream-packages";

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
            "UserOnStackRef": {"Value": {"Ref": "UserOnStack"}},
        },
    })
    .to_string()
}

/// The app block Amazon AppStream 2.0 reports for `arn`, or `None` where it holds none.
async fn described_app_block(router: &MultiServiceRouter, arn: &str) -> Option<Value> {
    let (status, answered) = appstream(router, "DescribeAppBlocks", &json!({"Arns": [arn]})).await;
    if status != 200 {
        return None;
    }
    one_of(&answered, "AppBlocks", "Arn", arn)
}

/// The application that service reports for `arn`, or `None` where it holds none.
async fn described_application(router: &MultiServiceRouter, arn: &str) -> Option<Value> {
    let (status, answered) =
        appstream(router, "DescribeApplications", &json!({"Arns": [arn]})).await;
    if status != 200 {
        return None;
    }
    one_of(&answered, "Applications", "Arn", arn)
}

/// The Directory Config object that service reports for `directory_name`.
async fn described_directory_config(
    router: &MultiServiceRouter,
    directory_name: &str,
) -> Option<Value> {
    let (status, answered) = appstream(
        router,
        "DescribeDirectoryConfigs",
        &json!({"DirectoryNames": [directory_name]}),
    )
    .await;
    if status != 200 {
        return None;
    }
    one_of(
        &answered,
        "DirectoryConfigs",
        "DirectoryName",
        directory_name,
    )
}

/// The entitlement that service reports for one stack's name.
async fn described_entitlement(
    router: &MultiServiceRouter,
    stack_name: &str,
    name: &str,
) -> Option<Value> {
    let (status, answered) = appstream(
        router,
        "DescribeEntitlements",
        &json!({"StackName": stack_name, "Name": name}),
    )
    .await;
    if status != 200 {
        return None;
    }
    one_of(&answered, "Entitlements", "Name", name)
}

/// The pool identity that service reports for one user name.
async fn described_user(router: &MultiServiceRouter, user_name: &str) -> Option<Value> {
    let (status, answered) = appstream(
        router,
        "DescribeUsers",
        &json!({"AuthenticationType": USER_POOL}),
    )
    .await;
    if status != 200 {
        return None;
    }
    one_of(&answered, "Users", "UserName", user_name)
}

/// The user/stack binding that service reports for one triple.
async fn described_user_stack_association(
    router: &MultiServiceRouter,
    stack_name: &str,
    user_name: &str,
) -> Option<Value> {
    let (status, answered) = appstream(
        router,
        "DescribeUserStackAssociations",
        &json!({
            "StackName": stack_name,
            "UserName": user_name,
            "AuthenticationType": USER_POOL,
        }),
    )
    .await;
    if status != 200 {
        return None;
    }
    one_of(&answered, "UserStackAssociations", "UserName", user_name)
}

/// The application identifiers that service reports as entitled through one entitlement.
async fn entitled_applications(
    router: &MultiServiceRouter,
    stack_name: &str,
    entitlement_name: &str,
) -> Vec<String> {
    let (status, answered) = appstream(
        router,
        "ListEntitledApplications",
        &json!({"StackName": stack_name, "EntitlementName": entitlement_name}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    answered
        .get("EntitledApplications")
        .and_then(Value::as_array)
        .map(|records| {
            records
                .iter()
                .filter_map(|record| {
                    record["ApplicationIdentifier"]
                        .as_str()
                        .map(ToString::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The record of `member` whose `key` carries `wanted`, out of a read's answer.
fn one_of(answered: &Value, member: &str, key: &str, wanted: &str) -> Option<Value> {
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
fn output(outputs: &std::collections::BTreeMap<String, String>, key: &str, body: &str) -> String {
    outputs
        .get(key)
        .unwrap_or_else(|| panic!("no {key} output in {body}"))
        .clone()
}

/// Wait until `look` reports the resource gone, as a stack's own teardown makes it.
async fn wait_until_gone<F, Fut>(case: &str, what: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        if look().await {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} to be gone from Amazon AppStream 2.0 after the stack \
             was deleted"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The whole estate deploys, every resource is reported by the service that OWNS it under the
/// handle the stack published, a changed declaration of a type that service publishes an
/// `Update…` for is applied in place, and deleting the stack takes every one of them away.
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
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {body}"
    );
    let outputs = outputs_of(&body);

    // The APP BLOCK: "Ref returns the ARN", which is also its one ARN attribute, and that ARN
    // is the handle `DescribeAppBlocks` resolves.
    let block_arn = output(&outputs, "BlockRef", &body);
    assert_eq!(
        block_arn,
        output(&outputs, "BlockArn", &body),
        "case {case:?}: expected the app block's Ref and its Arn attribute to be one value"
    );
    assert!(
        block_arn.contains(":app-block/demo-block"),
        "case {case:?}: expected the app block's ARN to name it, got {block_arn:?}"
    );
    let block = described_app_block(&router, &block_arn)
        .await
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

    // The APPLICATION, bound to the app block the stack created in the same deployment: the
    // `Fn::GetAtt` the declaration read resolved to the ARN that service built.
    let app_arn = output(&outputs, "AppRef", &body);
    assert_eq!(
        app_arn,
        output(&outputs, "AppArn", &body),
        "case {case:?}: expected the application's Ref and its Arn attribute to be one value"
    );
    let application = described_application(&router, &app_arn)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no application reported for {app_arn}"));
    assert_eq!(
        application["AppBlockArn"].as_str(),
        Some(block_arn.as_str()),
        "case {case:?}: expected the application to be bound to the app block the same stack \
         created, got {application}"
    );
    assert_eq!(
        application["Description"].as_str(),
        Some("the demo app"),
        "case {case:?}: expected the declared description on the application, got {application}"
    );

    // The DIRECTORY CONFIG: its `Ref` is the directory name every call on one takes.
    let directory_name = output(&outputs, "DirectoryRef", &body);
    assert_eq!(
        directory_name, "corp.example.com",
        "case {case:?}: expected the Directory Config object's Ref to be its directory name"
    );
    let directory = described_directory_config(&router, &directory_name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no Directory Config reported, body {body}"));
    assert_eq!(
        directory["OrganizationalUnitDistinguishedNames"],
        json!(["OU=Streaming,DC=corp,DC=example,DC=com"]),
        "case {case:?}: expected the declared organizational unit, got {directory}"
    );

    // The ENTITLEMENT: its `Ref` is the `(StackName, Name)` pair that service keys one by.
    assert_eq!(
        output(&outputs, "EntitlementRef", &body),
        format!("demo-stack{COMPOSITE_IDENTITY_SEPARATOR}demo-entitlement"),
        "case {case:?}: expected the entitlement's Ref to be the pair it is keyed by"
    );
    let entitlement = described_entitlement(&router, "demo-stack", "demo-entitlement")
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no entitlement reported, body {body}"));
    assert_eq!(
        entitlement["Attributes"],
        json!([{"Name": "department", "Value": "eng"}]),
        "case {case:?}: expected the declared attribute on the entitlement, got {entitlement}"
    );

    // The APPLICATION/ENTITLEMENT binding: its `Ref` is the triple it binds, and that service
    // reports the application as entitled through the entitlement.
    assert_eq!(
        output(&outputs, "EntitledAppRef", &body),
        format!(
            "demo-stack{COMPOSITE_IDENTITY_SEPARATOR}demo-entitlement\
             {COMPOSITE_IDENTITY_SEPARATOR}{app_arn}"
        ),
        "case {case:?}: expected the binding's Ref to be the triple it binds"
    );
    let entitled = entitled_applications(&router, "demo-stack", "demo-entitlement").await;
    assert!(
        entitled.contains(&app_arn),
        "case {case:?}: expected {app_arn:?} entitled through the entitlement, got {entitled:?}"
    );

    // The USER and the USER/STACK binding: each `Ref` is the identity its declaration states,
    // and the pool and the binding read back.
    assert_eq!(
        output(&outputs, "UserRef", &body),
        format!("ada@example.com{COMPOSITE_IDENTITY_SEPARATOR}{USER_POOL}"),
        "case {case:?}: expected the user's Ref to be the pool identity it is"
    );
    assert_eq!(
        output(&outputs, "UserOnStackRef", &body),
        format!(
            "demo-stack{COMPOSITE_IDENTITY_SEPARATOR}ada@example.com\
             {COMPOSITE_IDENTITY_SEPARATOR}{USER_POOL}"
        ),
        "case {case:?}: expected the binding's Ref to be the triple it binds"
    );
    let user = described_user(&router, "ada@example.com")
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no user reported, body {body}"));
    assert_eq!(
        user["FirstName"].as_str(),
        Some("Ada"),
        "case {case:?}: expected the declared first name on the pool user, got {user}"
    );
    assert!(
        described_user_stack_association(&router, "demo-stack", "ada@example.com")
            .await
            .is_some(),
        "case {case:?}: expected the user/stack binding to be reported, body {body}"
    );

    // A CHANGED declaration of a type that service publishes an `Update…` for is applied to the
    // resource the stack already has: the object, the application and the entitlement each keep
    // the identity they were created under.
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
        opt_element(&updated, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {updated}"
    );
    let directory = described_directory_config(&router, &directory_name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no Directory Config after the update"));
    assert_eq!(
        directory["OrganizationalUnitDistinguishedNames"],
        json!(["OU=Builders,DC=corp,DC=example,DC=com"]),
        "case {case:?}: expected the changed organizational unit in place, got {directory}"
    );
    let application = described_application(&router, &app_arn)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no application after the update"));
    assert_eq!(
        application["Description"].as_str(),
        Some("the demo app, revised"),
        "case {case:?}: expected the changed description in place, got {application}"
    );
    let entitlement = described_entitlement(&router, "demo-stack", "demo-entitlement")
        .await
        .unwrap_or_else(|| panic!("case {case:?}: no entitlement after the update"));
    assert_eq!(
        entitlement["Attributes"],
        json!([{"Name": "department", "Value": "research"}]),
        "case {case:?}: expected the changed attribute in place, got {entitlement}"
    );

    // Deleting the stack takes every resource away in the service that held them.
    let (status, deleted) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    wait_until_gone(case, "the app block", || async {
        described_app_block(&router, &block_arn).await.is_none()
    })
    .await;
    wait_until_gone(case, "the application", || async {
        described_application(&router, &app_arn).await.is_none()
    })
    .await;
    wait_until_gone(case, "the Directory Config object", || async {
        described_directory_config(&router, &directory_name)
            .await
            .is_none()
    })
    .await;
    wait_until_gone(case, "the pool user", || async {
        described_user(&router, "ada@example.com").await.is_none()
    })
    .await;
    wait_until_gone(case, "the entitled application", || async {
        entitled_applications(&router, "demo-stack", "demo-entitlement")
            .await
            .is_empty()
    })
    .await;
    wait_until_gone(case, "the user/stack binding", || async {
        described_user_stack_association(&router, "demo-stack", "ada@example.com")
            .await
            .is_none()
    })
    .await;
}

/// A declaration the OWNING service refuses fails that RESOURCE, with that service's own
/// refusal on the failed resource and the stack rolled back — never a template-format error,
/// and never a success for a resource nothing created.
///
/// The rows differ along WHO refuses and over what: an application naming an app block nothing
/// created, an entitlement naming a stack nothing created, and a user/stack binding naming a
/// user the pool does not hold — which that service reports as a per-item error of a BATCH
/// rather than as a refusal of the call, so a success carrying one is a binding nothing
/// recorded.
#[tokio::test]
async fn a_declaration_the_owning_service_refuses_fails_the_resource() {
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

    for (case, stack_name, template) in rows {
        let router = build_router();
        let body = create_and_settle(&router, case, stack_name, &template).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the failed create to roll back, got {body}"
        );

        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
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
