// SPDX-License-Identifier: CC0-1.0

//! `AWS::Bedrock::RetrievalInstruction` is a resource type a template may DECLARE: every
//! operation that submits a template admits a body declaring one, and the catalogue entries
//! behind that say what a resource of the type is identified by, what it reports and which of
//! its properties a change can only be served by replacing it.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused `Template format
//! error: Unrecognized resource types: [<types>]`, and that refusal must never be the answer for
//! a type AWS publishes.
//!
//! What a stack then DOES with the declaration — the calls to Amazon Bedrock Agent's own
//! `CreateRetrievalInstruction`, `UpdateRetrievalInstruction` and `DeleteRetrievalInstruction`,
//! the instruction that service holds afterwards, the replacement a rename asks for and the
//! rollback an empty instruction content leaves — needs that service mounted beside this one, so
//! it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_bedrock_retrieval_instructions.rs`). This
//! suite asserts admission and the catalogue, which is what a client sees before any resource is
//! attempted.
//!
//! The rows differ along what the rule generalises over: whether the declaration names the
//! instruction, which fields of the instruction content it carries, whether it carries a
//! description, a customer-managed key or the type's own `Tags`, the template spelling (JSON and
//! YAML), how many resources one body declares, and whether a declaration stands beside a
//! resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    composite_identity_properties, identity_is_service_assigned, name_is_create_only,
    published_attribute_names, replacement_properties, BEDROCK_RETRIEVAL_INSTRUCTION,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// A customer-managed key a declaration may state, of the form the modelled `KmsKeyArn` requires
