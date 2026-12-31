// SPDX-License-Identifier: CC0-1.0

//! The seven `AWS::AppStream::*` APPLICATION-and-IDENTITY types are resource types a template
//! may DECLARE: every operation that submits a template admits a body declaring one, and the
//! catalogue entries behind that say so.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted** — the half
//! of the rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`,
//! which pins the other direction: a type CloudFormation does NOT know is refused `Template
//! format error: Unrecognized resource types: [<types>]`, and that refusal must never be the
//! answer for a type AWS publishes.
//!
//! What the stack then DOES with the declaration — the call to Amazon AppStream 2.0's own
//! `CreateAppBlock`, `CreateApplication`, `CreateDirectoryConfig`, `CreateEntitlement`,
//! `CreateUser`, `AssociateApplicationToEntitlement` and `BatchAssociateUserStack`, the
//! resource's removal with the stack and the refusals that service answers — needs that service
//! mounted beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_appstream_applications.rs`). This suite
//! asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the seven types the body
//! declares and how many of them one body carries, the declared properties (an app block's
//! scripts and packaging, an application's launch details, a Directory Config object's
//! organizational units, an entitlement's attributes, a pool identity's names), the template
//! spelling (JSON and YAML), and whether the declaration stands beside a resource of another
//! type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    composite_identity, composite_identity_properties, published_attribute_names,
    replacement_properties, COMPOSITE_IDENTITY_SEPARATOR,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The seven types, spelled as a template declares them — the names this suite is about.
const APP_BLOCK: &str = "AWS::AppStream::AppBlock";
const APPLICATION: &str = "AWS::AppStream::Application";
const APPLICATION_ENTITLEMENT_ASSOCIATION: &str =
    "AWS::AppStream::ApplicationEntitlementAssociation";
const DIRECTORY_CONFIG: &str = "AWS::AppStream::DirectoryConfig";
const ENTITLEMENT: &str = "AWS::AppStream::Entitlement";
const USER: &str = "AWS::AppStream::User";
const STACK_USER_ASSOCIATION: &str = "AWS::AppStream::StackUserAssociation";

/// Every one of them, for the catalogue assertions below.
const EVERY_TYPE: &[&str] = &[
    APP_BLOCK,
    APPLICATION,
    APPLICATION_ENTITLEMENT_ASSOCIATION,
    DIRECTORY_CONFIG,
    ENTITLEMENT,
    STACK_USER_ASSOCIATION,
    USER,
];

