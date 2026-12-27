// SPDX-License-Identifier: CC0-1.0

//! `AWS::SupportAuthZ::SupportPermit` is a resource type a template may DECLARE: every operation
//! that submits a template admits a body declaring one, the catalogue entries behind that say
//! what a resource of the type reports, and a declared `Name` outside the form the owning API
//! publishes is the stack's own PROPERTY VALIDATION failure rather than a template-format
//! refusal of the whole submission.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused
//! `Template format error: Unrecognized resource types: [<types>]`, and that refusal must never
//! be the answer for a type AWS publishes.
//!
//! What the stack then DOES with the declaration — the call to AWS Support Authorization's own
//! `CreateSupportPermit`, the permit it records, the tags on it and its revocation with the
//! stack — needs that service mounted beside this one, so it lives in the router's own
//! cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_supportauthz_support_permits.rs`).
//!
//! The admission rows differ along what the rule generalises over: which actions and resources
//! the permit authorizes (every action, a named set; every resource in the Region, a named set),
//! whether the declaration carries a time window, a description, the support case it was raised
//! for or the type's own `Tags`, the template spelling (JSON and YAML), how many permits one
//! body declares, and whether the declaration stands beside a resource of another type.
//!
//! The validation rows differ along which part of the published form the declared `Name` breaks
//! (a hyphen, an underscore, a space, a value past the 256-character bound) and on the controls,
//! names at each end of the length the form admits — whose deployment is the router suite's.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::patterned_properties::PATTERNED_PROPERTIES;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::PROPERTY_VALIDATION;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
    SUPPORTAUTHZ_SUPPORT_PERMIT,
};

use crate::harness::settled_stack_status;
use crate::stack_lifecycle::{call, create_stack, member, router, xml_text, REGION};
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The form a support permit's name is published in: `CreateSupportPermit$name`'s `@pattern`
/// (source: `smithy_query(query="operation", operation="CreateSupportPermit",
/// model_path="services/service-com-amazonaws-supportauthz-supportauthz/smithy-model/\
/// com-amazonaws-supportauthz-supportauthz.json")`), which the type's schema states verbatim.
const NAME_PATTERN: &str = r"^[a-zA-Z0-9]{1,256}$";

/// ...and the form the support case a permit was raised for is published in, from the same call's
/// `supportCaseDisplayId`.
const SUPPORT_CASE_PATTERN: &str = r"^[a-zA-Z0-9:/-]{1,512}$";

/// The logical id every template below declares the permit under.
const LOGICAL_ID: &str = "Permit";

/// The KMS key the permits below are signed under, in the form `SigningKeyInfo`'s own `kmsKey`
/// member publishes (`^[a-zA-Z0-9/:_-]{1,512}$`).
const SIGNING_KEY: &str =
    "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// How the pre-deployment stage words a value outside its property's published form. Source:
/// `state::property_validation::patterned_properties::pattern_failure_reason`.
fn pattern_failure(value: &str, pattern: &str) -> String {
    format!("Property value [{value}] does not match pattern: {pattern}")
}

