// SPDX-License-Identifier: CC0-1.0

//! An `Fn::GetAtt` reading one of the DEFINITION properties of an
//! `AWS::StepFunctions::StateMachine`, end to end over the awsQuery wire with AWS Step Functions
//! mounted beside CloudFormation on one engine.
//!
//! RULE: `Fn::GetAtt` "returns the value of an attribute from a resource in the template", and the
//! attributes a resource answers are the READ-ONLY properties of its type's schema. A property
//! that schema HAS but does not mark read-only — one it lists under `writeOnlyProperties`, an
//! input a create or an update carries and no read of the resource answers — is therefore no
//! attribute of the type, and CloudFormation cannot carry a deployment that reads one through:
//! it fails the read with `Requested attribute <name> must be a readonly property in schema for
//! <type>` and rolls the stack back. That sentence names the same two values as the sentence for
//! a name the schema does not carry at all (`Requested attribute <name> does not exist in schema
//! for <type>`) and differs in the clause between them, because the schema HAS this property: what
//! it is not is readable.
//!
//! Why it matters: a client debugging a template reads the failure reason to tell "I misspelled the
//! attribute" from "this property is an input and can never be read", and a deployment gate that
//! matches the reason to catch a write-only read never fires on the other sentence.
//!
//! The rows span what the rule generalises over: WHICH of the type's write-only properties is read
//! (the workflow document, the Amazon S3 object a definition is fetched from, and the substitutions
//! applied to it), the FORM the declaration states its workflow in (`DefinitionString` text and a
//! `Definition` document), the SPELLING of the read (`Fn::GetAtt` in both its forms and the
//! `${Logical.Attribute}` of an `Fn::Sub`, "which is an `Fn::GetAtt` by another spelling") — and,
//! as the controls, the two attributes the type DOES publish, each read back through Step
//! Functions' own API, and a name the schema does not carry at all, which is reported in the other
//! sentence.
//!
//! The write-only set under test is the one `state::template::write_only_properties` records from
//! that type's schema: `Definition`, `DefinitionS3Location` and `DefinitionSubstitutions` all
//! travel to `CreateStateMachine` and are answered by no attribute, while `DescribeStateMachine`
//! reports the definition as the TEXT the machine holds, with the substitutions already applied.

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{create_stack, output_value, router, settled_stack, xml_text, REGION};
use crate::step_functions_state_machine_replacement::sfn_json;

/// The logical id every template below declares its state machine under.
const LOGICAL_ID: &str = "Workflow";

/// The type whose definition properties the rows are about.
const MACHINE_TYPE: &str = "AWS::StepFunctions::StateMachine";

/// The role every declared machine runs its executions as, which the type requires.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// The workflow the rows declaring `DefinitionString` carry.
const DEFINITION_TEXT: &str = r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// The substitution key the rows declaring a `Definition` document fill in, and its value.
const SUBSTITUTION_KEY: &str = "Flavour";
const SUBSTITUTION_VALUE: &str = "vanilla";

/// How CloudFormation reports a read of a property the schema HAS but does not mark read-only,
/// and how it reports one of a name the schema does not carry at all. Written out here rather than
/// read off the emulator's own formatters, so the assertions pin both wordings.
fn not_readable_attribute(attribute: &str) -> String {
    format!("Requested attribute {attribute} must be a readonly property in schema for {MACHINE_TYPE}")
}
fn unsupported_attribute(attribute: &str) -> String {
    format!("Requested attribute {attribute} does not exist in schema for {MACHINE_TYPE}")
}

/// The form a row's declaration states its workflow in.
#[derive(Clone, Copy)]
enum Workflow {
    /// `DefinitionString`: the workflow as the text the type's own readable property carries.
    Text,
    /// `Definition` plus `DefinitionSubstitutions`: the workflow as a template document, with the
    /// substitutions the deployment fills in before the machine is created.
    Document,
}

/// What one row's output must do.
enum Expect {
    /// The read names a property the schema has and does not mark read-only, so the deployment
    /// fails with that sentence about this attribute.
    NotReadable(&'static str),
    /// The read names no property of the schema at all, so the deployment fails with the schema
    /// sentence about it.
    NotInTheSchema(&'static str),
    /// The read resolves, and the output carries the value Step Functions reports under this
    /// member of `DescribeStateMachine`.
    Resolves(&'static str),
}

/// One row: the form the workflow is declared in, the output's own value, and what the deployment
/// owes it.
struct Row {
    case: &'static str,
    stack: &'static str,
    workflow: Workflow,
    output: fn() -> Value,
    expect: Expect,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect.
            case: "the workflow document, read in the two-argument form",
            stack: "sfn-getatt-definition",
            workflow: Workflow::Text,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Definition"]}}}),
            expect: Expect::NotReadable("Definition"),
        },
        Row {
            case: "the workflow document the declaration really states, in the dotted form",
            stack: "sfn-getatt-declared-definition",
            workflow: Workflow::Document,
            output: || {
                json!({"Read": {"Value": {"Fn::GetAtt": format!("{LOGICAL_ID}.Definition")}}})
            },
            expect: Expect::NotReadable("Definition"),
        },
        Row {
            case: "the substitutions the declaration states, read through an Fn::Sub",
            stack: "sfn-getatt-substitutions",
            workflow: Workflow::Document,
            output: || {
                json!({"Read": {"Value": {
                    "Fn::Sub": format!("filled ${{{LOGICAL_ID}.DefinitionSubstitutions}}"),
                }}})
            },
            expect: Expect::NotReadable("DefinitionSubstitutions"),
        },
        Row {
            case: "the object a definition may be fetched from, which this declaration does not \
                   state",
            stack: "sfn-getatt-s3-location",
            workflow: Workflow::Text,
            output: || {
                json!({"Read": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "DefinitionS3Location"]}}})
            },
            expect: Expect::NotReadable("DefinitionS3Location"),
        },
        Row {
            case: "a name the schema does not carry at all",
            stack: "sfn-getatt-unknown-name",
            workflow: Workflow::Text,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "NoSuchAttr"]}}}),
            expect: Expect::NotInTheSchema("NoSuchAttr"),
        },
        Row {
            case: "the ARN Step Functions minted, which the type publishes",
            stack: "sfn-getatt-arn",
            workflow: Workflow::Text,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Arn"]}}}),
            expect: Expect::Resolves("stateMachineArn"),
        },
        Row {
            case: "the name it was created under, which the type publishes too",
            stack: "sfn-getatt-name",
            workflow: Workflow::Document,
            output: || json!({"Read": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Name"]}}}),
            expect: Expect::Resolves("name"),
        },
    ]
}

