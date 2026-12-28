// SPDX-License-Identifier: CC0-1.0

//! The `AWS::Translate::*` resource types a template may DECLARE: every operation that submits
//! a template admits a body declaring one of them.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted — the
//! `Template format error: Unrecognized resource types: [<types>]` refusal is reserved for a
//! type that is no registered resource type at all, and must never be the answer for a type
//! that is one.** This is the half of the rule this crate owns on its own: whether the template
//! is admitted, which is what a client sees before any resource is attempted. What the stack
//! then DOES with each declaration — the call to Amazon Translate's own `CreateParallelData`
//! and `ImportTerminology`, and the resources that service holds afterwards — needs that
//! service mounted beside this one, so it lives in this crate's own provisioning suite
//! (`translate_resource_provisioning`).
//!
//! The rows span the WHOLE namespace the resource reference publishes rather than one type, and
//! they differ along what the rule generalises over: the content each type is built from (an
//! object in Amazon S3, a base64 file the declaration carries), both template spellings (JSON
//! and YAML), several declarations in one body, a declaration standing beside a resource of
//! another namespace, and which published return value an output reads.
//!
//! Source for the catalogue of type NAMES: the "AWS resource and property types reference" of
//! the CloudFormation User Guide, which publishes one page per type under its service's
//! namespace; the service's Smithy model enumerates no resource types at all.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// published type may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// Every type of this namespace the catalogue publishes, which is what the rows below are held
/// to covering.
const NAMESPACE_PREFIX: &str = "AWS::Translate::";

/// A base64 CSV terminology file, which is what `TerminologyData.File` carries.
const TERMINOLOGY_FILE: &str = "ZW4sZXMKY29uZmVyZW5jZSByb29tLHNhbGEgZGUgcmV1bmlvbmVzCg==";

/// One row: the type under test and a template body declaring it.
struct Row {
    case: &'static str,
    resource_type: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The PARALLEL DATA resource, built from an object in Amazon S3, with two of its
        // published return values read back.
        Row {
            case: "a parallel data resource, with Ref and Status read back",
            resource_type: "AWS::Translate::ParallelData",
            stack_name: "translate-parallel-data",
            template: r#"{"AWSTemplateFormatVersion": "2010-09-09",
                 "Resources": {"Pd": {
                   "Type": "AWS::Translate::ParallelData",
                   "Properties": {"Name": "estate-parallel-data",
                     "Description": "declared by a template",
                     "ParallelDataConfig": {
                       "S3Uri": "s3://a-bucket/parallel-data/input.csv",
                       "Format": "CSV"},
                     "Tags": [{"Key": "owner", "Value": "estate"}]}}},
                 "Outputs": {"Ref": {"Value": {"Ref": "Pd"}},
                   "Status": {"Value": {"Fn::GetAtt": ["Pd", "Status"]}}}}"#
                .to_string(),
        },
        // The custom TERMINOLOGY, built from the base64 file the declaration carries, in the
        // YAML spelling with its short-form intrinsic.
        Row {
            case: "a custom terminology carrying its own file, in YAML",
            resource_type: "AWS::Translate::Terminology",
            stack_name: "translate-terminology",
            template: format!(
                "\
Resources:
  Term:
    Type: AWS::Translate::Terminology
    Properties:
      Name: estate-terminology
      Description: declared by a template
      TerminologyData:
        File: {TERMINOLOGY_FILE}
        Format: CSV
Outputs:
  Format:
    Value: !GetAtt Term.Format
"
            ),
        },
        // A parallel data resource declared BESIDE a resource of another namespace: the
        // catalogue admits every type a body declares or none of them.
        Row {
            case: "a parallel data resource beside a resource of another namespace",
            resource_type: "AWS::Translate::ParallelData",
            stack_name: "translate-parallel-data-and-topic",
            template: r#"{"Resources": {
                   "Pd": {"Type": "AWS::Translate::ParallelData",
                     "Properties": {"Name": "estate-pd-2",
                       "ParallelDataConfig": {
                         "S3Uri": "s3://a-bucket/pd.tsv", "Format": "TSV"}}},
                   "Topic": {"Type": "AWS::SNS::Topic",
                     "Properties": {"TopicName": "translate-topic"}}}}"#
                .to_string(),
        },
        // BOTH types in one body, so several declarations of one namespace are admitted
        // together.
        Row {
            case: "a parallel data resource and a terminology in one body",
            resource_type: "AWS::Translate::Terminology",
            stack_name: "translate-estate",
            template: format!(
                r#"{{"Resources": {{
                   "Pd": {{"Type": "AWS::Translate::ParallelData",
                     "Properties": {{"Name": "estate-pd-3",
                       "ParallelDataConfig": {{
                         "S3Uri": "s3://a-bucket/pd.tmx", "Format": "TMX"}}}}}},
                   "Term": {{"Type": "AWS::Translate::Terminology",
                     "Properties": {{"Name": "estate-terminology-3",
                       "TerminologyData": {{"File": "{TERMINOLOGY_FILE}",
                         "Format": "CSV"}}}}}}}}}}"#
            ),
        },
    ]
}