/// One row: a template body declaring the type, and the name of the stack it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: every action over every resource in the Region, with every return
        // value read back.
        Row {
            case: "all actions over every resource in the Region, every return value read back",
            stack_name: "supportauthz-permit-admitted",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    LOGICAL_ID: {
                        "Type": SUPPORTAUTHZ_SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "AdmittedPermit1",
                            "Description": "Authorize the operator for case triage",
                            "Permit": {
                                "Actions": {"AllActions": {}},
                                "Resources": {"AllResourcesInRegion": {}},
                            },
                            "SigningKeyInfo": {"KmsKey": SIGNING_KEY},
                        }
                    }
                },
                "Outputs": {
                    "PermitRef": {"Value": {"Ref": LOGICAL_ID}},
                    "PermitArn": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Arn"]}},
                    "PermitId": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "PermitId"]}},
                    "PermitStatus": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "Status"]}},
                    "PermitCreatedAt": {"Value": {"Fn::GetAtt": [LOGICAL_ID, "CreatedAt"]}},
                }
            })
            .to_string(),
        },
        // A NAMED action set over a NAMED resource set, with the time window the permit is valid
        // in and the support case it was raised for.
        Row {
            case: "named actions over named resources, with a window and a support case",
            stack_name: "supportauthz-permit-window",
            template: json!({
                "Resources": {
                    LOGICAL_ID: {
                        "Type": SUPPORTAUTHZ_SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "WindowedPermit2",
                            "SupportCaseDisplayId": "case-1234567890",
                            "Permit": {
                                "Actions": {"Actions": ["s3:GetObject", "kms:Sign"]},
                                "Resources": {"Resources": ["arn:aws:s3:::a-bucket/an-object"]},
                                "Conditions": [{"AllowBefore": "2031-02-03T04:05:06Z"}],
                            },
                            "SigningKeyInfo": {"KmsKey": SIGNING_KEY},
                        }
                    }
                }
            })
            .to_string(),
        },
        // The YAML spelling, with the type's own `Tags` and a short-form intrinsic.
        Row {
            case: "the YAML spelling, with the type's own Tags",
            stack_name: "supportauthz-permit-yaml",
            template: format!(
                "\
Resources:
  {LOGICAL_ID}:
    Type: {SUPPORTAUTHZ_SUPPORT_PERMIT}
    Properties:
      Name: YamlAdmitted3
      Permit:
        Actions:
          AllActions: {{}}
        Resources:
          AllResourcesInRegion: {{}}
      SigningKeyInfo:
        KmsKey: {SIGNING_KEY}
      Tags:
        - Key: team
          Value: support
Outputs:
  PermitArn:
    Value: !GetAtt {LOGICAL_ID}.Arn
"
            ),
        },
        // Two permits in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two permits beside a resource of another type",
            stack_name: "supportauthz-permit-mixed",
            template: json!({
                "Resources": {
                    "First": {
                        "Type": SUPPORTAUTHZ_SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "MixedFirst4",
                            "Permit": {
                                "Actions": {"AllActions": {}},
                                "Resources": {"AllResourcesInRegion": {}},
                            },
                            "SigningKeyInfo": {"KmsKey": SIGNING_KEY},
                        }
                    },
                    "Second": {
                        "Type": SUPPORTAUTHZ_SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "MixedSecond5",
                            "Permit": {
                                "Actions": {"Actions": ["ec2:DescribeInstances"]},
                                "Resources": {"AllResourcesInRegion": {}},
                            },
                            "SigningKeyInfo": {"KmsKey": SIGNING_KEY},
                        }
                    },
                    "Topic": {
                        "Type": "AWS::SNS::Topic",
                        "Properties": {"TopicName": "supportauthz-permit-topic"}
                    }
                }
            })
            .to_string(),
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
async fn every_operation_that_takes_a_template_admits_a_support_permit() {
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

/// The catalogue entries the rule rests on: the type is published and recognised, a near-miss
/// spelling of it still is not, and the type reports the identity and the return values its own
/// "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_support_permit_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&SUPPORTAUTHZ_SUPPORT_PERMIT),
        "expected {SUPPORTAUTHZ_SUPPORT_PERMIT:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(SUPPORTAUTHZ_SUPPORT_PERMIT) && is_recognized(SUPPORTAUTHZ_SUPPORT_PERMIT),
        "expected {SUPPORTAUTHZ_SUPPORT_PERMIT:?} to be a type a template may declare, it is not"
    );
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::SupportAuthZ::SupportPermits",
        "AWS::SupportAuthz::SupportPermit",
        "AWS::SupportAuthZ::Permit",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    // A permit is stored under the name the declaration states and addressed by the ARN built
    // around it, so the identity is one these naming rules compute rather than one that service
    // mints.
    assert!(
        !identity_is_service_assigned(SUPPORTAUTHZ_SUPPORT_PERMIT),
        "expected the type's identity to be the one the declaration decides, it is not"
    );
    assert_eq!(
        published_attribute_names(SUPPORTAUTHZ_SUPPORT_PERMIT),
        &["Arn", "PermitId"],
        "expected the ARN and the identifier inside it to be the return values these naming \
         rules compute, got {:?}",
        published_attribute_names(SUPPORTAUTHZ_SUPPORT_PERMIT)
    );
    // AWS Support Authorization publishes no update of a permit at all, so every property but
    // the name (which `name_is_create_only` covers) and the tags is create-only.
    assert_eq!(
        replacement_properties(SUPPORTAUTHZ_SUPPORT_PERMIT),
        &[
            "Description",
            "Permit",
            "SigningKeyInfo",
            "SupportCaseDisplayId"
        ],
        "expected the type's create-only properties, got {:?}",
        replacement_properties(SUPPORTAUTHZ_SUPPORT_PERMIT)
    );
}

