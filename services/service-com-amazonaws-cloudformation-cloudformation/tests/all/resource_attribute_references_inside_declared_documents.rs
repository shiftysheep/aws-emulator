// SPDX-License-Identifier: CC0-1.0

//! A resource's ATTRIBUTE, referenced from another resource of the same template, deep inside a
//! structured property the owning service never sees as a template.
//!
//! RULE: CloudFormation resolves every intrinsic that reads a sibling resource's attribute —
//! `Fn::GetAtt` in either of its spellings and `${Logical.Attribute}` inside `Fn::Sub`, whatever
//! other intrinsic wraps it — wherever it stands in a resource's properties, including nested
//! inside a document the resource carries as a structured value, BEFORE calling the service that
//! owns the resource; so a template whose resources only reference each other that way creates
//! each resource with the resolved values, settles at `CREATE_COMPLETE`, and resolves its
//! `Outputs` from the created resources' own identifiers.
//!
//! The estate every row deploys is the first step of an S3-backed machine-learning pipeline — a
//! bucket, and a role another service assumes, whose inline policy is scoped to THAT bucket — so
//! the attribute each row reads is one resource's handle buried four levels down in another
//! resource's property: `Policies[] -> PolicyDocument -> Statement[] -> Resource[]`.
//!
//! What the rows span is the FORM of that reference, which is what the rule generalises over:
//! the short-form intrinsics a YAML template writes (`!GetAtt`, `!Sub`), the long-form ones a
//! JSON template writes, the dotted-string spelling of `Fn::GetAtt` beside its two-element list
//! spelling, `Fn::Sub` with and without an explicit variable map, and a reference wrapped in
//! another intrinsic (`Fn::Join`). Each row expresses the SAME two values; the one the recorded
//! deployment used is a single row of the table and nothing about the rule is keyed to it. The
//! rows vary the naming beside it — a bucket whose name CloudFormation generates and one the
//! template declares, a role named through a template `Parameter` and one CloudFormation names —
//! because the attribute's value is what the reference resolves to either way.
//!
//! Every row asserts the BACKED outcome, not only the stack's status: Amazon S3 really holds the
//! bucket, IAM really holds the role, and the document IAM holds for the role's inline policy
//! carries the bucket's resolved ARN rather than the logical id or an unexpanded `${…}`. That
//! last read is what this suite adds to the ones beside it: `substitution_resource_attributes.rs`
//! holds a dotted reference the template VALIDATION must refuse, and `resolved_properties.rs`
//! what a resolved property reads back as on the stack — this one follows the resolved value all
//! the way into the service that owns the resource carrying it.

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, member, reported_failures, router, settled_stack, xml_text, xml_unescape,
};
use crate::iam_identity_resources::xml_policy_document;
use crate::provisioned_resources::s3;
use crate::stack_lifecycle::{acknowledging_iam, iam, output_value, ACCOUNT_ID};

/// The logical ids every row declares its two resources under.
const BUCKET_LOGICAL_ID: &str = "DataBucket";
const ROLE_LOGICAL_ID: &str = "ExecRole";

/// The inline policy whose `Resource` entries are built from the bucket's `Arn` attribute, and
/// the sibling one whose entries are a literal — a role carries several, and only one of them
/// references anything.
const SCOPED_POLICY: &str = "s3-scoped-access";
const LITERAL_POLICY: &str = "logs-and-ecr";