/// (`^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$`).
const KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// One row: a template body declaring the type, and the stack name it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // A named instruction carrying every field the modelled `RetrievalInstructionContent`
        // declares, its id read back through `Ref`.
        Row {
            case: "a named instruction with every content field",
            stack_name: "bedrock-retrieval-instruction-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Guide": {{"Type": "{BEDROCK_RETRIEVAL_INSTRUCTION}",
                       "Properties": {{"Name": "cfn-guide-admitted",
                         "Description": "The instruction this stack deploys.",
                         "Instruction": {{
                           "RetrievalGuidance": "Break the question into claims.",
                           "Persona": "A support assistant.",
                           "AnswerFormat": "Short paragraphs, each citing its source.",
                           "AnswerPolicy": "Answer only from the retrieved passages."}}}}}}}},
                     "Outputs": {{"GuideRef": {{"Value": {{"Ref": "Guide"}}}}}}}}"#
            ),
        },
        // The name left to CloudFormation, ONE content field, a customer-managed key, and the
        // ARN read back through `Fn::GetAtt`.
        Row {
            case: "an unnamed instruction over a customer-managed key, one content field",
            stack_name: "bedrock-retrieval-instruction-generated-name",
            template: format!(
                r#"{{"Resources": {{"Guide": {{"Type": "{BEDROCK_RETRIEVAL_INSTRUCTION}",
                     "Properties": {{"CustomerEncryptionKeyArn": "{KEY_ARN}",
                       "Instruction": {{"Persona": "A terse analyst."}}}}}}}},
                     "Outputs": {{"GuideArn": {{
                       "Value": {{"Fn::GetAtt": ["Guide", "RetrievalInstructionArn"]}}}}}}}}"#
            ),
        },
        // The type's own `Tags`, in the YAML spelling, beside a resource of another type.
        Row {
            case: "a tagged instruction beside another type, YAML spelling",
            stack_name: "bedrock-retrieval-instruction-yaml",
            template: format!(
                "\
Resources:
  Guide:
    Type: {BEDROCK_RETRIEVAL_INSTRUCTION}
    Properties:
      Name: cfn-guide-yaml
      Instruction:
        AnswerPolicy: Say so when the passages do not answer.
      Tags:
        team: platform
  Topic:
    Type: AWS::SNS::Topic
    Properties:
      TopicName: bedrock-retrieval-instruction-topic
Outputs:
  GuideId:
    Value: !GetAtt Guide.RetrievalInstructionId
"
            ),
        },
        // TWO instructions in one body: the catalogue admits every type a body declares or none
        // of them, however many times it declares one.
        Row {
            case: "two instructions in one body",
            stack_name: "bedrock-retrieval-instruction-pair",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{BEDROCK_RETRIEVAL_INSTRUCTION}",
                       "Properties": {{"Name": "cfn-guide-first",
                         "Instruction": {{"RetrievalGuidance": "Prefer the newest passage."}}}}}},
                     "Second": {{"Type": "{BEDROCK_RETRIEVAL_INSTRUCTION}",
                       "Properties": {{"Name": "cfn-guide-second",
                         "Instruction": {{"AnswerFormat": "One sentence."}}}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring the type, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_retrieval_instruction() {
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

/// The catalogue entries the rule rests on: the type is published and recognised, its identity
/// is the owning service's, it reports the return values its own section publishes, and the two
/// properties no call of that service can change on an instruction that exists are the ones a
/// change replaces it for.
///
/// The expected values are the type's own published set, read off Amazon Bedrock Agent's model:
/// `CreateRetrievalInstruction` answers the `retrievalInstructionId` it minted and the
/// `retrieval-instruction/<id>` ARN around it, and `UpdateRetrievalInstruction` takes the
/// instruction's id with its content and description and nothing else — so the name and the
/// customer-managed key are create-only.
#[test]
fn the_catalogue_publishes_the_retrieval_instruction_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&BEDROCK_RETRIEVAL_INSTRUCTION),
        "expected the type in the published catalogue, it is absent"
    );
    assert!(
        is_published(BEDROCK_RETRIEVAL_INSTRUCTION) && is_recognized(BEDROCK_RETRIEVAL_INSTRUCTION),
        "expected a type a template may declare, it is not"
    );
    // The identity is the owning service's: it mints the ten-character id and the ARN around it,
    // neither of which a name CloudFormation decides can be.
    assert!(
        identity_is_service_assigned(BEDROCK_RETRIEVAL_INSTRUCTION),
        "expected the identity to be the owning service's, it is not"
    );
    assert_eq!(
        published_attribute_names(BEDROCK_RETRIEVAL_INSTRUCTION),
        ["RetrievalInstructionArn", "RetrievalInstructionId"],
        "expected the type's published attributes, got {:?}",
        published_attribute_names(BEDROCK_RETRIEVAL_INSTRUCTION)
    );
    // A single value identifies one instruction, so the type has no composite identity.
    assert!(
        composite_identity_properties(BEDROCK_RETRIEVAL_INSTRUCTION).is_empty(),
        "expected no composite identity, got {:?}",
        composite_identity_properties(BEDROCK_RETRIEVAL_INSTRUCTION)
    );
    // `UpdateRetrievalInstruction` takes no name at all, so a rename asks for a different
    // instruction...
    assert!(
        name_is_create_only(BEDROCK_RETRIEVAL_INSTRUCTION),
        "expected a rename to replace the instruction, it is reported as applied in place"
    );
    // ...and the key the content is encrypted at rest with is the other property no update
    // carries.
    assert_eq!(
        replacement_properties(BEDROCK_RETRIEVAL_INSTRUCTION),
        ["CustomerEncryptionKeyArn"],
        "expected the type's create-only properties, got {:?}",
        replacement_properties(BEDROCK_RETRIEVAL_INSTRUCTION)
    );

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Bedrock::RetrievalInstructions",
        "AWS::Bedrock::RetrievalInstructionVersion",
        "AWS::BedrockAgent::RetrievalInstruction",
        "AWS::Bedrock::retrievalinstruction",
    ] {
        assert!(
            !is_recognized(misspelled),
            "case {misspelled:?}: expected the name to stay unrecognised, it is recognised"
        );
    }
}
