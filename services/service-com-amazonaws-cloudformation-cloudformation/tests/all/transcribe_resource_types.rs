// SPDX-License-Identifier: CC0-1.0

//! The `AWS::Transcribe::*` resource types a template may DECLARE: every operation that submits
//! a template admits a body declaring one of them.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted — the `Template format
//! error: Unrecognized resource types: [<types>]` refusal is reserved for a type that is no
//! registered resource type at all, and must never be the answer for a type that is one.** This
//! is the half of the rule this crate owns on its own: whether the template is admitted, which
//! is what a client sees before any resource is attempted. What the stack then DOES with each
//! declaration — the call to Amazon Transcribe's own `CreateVocabulary`,
//! `CreateMedicalVocabulary`, `CreateVocabularyFilter` and `CreateCallAnalyticsCategory`, and
//! the resources that service holds afterwards — needs that service mounted beside this one, so
//! it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_transcribe_custom_inputs.rs`).
//!
//! The rows span the WHOLE namespace the resource reference publishes rather than one type, and
//! they differ along what the rule generalises over: the property each type names itself by, the
//! form its content takes (terms stated inline, words stated inline, a file in Amazon S3, a list
//! of rules), both template spellings (JSON and YAML), several declarations in one body, and a
//! declaration standing beside a resource of another namespace.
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
const NAMESPACE_PREFIX: &str = "AWS::Transcribe::";

/// One row: the type under test and a template body declaring it.
struct Row {
    case: &'static str,
    resource_type: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The custom VOCABULARY, whose terms are stated inline, with both published return
        // values read back.
        Row {
            case: "a custom vocabulary with inline phrases, with Ref and Arn read back",
            resource_type: "AWS::Transcribe::Vocabulary",
            stack_name: "transcribe-vocabulary",
            template: r#"{"AWSTemplateFormatVersion": "2010-09-09",
                 "Resources": {"Voc": {
                   "Type": "AWS::Transcribe::Vocabulary",
                   "Properties": {"VocabularyName": "estate-vocabulary",
                     "LanguageCode": "en-US",
                     "Phrases": ["Los-Angeles", "F.B.I."]}}},
                 "Outputs": {"Ref": {"Value": {"Ref": "Voc"}},
                   "Arn": {"Value": {"Fn::GetAtt": ["Voc", "Arn"]}},
                   "State": {"Value": {"Fn::GetAtt": ["Voc", "VocabularyState"]}}}}"#
                .to_string(),
        },
        // The vocabulary FILTER, in the YAML spelling, naming itself by its own property and
        // stating its content as WORDS.
        Row {
            case: "a vocabulary filter with inline words, in YAML",
            resource_type: "AWS::Transcribe::VocabularyFilter",
            stack_name: "transcribe-vocabulary-filter",
            template: "\
Resources:
  Filter:
    Type: AWS::Transcribe::VocabularyFilter
    Properties:
      VocabularyFilterName: estate-filter
      LanguageCode: en-US
      Words: [unpleasant, undesirable]
Outputs:
  Arn:
    Value: !GetAtt Filter.Arn
"
            .to_string(),
        },
        // The MEDICAL custom vocabulary, built from a file in Amazon S3, declared beside a
        // resource of another namespace: the catalogue admits every type a body declares or none
        // of them.
        Row {
            case: "a medical custom vocabulary beside a resource of another namespace",
            resource_type: "AWS::Transcribe::MedicalVocabulary",
            stack_name: "transcribe-medical-vocabulary",
            template: r#"{"Resources": {
                   "Medical": {"Type": "AWS::Transcribe::MedicalVocabulary",
                     "Properties": {"VocabularyName": "Cardiology-2026",
                       "LanguageCode": "en-US",
                       "VocabularyFileUri": "s3://a-bucket/cardiology.txt"}},
                   "Topic": {"Type": "AWS::SNS::Topic",
                     "Properties": {"TopicName": "transcribe-topic"}}}}"#
                .to_string(),
        },
        // The Call Analytics CATEGORY, whose content is a list of RULES, declared TWICE in one
        // body so several declarations of one namespace are admitted together.
        Row {
            case: "two Call Analytics categories in one body",
            resource_type: "AWS::Transcribe::CallAnalyticsCategory",
            stack_name: "transcribe-call-analytics-categories",
            template: r#"{"Resources": {
                   "Interruptions": {"Type": "AWS::Transcribe::CallAnalyticsCategory",
                     "Properties": {"CategoryName": "AgentInterruptions",
                       "Rules": [{"InterruptionFilter": {"ParticipantRole": "AGENT"}}]}},
                   "Sentiment": {"Type": "AWS::Transcribe::CallAnalyticsCategory",
                     "Properties": {"CategoryName": "NegativeCustomer",
                       "InputType": "POST_CALL",
                       "Rules": [{"SentimentFilter": {"Sentiments": ["NEGATIVE"]}}]}}}}"#
                .to_string(),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, resource_type: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected the published type {resource_type:?} to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring {resource_type:?}, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring one of these
/// types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_transcribe_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, row.resource_type, status, &body);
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
        assert_admitted(row.case, row.resource_type, status, &body);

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
        assert_admitted(row.case, row.resource_type, status, &body);
    }
}

/// The catalogue entries the rule rests on: every type the rows declare is published and
/// recognised, and the rows between them cover every Amazon Transcribe type the catalogue
/// carries — so no published type of the namespace is left outside the rule.
#[test]
fn the_catalogue_publishes_every_transcribe_type_the_rows_declare() {
    for row in rows() {
        let declared = row.resource_type;
        assert!(
            AWS_RESOURCE_TYPES.contains(&declared),
            "case {:?}: expected {declared:?} in the published catalogue, it is absent",
            row.case
        );
        assert!(
            is_published(declared) && is_recognized(declared),
            "case {:?}: expected {declared:?} to be a type a template may declare, it is not",
            row.case
        );
    }
    let catalogued: Vec<&&str> = AWS_RESOURCE_TYPES
        .iter()
        .filter(|entry| entry.starts_with(NAMESPACE_PREFIX))
        .collect();
    let declared_by_rows: Vec<&'static str> = rows().iter().map(|row| row.resource_type).collect();
    for entry in catalogued {
        assert!(
            declared_by_rows.contains(entry),
            "expected a row declaring {entry:?}, the rows declare {declared_by_rows:?}"
        );
    }
}

/// ...and the catalogue is a list of NAMES rather than a shape test, so a spelling of this
/// namespace it does not carry stays unrecognised however close it is to one it does — which is
/// what the `Unrecognized resource types` refusal is reserved for.
#[tokio::test]
async fn a_transcribe_spelling_the_catalogue_does_not_carry_is_refused() {
    // Each is a spelling the resource reference does NOT publish: a plural, the API's own
    // shorter word for a category, a dropped segment, and a resource name that is no type at
    // all.
    for misspelled in [
        "AWS::Transcribe::Vocabularies",
        "AWS::Transcribe::Category",
        "AWS::Transcribe::Filter",
        "AWS::Transcribe::NotAThing",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
        let router = router();
        let template = format!(
            r#"{{"Resources": {{"Unknown": {{"Type": "{misspelled}", "Properties": {{}}}}}}}}"#
        );
        let (status, body) = create_stack(&router, "unrecognized-transcribe", &template, &[]).await;
        assert_eq!(
            status, 400,
            "case {misspelled:?}: expected HTTP 400 for an unregistered type, got {status} with \
             body {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{misspelled}]"),
            "case {misspelled:?}: expected the refusal naming the submitted type, got {message:?}"
        );
    }
}