/// The property document one row's state machine declares.
fn properties(row: &Row) -> Value {
    match row.workflow {
        Workflow::Text => json!({ "DefinitionString": DEFINITION_TEXT, "RoleArn": ROLE_ARN }),
        Workflow::Document => json!({
            "Definition": {
                "StartAt": "Done",
                "States": {
                    "Done": {
                        "Type": "Pass",
                        "Result": { "flavour": format!("${{{SUBSTITUTION_KEY}}}") },
                        "End": true,
                    },
                },
            },
            "DefinitionSubstitutions": { SUBSTITUTION_KEY: SUBSTITUTION_VALUE },
            "RoleArn": ROLE_ARN,
        }),
    }
}

/// The template one row deploys: one state machine and the row's output.
fn template(row: &Row) -> String {
    json!({
        "Resources": { LOGICAL_ID: { "Type": MACHINE_TYPE, "Properties": properties(row) } },
        "Outputs": (row.output)(),
    })
    .to_string()
}

/// What `DescribeStateMachine` answers for `arn`, or `None` where Step Functions holds no such
/// state machine.
async fn described_machine(router: &MultiServiceRouter, arn: &str) -> Option<Value> {
    let (status, document) = sfn_json(
        router,
        "DescribeStateMachine",
        &json!({ "stateMachineArn": arn }),
    )
    .await;
    (status == 200).then_some(document)
}

#[tokio::test]
async fn a_read_of_a_definition_property_can_never_resolve() {
    for row in rows() {
        let case = row.case;
        // One router per row, so what a row leaves in Step Functions cannot reach the next.
        let router = router();
        let (code, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the template is one CloudFormation \
             deploys — got {code} {created}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
        match row.expect {
            Expect::NotReadable(attribute) | Expect::NotInTheSchema(attribute) => {
                assert_eq!(
                    settled,
                    status::ROLLBACK_COMPLETE,
                    "case {case:?}: expected the stack to roll back on the unresolvable read, \
                     got {settled:?} ({reason:?})"
                );
                let expected = match row.expect {
                    Expect::NotReadable(_) => not_readable_attribute(attribute),
                    _ => unsupported_attribute(attribute),
                };
                let reported =
                    crate::harness::stack_event_reasons(&router, REGION, row.stack).await;
                assert!(
                    reported.iter().any(|carried| carried.contains(&expected)),
                    "case {case:?}: expected an event carrying {expected:?}, got {reported:?}"
                );
                // The deployment published no output at all: the read it could not resolve is
                // the one the stack would have reported.
                assert_eq!(
                    output_value(&described, "Read"),
                    None,
                    "case {case:?}: expected no published output, got {described}"
                );
            }
            Expect::Resolves(member) => {
                assert_eq!(
                    settled,
                    status::CREATE_COMPLETE,
                    "case {case:?}: expected the stack to complete, got {settled:?} ({reason:?})"
                );
                let published = output_value(&described, "Read").unwrap_or_default();
                assert!(
                    !published.is_empty(),
                    "case {case:?}: expected the read to publish a value, got {described}"
                );
                // The published value is the one the OWNING service reports for the machine the
                // stack created, read back through that service's own API.
                let arn = match member {
                    "stateMachineArn" => published.clone(),
                    _ => output_arn(&router, case, row.stack).await,
                };
                let machine = described_machine(&router, &arn)
                    .await
                    .unwrap_or_else(|| panic!("case {case:?}: expected Step Functions to hold \
                                               the state machine {arn:?}"));
                assert_eq!(
                    machine.get(member).and_then(Value::as_str),
                    Some(published.as_str()),
                    "case {case:?}: expected the published {member:?} to be the one Step \
                     Functions reports, got {machine}"
                );
            }
        }
    }
}

/// The ARN of the state machine `stack` created: the stack publishes the physical id of its own
/// resource, which for this type is the ARN Step Functions minted.
async fn output_arn(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = crate::stack_lifecycle::call(
        router,
        "DescribeStackResource",
        &[
            crate::stack_lifecycle::member("StackName", stack),
            crate::stack_lifecycle::member("LogicalResourceId", LOGICAL_ID),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource to answer, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}