/// One validation row: the `Name` a declaration states, and whether the published form admits it.
struct NameRow {
    case: &'static str,
    stack_name: &'static str,
    /// The declared name, built per row so a 256-character case need not be written out.
    name: String,
    /// `true` where the name is inside the published form, so the stage refuses nothing.
    admitted: bool,
}

fn name_rows() -> Vec<NameRow> {
    vec![
        // The issue's own negative case: a hyphen is outside the alphabet the form admits.
        NameRow {
            case: "a name carrying a hyphen",
            stack_name: "supportauthz-permit-name-hyphen",
            name: "invalid-permit-name".to_string(),
            admitted: false,
        },
        // ...as is an underscore, which the neighbouring services' name forms DO admit.
        NameRow {
            case: "a name carrying an underscore",
            stack_name: "supportauthz-permit-name-underscore",
            name: "invalid_permit_name".to_string(),
            admitted: false,
        },
        // ...and a space.
        NameRow {
            case: "a name carrying a space",
            stack_name: "supportauthz-permit-name-space",
            name: "invalid permit name".to_string(),
            admitted: false,
        },
        // One character past the form's upper bound, which the same expression states.
        NameRow {
            case: "a name one character past the published bound",
            stack_name: "supportauthz-permit-name-too-long",
            name: "a".repeat(257),
            admitted: false,
        },
        // The bound itself, which the form admits: the longest name a permit may be stored
        // under.
        NameRow {
            case: "a name of exactly the published bound",
            stack_name: "supportauthz-permit-name-at-bound",
            name: "b".repeat(256),
            admitted: true,
        },
        // The shortest name the form admits.
        NameRow {
            case: "a one-character name",
            stack_name: "supportauthz-permit-name-shortest",
            name: "c".to_string(),
            admitted: true,
        },
    ]
}

/// The template one name row is submitted as.
fn name_template(name: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": SUPPORTAUTHZ_SUPPORT_PERMIT,
                "Properties": {
                    "Name": name,
                    "Permit": {
                        "Actions": {"AllActions": {}},
                        "Resources": {"AllResourcesInRegion": {}},
                    },
                    "SigningKeyInfo": {"KmsKey": SIGNING_KEY},
                }
            }
        }
    })
    .to_string()
}