/// The terminal `StackStatus` a template with nothing for AWS to refuse settles on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How one row spells the two references, and what it names.
struct Row {
    case: &'static str,
    /// Whether the template is written in YAML (where the short-form intrinsics live) or JSON.
    yaml: bool,
    /// The `BucketName` the template declares, or `None` for a bucket CloudFormation names.
    bucket_name: Option<&'static str>,
    /// The value passed for the `RoleName` parameter, or `None` for a role with no declared
    /// name (and so no parameter at all).
    role_name: Option<&'static str>,
    /// The text of the `Resource` list of the bucket-scoped statement, in the row's own
    /// template language.
    resource_list: &'static str,
    /// The text of the role's `Description`, in the row's own template language.
    description: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the short-form intrinsics a YAML template writes",
        yaml: true,
        bucket_name: None,
        role_name: Some("pipeline-exec-role"),
        resource_list: "[!GetAtt DataBucket.Arn, !Sub '${DataBucket.Arn}/*']",
        description: "!Sub 'scoped to ${DataBucket.Arn}'",
    },
    Row {
        case: "the long-form intrinsics a JSON template writes, Fn::GetAtt as a list",
        yaml: false,
        bucket_name: Some("pipeline-data-declared"),
        role_name: Some("pipeline-exec-role-json"),
        resource_list: r#"[
            {"Fn::GetAtt": ["DataBucket", "Arn"]},
            {"Fn::Sub": "${DataBucket.Arn}/*"}
        ]"#,
        description: r#"{"Fn::Sub": ["scoped to ${Held}", {"Held": {"Fn::GetAtt": ["DataBucket", "Arn"]}}]}"#,
    },
    Row {
        case: "the dotted-string spelling of Fn::GetAtt, wrapped in Fn::Join",
        yaml: true,
        bucket_name: None,
        role_name: None,
        resource_list: "\n                  - Fn::GetAtt: DataBucket.Arn\n                  \
                        - !Join ['', [!GetAtt DataBucket.Arn, '/*']]",
        description: "!Join ['', ['scoped to ', !GetAtt DataBucket.Arn]]",
    },
    Row {
        case: "every reference wrapped in another intrinsic, in JSON",
        yaml: false,
        bucket_name: Some("pipeline-data-joined"),
        role_name: None,
        resource_list: r#"[
            {"Fn::Join": ["", [{"Fn::GetAtt": ["DataBucket", "Arn"]}]]},
            {"Fn::Join": ["/", [{"Fn::Sub": "${DataBucket.Arn}"}, "*"]]}
        ]"#,
        description: r#"{"Fn::Join": ["", ["scoped to ", {"Fn::GetAtt": ["DataBucket", "Arn"]}]]}"#,
    },
];

/// The YAML skeleton every YAML row fills, with its three declarations left as placeholders.
const YAML_TEMPLATE: &str = r#"AWSTemplateFormatVersion: '2010-09-09'
{PARAMETERS}Resources:
  DataBucket:
    Type: AWS::S3::Bucket
{BUCKET_PROPERTIES}  ExecRole:
    Type: AWS::IAM::Role
    Properties:
{ROLE_NAME}      Description: {DESCRIPTION}
      AssumeRolePolicyDocument:
        Version: '2012-10-17'
        Statement:
          - Effect: Allow
            Principal:
              Service: sagemaker.amazonaws.com
            Action: sts:AssumeRole
      Policies:
        - PolicyName: s3-scoped-access
          PolicyDocument:
            Version: '2012-10-17'
            Statement:
              - Effect: Allow
                Action:
                  - s3:GetObject
                  - s3:PutObject
                  - s3:ListBucket
                Resource: {RESOURCE}
        - PolicyName: logs-and-ecr
          PolicyDocument:
            Version: '2012-10-17'
            Statement:
              - Effect: Allow
                Action:
                  - logs:CreateLogGroup
                  - logs:PutLogEvents
                  - ecr:GetAuthorizationToken
                Resource: '*'
Outputs:
  BucketName:
    Value: !Ref DataBucket
  RoleArn:
    Value: !GetAtt ExecRole.Arn
"#;