/// One row: a template body declaring one or more of the seven types, and the name of the stack
/// it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // An app block and the application bound to it, in one body, with the app block's ARN
        // read back through `Outputs`.
        Row {
            case: "an app block and the application bound to it, JSON spelling",
            stack_name: "appstream-app-block-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Block": {{"Type": "{APP_BLOCK}",
                         "Properties": {{"Name": "demo-block", "PackagingType": "CUSTOM",
                           "SourceS3Location": {{"S3Bucket": "packages",
                             "S3Key": "disks/demo.vhdx"}},
                           "SetupScriptDetails": {{
                             "ScriptS3Location": {{"S3Bucket": "packages",
                               "S3Key": "scripts/setup.ps1"}},
                             "ExecutablePath": "setup.ps1", "TimeoutInSeconds": 60}},
                           "Tags": [{{"Key": "team", "Value": "platform"}}]}}}},
                       "App": {{"Type": "{APPLICATION}",
                         "Properties": {{"Name": "demo-app",
                           "AppBlockArn": {{"Fn::GetAtt": ["Block", "Arn"]}},
                           "IconS3Location": {{"S3Bucket": "packages",
                             "S3Key": "icons/demo.png"}},
                           "LaunchPath": "demo.exe",
                           "Platforms": ["WINDOWS_SERVER_2019"],
                           "InstanceFamilies": ["GENERAL_PURPOSE"]}}}}}},
                     "Outputs": {{"BlockArn": {{"Value": {{"Fn::GetAtt": ["Block", "Arn"]}}}},
                       "AppRef": {{"Value": {{"Ref": "App"}}}}}}}}"#
            ),
        },
        // A Directory Config object alone: the one type of the family addressed by a directory
        // name rather than by anything CloudFormation generates.
        Row {
            case: "a Directory Config object with two organizational units",
            stack_name: "appstream-directory-admitted",
            template: format!(
                r#"{{"Resources": {{"Directory": {{"Type": "{DIRECTORY_CONFIG}",
                     "Properties": {{"DirectoryName": "corp.example.com",
                       "OrganizationalUnitDistinguishedNames": [
                         "OU=Streaming,DC=corp,DC=example,DC=com",
                         "OU=Builders,DC=corp,DC=example,DC=com"],
                       "ServiceAccountCredentials": {{"AccountName": "corp\\appstream",
                         "AccountPassword": "a-service-account-password"}}}}}}}}}}"#
            ),
        },
        // The entitlement and the binding that entitles one application through it, in the YAML
        // spelling with short-form intrinsics.
        Row {
            case: "an entitlement and an entitled application, YAML spelling",
            stack_name: "appstream-entitlement-yaml-admitted",
            template: format!(
                "\
Resources:
  Stack:
    Type: AWS::AppStream::Stack
    Properties:
      Name: demo-stack
  Entitlement:
    Type: {ENTITLEMENT}
    Properties:
      Name: demo-entitlement
      StackName: !Ref Stack
      AppVisibility: ASSOCIATED
      Attributes:
        - Name: department
          Value: eng
  EntitledApp:
    Type: {APPLICATION_ENTITLEMENT_ASSOCIATION}
    Properties:
      StackName: !Ref Stack
      EntitlementName: demo-entitlement
      ApplicationIdentifier: demo-app
Outputs:
  EntitlementRef:
    Value: !Ref Entitlement
"
            ),
        },
        // The pool identity and the binding that entitles it to a stack, beside a resource of
        // another type: the catalogue admits every type a body declares or none of them.
        Row {
            case: "a user and a user/stack binding beside a resource of another type",
            stack_name: "appstream-user-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Stack": {{"Type": "AWS::AppStream::Stack",
                       "Properties": {{"Name": "demo-stack"}}}},
                     "User": {{"Type": "{USER}",
                       "Properties": {{"UserName": "ada@example.com",
                         "AuthenticationType": "USERPOOL", "FirstName": "Ada",
                         "LastName": "Lovelace", "MessageAction": "SUPPRESS"}}}},
                     "UserOnStack": {{"Type": "{STACK_USER_ASSOCIATION}",
                       "Properties": {{"StackName": {{"Ref": "Stack"}},
                         "UserName": "ada@example.com",
                         "AuthenticationType": "USERPOOL",
                         "SendEmailNotification": false}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "appstream-topic"}}}}}}}}"#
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
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring any of the
/// seven types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_appstream_application_types() {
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

/// The catalogue entries the rule rests on: all seven types are published and recognised, and a
/// near-miss spelling of any of them still is not.
#[test]
fn the_catalogue_publishes_the_appstream_application_types() {
    for resource_type in EVERY_TYPE {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
    }

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::AppStream::AppBlocks",
        "AWS::AppStream::Applications",
        "AWS::AppStream::DirectoryConfigs",
        "AWS::AppStream::Entitlements",
        "AWS::AppStream::Users",
        "AWS::AppStream::UserStackAssociation",
        "AWS::Appstream::AppBlock",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}