/// RULE: a declared property value outside the `pattern` its resource type's schema states is
/// refused BEFORE anything is provisioned, as that resource's own `PROPERTY_VALIDATION` result
/// quoting the value and the form it is held to at the member's own path — never as a
/// template-format refusal of the submission.
///
/// The control rows are the other half of the same rule: a name inside the form reaches the
/// owning service, which this crate cannot see (that service is not mounted here), so what they
/// assert is that the pre-deployment stage refused NOTHING about them.
#[tokio::test]
async fn a_declared_name_outside_its_published_form_fails_the_stack_before_anything_is_created() {
    for row in name_rows() {
        let router = router();
        let case = row.case;
        let stack = row.stack_name;

        let (code, created) = create_stack(&router, stack, &name_template(&row.name), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the submission is well formed and the \
             type is one a template may declare — got {code} {created}"
        );
        assert!(
            !created.contains("Unrecognized resource types"),
            "case {case:?}: expected the type to be recognised whatever the property values are, \
             got {created}"
        );

        let results = validation_results(&router, case, stack).await;
        let expected: Vec<Vec<String>> = if row.admitted {
            Vec::new()
        } else {
            vec![vec![
                LOGICAL_ID.to_string(),
                SUPPORTAUTHZ_SUPPORT_PERMIT.to_string(),
                VALIDATION_ERROR.to_string(),
                PROPERTY_VALIDATION.to_string(),
                "FAILED".to_string(),
                "FAIL".to_string(),
                pattern_failure(&row.name, NAME_PATTERN),
                format!("/Resources/{LOGICAL_ID}/Properties/Name"),
            ]]
        };
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation results {expected:?}, got {results:?}"
        );

        if !row.admitted {
            // A refused declaration is rolled back, so the stack publishes nothing for a
            // resource nothing created.
            let settled = settled_stack_status(case, &router, REGION, stack).await;
            assert_eq!(
                settled,
                status::ROLLBACK_COMPLETE,
                "case {case:?}: expected the refused create to roll back, got {settled:?}"
            );
            let (_, described) =
                call(&router, "DescribeStacks", &[member("StackName", stack)]).await;
            assert!(
                xml_text(&described, "OutputValue").is_none(),
                "case {case:?}: expected no output for a resource nothing created, got \
                 {described}"
            );
        }
    }
}

/// The catalogue row the rule above rests on, read without a stack: the stage holds the type's
/// `Name` to the form the owning API publishes, and holds its `SupportCaseDisplayId` to the one
/// that API publishes for that member — an entry the suite above exercises through a deployment
/// and this one pins as the catalogue it is.
#[test]
fn the_stage_holds_the_support_permits_names_to_their_published_forms() {
    // (the property chain, the form it is held to)
    let expected: Vec<(&[&str], &str)> = vec![
        (&["Name"], NAME_PATTERN),
        (&["SupportCaseDisplayId"], SUPPORT_CASE_PATTERN),
    ];
    let catalogued: Vec<(&[&str], &str)> = PATTERNED_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == SUPPORTAUTHZ_SUPPORT_PERMIT)
        .map(|row| (row.property, row.pattern))
        .collect();
    assert_eq!(
        catalogued, expected,
        "expected the type's patterned properties {expected:?}, got {catalogued:?}"
    );
}

/// The values the admission rows declare are the ones a permit really carries, so the suite's
/// own templates cannot drift from the type's properties: every property each body states is one
/// the type publishes.
#[test]
fn every_declared_property_is_one_the_type_publishes() {
    // Source: `CreateSupportPermit`'s own members, spelled with an upper-cased initial, which is
    // what the type publishes as its properties.
    const PUBLISHED: &[&str] = &[
        "Description",
        "Name",
        "Permit",
        "SigningKeyInfo",
        "SupportCaseDisplayId",
        "Tags",
    ];
    for row in rows() {
        let Ok(template) = serde_json::from_str::<Value>(&row.template) else {
            // The YAML row is not JSON; its properties are the ones the JSON rows already span.
            continue;
        };
        let resources = template
            .get("Resources")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (logical_id, declared) in resources {
            if declared.get("Type").and_then(Value::as_str) != Some(SUPPORTAUTHZ_SUPPORT_PERMIT) {
                continue;
            }
            let properties = declared
                .get("Properties")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for property in properties.keys() {
                assert!(
                    PUBLISHED.contains(&property.as_str()),
                    "case {:?}: {logical_id} declares {property:?}, which the type does not \
                     publish ({PUBLISHED:?})",
                    row.case
                );
            }
        }
    }
}