/// The JSON skeleton every JSON row fills — the same template, in the other language.
const JSON_TEMPLATE: &str = r#"{
  "AWSTemplateFormatVersion": "2010-09-09",
  {PARAMETERS}"Resources": {
    "DataBucket": {"Type": "AWS::S3::Bucket"{BUCKET_PROPERTIES}},
    "ExecRole": {
      "Type": "AWS::IAM::Role",
      "Properties": {
        {ROLE_NAME}"Description": {DESCRIPTION},
        "AssumeRolePolicyDocument": {
          "Version": "2012-10-17",
          "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "sagemaker.amazonaws.com"},
            "Action": "sts:AssumeRole"
          }]
        },
        "Policies": [
          {
            "PolicyName": "s3-scoped-access",
            "PolicyDocument": {
              "Version": "2012-10-17",
              "Statement": [{
                "Effect": "Allow",
                "Action": ["s3:GetObject", "s3:PutObject", "s3:ListBucket"],
                "Resource": {RESOURCE}
              }]
            }
          },
          {
            "PolicyName": "logs-and-ecr",
            "PolicyDocument": {
              "Version": "2012-10-17",
              "Statement": [{
                "Effect": "Allow",
                "Action": ["logs:CreateLogGroup", "logs:PutLogEvents",
                           "ecr:GetAuthorizationToken"],
                "Resource": "*"
              }]
            }
          }
        ]
      }
    }
  },
  "Outputs": {
    "BucketName": {"Value": {"Ref": "DataBucket"}},
    "RoleArn": {"Value": {"Fn::GetAtt": ["ExecRole", "Arn"]}}
  }
}
"#;

/// The template one row deploys.
fn template(row: &Row) -> String {
    let skeleton = if row.yaml {
        YAML_TEMPLATE
    } else {
        JSON_TEMPLATE
    };
    let parameters = match (row.yaml, row.role_name.is_some()) {
        (_, false) => String::new(),
        (true, true) => "Parameters:\n  RoleName:\n    Type: String\n".to_string(),
        (false, true) => "\"Parameters\": {\"RoleName\": {\"Type\": \"String\"}},\n  ".to_string(),
    };
    let bucket_properties = match (row.yaml, row.bucket_name) {
        (_, None) => String::new(),
        (true, Some(name)) => format!("    Properties:\n      BucketName: {name}\n"),
        (false, Some(name)) => format!(", \"Properties\": {{\"BucketName\": \"{name}\"}}"),
    };
    let role_name = match (row.yaml, row.role_name.is_some()) {
        (_, false) => String::new(),
        (true, true) => "      RoleName: !Ref RoleName\n".to_string(),
        (false, true) => "\"RoleName\": {\"Ref\": \"RoleName\"},\n        ".to_string(),
    };
    skeleton
        .replace("{PARAMETERS}", &parameters)
        .replace("{BUCKET_PROPERTIES}", &bucket_properties)
        .replace("{ROLE_NAME}", &role_name)
        .replace("{DESCRIPTION}", row.description)
        .replace("{RESOURCE}", row.resource_list)
}

/// The ARN of an Amazon S3 bucket: that type's "Return values" section publishes
/// `arn:aws:s3:::<bucket>` for its `Arn` attribute — an S3 bucket ARN carries neither a Region
/// nor an account id.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The physical resource id the stack reports for one logical id.
async fn physical_resource_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({logical_id}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_else(|| {
        panic!("case {case:?}: expected a physical resource id for {logical_id}, got {body}")
    })
}