/// What identifies a resource of each type, and what each publishes as a read-only value.
///
/// An APP BLOCK and an APPLICATION are addressed by the ARN that service builds around their
/// name — "Ref returns the ARN" — so neither has a composite identity, and each publishes that
/// ARN beside the instant it was created. The other five declare no identifier of their own, so
/// what identifies one is what its declaration states: of those, the entitlement publishes the
/// two instants of its clock and the user the ARN Amazon AppStream 2.0 built for the pool
/// identity, which that service's own read of the user answers.
#[test]
fn each_type_is_identified_by_what_its_declaration_states() {
    // The rows differ along how many values identify the resource, and along the type's
    // published return values.
    let rows: &[(&str, &[&str], &[&str])] = &[
        (APP_BLOCK, &[], &["Arn", "CreatedTime"]),
        (APPLICATION, &[], &["Arn", "CreatedTime"]),
        (DIRECTORY_CONFIG, &["DirectoryName"], &[]),
        (
            ENTITLEMENT,
            &["StackName", "Name"],
            &["CreatedTime", "LastModifiedTime"],
        ),
        (USER, &["UserName", "AuthenticationType"], &["Arn"]),
        (
            APPLICATION_ENTITLEMENT_ASSOCIATION,
            &["StackName", "EntitlementName", "ApplicationIdentifier"],
            &[],
        ),
        (
            STACK_USER_ASSOCIATION,
            &["StackName", "UserName", "AuthenticationType"],
            &[],
        ),
    ];
    for (resource_type, identity, published) in rows {
        assert_eq!(
            composite_identity_properties(resource_type),
            *identity,
            "case {resource_type:?}: expected the identity {identity:?}, got {:?}",
            composite_identity_properties(resource_type)
        );
        assert_eq!(
            published_attribute_names(resource_type),
            *published,
            "case {resource_type:?}: expected the published return values {published:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        // Every part of a composite identity is create-only: re-pointing one names a DIFFERENT
        // resource, so the declaration that states it asks for a replacement.
        let replacing = replacement_properties(resource_type);
        for property in *identity {
            assert!(
                replacing.contains(property)
                    || composite_identity_properties(resource_type).contains(property),
                "case {resource_type:?}: expected {property:?} to be create-only, the \
                 replacement list is {replacing:?}"
            );
        }
    }

    // And the identity a declaration states is the joined value a `Ref` returns: the rows differ
    // along the number of parts and along a part a declaration leaves out, which identifies no
    // resource at all.
    let identity_rows: &[(&str, &str, serde_json::Value, Option<String>)] = &[
        (
            "the directory a Directory Config object is",
            DIRECTORY_CONFIG,
            serde_json::json!({"DirectoryName": "corp.example.com"}),
            Some("corp.example.com".to_string()),
        ),
        (
            "the pair an entitlement is keyed by",
            ENTITLEMENT,
            serde_json::json!({"StackName": "s1", "Name": "e1"}),
            Some(format!("s1{COMPOSITE_IDENTITY_SEPARATOR}e1")),
        ),
        (
            "the triple a user/stack binding is",
            STACK_USER_ASSOCIATION,
            serde_json::json!({
                "AuthenticationType": "USERPOOL",
                "StackName": "s1",
                "UserName": "ada@example.com",
            }),
            Some(format!(
                "s1{COMPOSITE_IDENTITY_SEPARATOR}ada@example.com\
                 {COMPOSITE_IDENTITY_SEPARATOR}USERPOOL"
            )),
        ),
        (
            "an entitlement naming only its stack",
            ENTITLEMENT,
            serde_json::json!({"StackName": "s1"}),
            None,
        ),
        (
            "a user/stack binding naming no authentication type",
            STACK_USER_ASSOCIATION,
            serde_json::json!({"StackName": "s1", "UserName": "ada@example.com"}),
            None,
        ),
    ];
    for (case, resource_type, properties, expected) in identity_rows {
        let identity = composite_identity(resource_type, properties);
        assert_eq!(
            identity.as_deref(),
            expected.as_deref(),
            "case {case:?}: expected {expected:?}, got {identity:?}"
        );
    }
}

/// And the refusal stays RESERVED for a type CloudFormation does not know: a body declaring a
/// name in that namespace which is no resource type is still refused, naming exactly the types
/// it did not recognise.
#[tokio::test]
async fn a_name_in_the_namespace_that_is_no_type_is_still_refused() {
    let router = router();
    // The rows differ along how many unrecognised names one body carries and whether a
    // recognised type stands beside them.
    let rows: &[(&str, &str, String, &str)] = &[
        (
            "one name in the namespace that is no resource type",
            "appstream-app-block-not-a-type",
            r#"{"Resources": {"Thing": {"Type": "AWS::AppStream::AppBlocks",
                     "Properties": {"Name": "x"}}}}"#
                .to_string(),
            "AWS::AppStream::AppBlocks",
        ),
        (
            "an unrecognised name beside a recognised one",
            "appstream-user-mixed-unrecognised",
            format!(
                r#"{{"Resources": {{
                     "User": {{"Type": "{USER}",
                       "Properties": {{"UserName": "ada@example.com",
                         "AuthenticationType": "USERPOOL"}}}},
                     "Thing": {{"Type": "AWS::AppStream::Users",
                       "Properties": {{"UserName": "x"}}}}}}}}"#
            ),
            "AWS::AppStream::Users",
        ),
    ];
    for (case, stack_name, template, expected) in rows {
        let (status, body) = create_stack(&router, stack_name, template, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the unrecognised type to be refused, got {status} with \
             body {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{expected}]"),
            "case {case:?}: expected the refusal to name exactly the unrecognised type"
        );
    }
}