/// RULE: every `AWS::Translate::*` type the resource reference publishes is in the catalogue a
/// submitted template is held to, so `CreateStack` admits a body declaring one and never
/// answers the template-format refusal for it.
#[tokio::test(flavor = "current_thread")]
async fn a_template_declaring_a_published_translate_type_is_admitted() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {:?}: expected {} to be recognised, got {body}",
            row.case,
            row.resource_type
        );
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from CreateStack, got {status} with body {body}",
            row.case
        );
        assert!(
            xml_text(&body, "StackId").is_some_and(|id| id.contains(row.stack_name)),
            "case {:?}: expected a StackId naming the stack, got {body}",
            row.case
        );
    }
}

/// The same body is admitted by every operation that SUBMITS a template for deployment, which
/// is what the catalogue is consulted by: a change set is a submitted template too.
#[tokio::test(flavor = "current_thread")]
async fn a_change_set_over_a_published_translate_type_is_admitted() {
    for row in rows() {
        let router = router();
        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", row.stack_name),
                member("ChangeSetName", "translate-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {:?}: expected {} to be recognised by CreateChangeSet, got {body}",
            row.case,
            row.resource_type
        );
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from CreateChangeSet, got {status} with body {body}",
            row.case
        );
    }
}

/// A type of this namespace that CloudFormation does NOT publish is what the template-format
/// refusal is reserved for: it names the type the body declared, and the stack is never
/// created.
///
/// The rows differ along the FORM of the unpublished spelling: a resource that does not exist,
/// a published type in the wrong case, and a published type re-spelled.
#[tokio::test(flavor = "current_thread")]
async fn a_template_declaring_an_unpublished_translate_type_is_refused() {
    for (case, spelled) in [
        ("a resource of the namespace that does not exist", "AWS::Translate::NotAThing"),
        ("a published type in the wrong case", "AWS::Translate::parallelData"),
        ("a published type re-spelled", "AWS::Translate::Terminologies"),
    ] {
        let router = router();
        let template = format!(
            r#"{{"Resources": {{"X": {{"Type": "{spelled}", "Properties": {{}}}}}}}}"#
        );
        let (status, body) = create_stack(&router, "translate-unpublished", &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from CreateStack, got {status} with body {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{spelled}]"),
            "case {case:?}: expected the template-format refusal naming {spelled}, got {message:?}"
        );
        assert!(
            !is_published(spelled) && !is_recognized(spelled),
            "case {case:?}: expected {spelled} to be outside the catalogue, got a published type"
        );
    }
}

/// The catalogue publishes exactly the `AWS::Translate::*` types the rows above cover, so a
/// type added to that namespace without a row here is caught rather than untested.
#[test]
fn every_published_translate_type_has_a_row() {
    let published: Vec<&&str> = AWS_RESOURCE_TYPES
        .iter()
        .filter(|resource_type| resource_type.starts_with(NAMESPACE_PREFIX))
        .collect();
    assert!(
        !published.is_empty(),
        "expected the catalogue to publish this namespace's types, got none"
    );
    for resource_type in &published {
        assert!(
            rows().iter().any(|row| row.resource_type == **resource_type),
            "case {resource_type:?}: expected a row declaring it, got none"
        );
        assert!(
            is_recognized(resource_type),
            "case {resource_type:?}: expected a published type to be recognised, got a refusal"
        );
    }
}