#[tokio::test]
async fn a_sibling_resources_attribute_resolves_inside_a_declared_policy_document() {
    for row in ROWS {
        let Row {
            case,
            role_name,
            bucket_name,
            ..
        } = row;
        let router = router();
        let stack = "attribute-references-stack";

        let mut members = acknowledging_iam(&[]);
        if let Some(name) = role_name {
            members.push(member("Parameters.member.1.ParameterKey", "RoleName"));
            members.push(member("Parameters.member.1.ParameterValue", name));
        }
        members.push(member("StackName", stack));
        members.push(member("TemplateBody", &template(row)));
        let (code, body) = call(&router, "CreateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        // The stack settles CREATE_COMPLETE: a template whose only cross-resource references
        // are the ones under test has nothing for AWS to refuse.
        let described = settled_stack(case, &router, crate::harness::REGION, stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        if settled != CREATE_COMPLETE {
            let failures = reported_failures(&router, crate::harness::REGION, stack).await;
            panic!(
                "case {case:?}: expected the stack to settle {CREATE_COMPLETE}, got \
                 {settled:?}; the stack reported {failures:?}"
            );
        }

        // Both resources exist in the services that own them, under the ids the stack reports.
        let bucket = physical_resource_id(case, &router, stack, BUCKET_LOGICAL_ID).await;
        if let Some(declared) = bucket_name {
            assert_eq!(
                &bucket, declared,
                "case {case:?}: expected the declared BucketName as the physical id, got \
                 {bucket:?}"
            );
        }
        let (code, _, held) = s3(&router, "HEAD", &format!("/{bucket}"), b"").await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon S3 to hold {bucket:?}, got {code} {held}"
        );

        let role = physical_resource_id(case, &router, stack, ROLE_LOGICAL_ID).await;
        if let Some(declared) = role_name {
            assert_eq!(
                &role, declared,
                "case {case:?}: expected the parameter-supplied RoleName as the physical id, \
                 got {role:?}"
            );
        }
        let (code, held_role) = iam(&router, "GetRole", &[("RoleName", &role)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected IAM to hold {role:?}, got {code} {held_role}"
        );

        // The two outputs resolve from what was created: the bucket's name, and the role's own
        // ARN as IAM reports it.
        let reported_bucket = output_value(&described, "BucketName");
        assert_eq!(
            reported_bucket.as_deref(),
            Some(bucket.as_str()),
            "case {case:?}: expected BucketName to be the created bucket, got \
             {reported_bucket:?}"
        );
        let held_arn = xml_text(&held_role, "Arn").unwrap_or_default();
        assert_eq!(
            held_arn,
            format!("arn:aws:iam::{ACCOUNT_ID}:role/{role}"),
            "case {case:?}: expected the role ARN IAM publishes, got {held_arn:?}"
        );
        let reported_arn = output_value(&described, "RoleArn");
        assert_eq!(
            reported_arn.as_deref(),
            Some(held_arn.as_str()),
            "case {case:?}: expected RoleArn to be the role's own ARN, got {reported_arn:?}"
        );

        // And the reference really was resolved before the role was created: the document IAM
        // holds for the scoped policy names the bucket's ARN and its object prefix, with no
        // logical id and no unexpanded substitution left in it.
        let (code, body) = iam(
            &router,
            "GetRolePolicy",
            &[("RoleName", &role), ("PolicyName", SCOPED_POLICY)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetRolePolicy({role:?}, {SCOPED_POLICY:?}) to answer, got \
             {code} {body}"
        );
        let document = xml_policy_document(&body, "PolicyDocument").unwrap_or_else(|| {
            panic!("case {case:?}: expected the inline policy's document, got {body}")
        });
        let arn = bucket_arn(&bucket);
        let objects = format!("{arn}/*");
        for expected in [&arn, &objects] {
            assert!(
                document.contains(expected.as_str()),
                "case {case:?}: expected {expected:?} in the policy IAM holds, got {document:?}"
            );
        }
        for unresolved in [BUCKET_LOGICAL_ID, "${", "Fn::"] {
            assert!(
                !document.contains(unresolved),
                "case {case:?}: expected no {unresolved:?} left in the policy IAM holds, got \
                 {document:?}"
            );
        }

        // The sibling policy that references nothing is held too, so the role carries every
        // document the template declared rather than only the resolved one.
        let (code, body) = iam(
            &router,
            "GetRolePolicy",
            &[("RoleName", &role), ("PolicyName", LITERAL_POLICY)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetRolePolicy({role:?}, {LITERAL_POLICY:?}) to answer, got \
             {code} {body}"
        );

        // A reference nested in a plain scalar property resolves by the same rule.
        let described_role = xml_text(&held_role, "Description")
            .map(|text| xml_unescape(&text))
            .unwrap_or_default();
        assert_eq!(
            described_role,
            format!("scoped to {arn}"),
            "case {case:?}: expected the role's Description to carry the resolved ARN, got \
             {described_role:?}"
        );
    }
}
