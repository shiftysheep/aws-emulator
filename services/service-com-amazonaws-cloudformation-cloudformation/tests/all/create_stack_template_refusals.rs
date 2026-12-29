// SPDX-License-Identifier: CC0-1.0

//! What a submitted template's CONDITIONS and EXPORTS are held to, end to end over the
//! awsQuery wire.
//!
//! The rule under test: CloudFormation validates the template on every `CreateStack`, so a
//! body whose own declarations it cannot resolve is answered HTTP 400 `ValidationError` with
//! the sentence that names the defect — before the stacks the account already holds are
//! consulted, and with NO stack written, so the name the refused create asked for stays free.
//!
//! The rows span the class the rule generalises over, one per kind of declaration this suite
//! covers:
//!
//! * an `Outputs` section publishing one export name twice;
//! * an `Fn::If` selecting on a condition the template does not declare, wherever it stands;
//! * a chain of conditions that comes back to a condition still being resolved, at two, three
//!   and one member;
//! * a `Conditions` entry stated as something that is no boolean operation, and one built
//!   from `Fn::If`, which the block cannot preprocess;
//! * a declaration the deployment KEEPS that depends on a resource the template's own
//!   conditions leave out, in each spelling a reference comes in;
//! * an `Export.Name` spelled outside the alphabet an export name is spelled from, and one
//!   past the published length bound — which is also exercised AT the bound.
//!
//! Beside the refusals, three more checks pin the rest of the rule: the same shapes, well
//! declared, which these checks must NOT refuse; the name a refused create leaves free; and
//! that the refusal answers the TEMPLATE defect even when the name is already held by a live
//! stack.

use crate::harness::{call, create_stack, member, refusal, router};

/// One template a submitting operation must refuse, and the whole sentence its refusal
/// carries: these sentences are fixed text for their error class around the variable parts the
/// template itself supplies, so each row pins the message character for character.
struct Refused {
    case: &'static str,
    template: &'static str,
    message: &'static str,
}

/// A resource of a type nothing has to be asked about, so a case about the TEMPLATE does not
/// depend on a deployment.
const HANDLE: &str = r#"{"Type":"AWS::CloudFormation::WaitConditionHandle"}"#;

/// The sentence a section publishing one export name twice is refused with.
fn duplicate_exports(names: &str) -> String {
    format!(
        "Template format error: The Outputs section contains duplicate Export names: \
         [{names}]. Specify a unique name for each export."
    )
}

/// The sentence a `Conditions` entry that is no boolean operation is refused with. Fixed text:
/// nothing of the template reaches it.
const BOOLEAN_ONLY: &str = "Template format error: Conditions can only be boolean operations \
                            on parameters and other conditions";

/// The sentence a condition built from `Fn::If` is refused with, likewise fixed.
const NOT_PREPROCESSED: &str = "Template error: Fn::If cannot be preprocessed";

/// An export name of exactly the published maximum, 256 characters — the bound itself, which
/// the accepted table submits and the row past it lengthens by one.
fn export_name_of(length: usize) -> String {
    "e".repeat(length)
}

/// The templates every rule this suite covers refuses, built once so the refusal table and the
/// "no stack is left behind" check read the same rows.
fn refused() -> Vec<Refused> {
    vec![
        Refused {
            case: "two outputs publishing one export name",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"First":{"Value":"one","Export":{"Name":"shared-name"}},"#,
                r#""Second":{"Value":"two","Export":{"Name":"shared-name"}}}}"#
            ),
            message: "Template format error: The Outputs section contains duplicate Export \
                      names: [shared-name]. Specify a unique name for each export.",
        },
        Refused {
            case: "three outputs, two of which publish one export name",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"Alpha":{"Value":"a","Export":{"Name":"alpha-name"}},"#,
                r#""Beta":{"Value":"b","Export":{"Name":"beta-name"}},"#,
                r#""Gamma":{"Value":"c","Export":{"Name":"beta-name"}}}}"#
            ),
            message: "Template format error: The Outputs section contains duplicate Export \
                      names: [beta-name]. Specify a unique name for each export.",
        },
        Refused {
            case: "an Fn::If in an output selecting on an undeclared condition",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"Chosen":{"Value":{"Fn::If":["Missing","yes","no"]}}}}"#
            ),
            message: "Template error: unresolved condition dependency Missing in Fn::If",
        },
        Refused {
            case: "an Fn::If in a resource property selecting on an undeclared condition",
            template: concat!(
                r#"{"Resources":{"Param":{"Type":"AWS::SSM::Parameter","Properties":"#,
                r#"{"Type":"String","Value":{"Fn::If":["Absent","yes","no"]}}}}}"#
            ),
            message: "Template error: unresolved condition dependency Absent in Fn::If",
        },
        Refused {
            case: "two conditions that name each other",
            template: concat!(
                r#"{"Conditions":{"C":{"Fn::Not":[{"Condition":"D"}]},"#,
                r#""D":{"Fn::Not":[{"Condition":"C"}]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: "Template format error: Found circular condition dependency between D \
                      and C",
        },
        Refused {
            case: "three conditions in a chain that comes back to the first",
            template: concat!(
                r#"{"Conditions":{"C":{"Fn::Not":[{"Condition":"D"}]},"#,
                r#""D":{"Fn::Not":[{"Condition":"E"}]},"#,
                r#""E":{"Fn::Not":[{"Condition":"C"}]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: "Template format error: Found circular condition dependency between E \
                      and C",
        },
        Refused {
            case: "one condition that names itself",
            template: concat!(
                r#"{"Conditions":{"Loop":{"Fn::Not":[{"Condition":"Loop"}]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: "Template format error: Found circular condition dependency between Loop \
                      and Loop",
        },
        Refused {
            case: "a Conditions entry stated as text",
            template: concat!(
                r#"{"Conditions":{"Bad":"not-a-condition"},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: BOOLEAN_ONLY,
        },
        Refused {
            case: "a Conditions entry stated as a list",
            template: concat!(
                r#"{"Conditions":{"Bad":["a","b"]},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: BOOLEAN_ONLY,
        },
        Refused {
            case: "a Conditions entry stated as a function returning a value",
            template: concat!(
                r#"{"Conditions":{"Bad":{"Fn::Join":["-",["a","b"]]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: BOOLEAN_ONLY,
        },
        Refused {
            case: "a Conditions entry stated as a Ref to a pseudo parameter",
            template: concat!(
                r#"{"Conditions":{"Bad":{"Ref":"AWS::Region"}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: BOOLEAN_ONLY,
        },
        Refused {
            case: "a condition stated as an Fn::If",
            template: concat!(
                r#"{"Conditions":{"A":{"Fn::Equals":["a","a"]},"#,
                r#""Bad":{"Fn::If":["A","yes","no"]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: NOT_PREPROCESSED,
        },
        Refused {
            case: "a condition nesting an Fn::If inside a boolean operation",
            template: concat!(
                r#"{"Conditions":{"A":{"Fn::Equals":["a","a"]},"#,
                r#""Bad":{"Fn::Not":[{"Fn::If":["A","yes","no"]}]}},"#,
                r#""Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#
            ),
            message: NOT_PREPROCESSED,
        },
        Refused {
            case: "an output that Refs a resource its condition excludes",
            template: concat!(
                r#"{"Conditions":{"Never":{"Fn::Equals":["a","b"]}},"#,
                r#""Resources":{"Gone":{"Type":"AWS::CloudFormation::WaitConditionHandle","#,
                r#""Condition":"Never"},"#,
                r#""Kept":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"Out":{"Value":{"Ref":"Gone"}}}}"#
            ),
            message: "Unresolved resource dependencies [Gone] in the Outputs block of the \
                      template",
        },
        Refused {
            case: "an output whose Fn::GetAtt reads a resource its condition excludes",
            template: concat!(
                r#"{"Conditions":{"Never":{"Fn::Equals":["a","b"]}},"#,
                r#""Resources":{"Gone":{"Type":"AWS::SQS::Queue","Condition":"Never"},"#,
                r#""Kept":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"Out":{"Value":{"Fn::GetAtt":["Gone","Arn"]}}}}"#
            ),
            message: "Unresolved resource dependencies [Gone] in the Outputs block of the \
                      template",
        },
        Refused {
            case: "an output whose Fn::Sub variable stands for a resource its condition \
                   excludes",
            template: concat!(
                r#"{"Conditions":{"Never":{"Fn::Equals":["a","b"]}},"#,
                r#""Resources":{"Gone":{"Type":"AWS::CloudFormation::WaitConditionHandle","#,
                r#""Condition":"Never"},"#,
                r#""Kept":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"Out":{"Value":{"Fn::Sub":"${Gone}-suffix"}}}}"#
            ),
            message: "Unresolved resource dependencies [Gone] in the Outputs block of the \
                      template",
        },
        Refused {
            case: "a resource property that Refs a resource its condition excludes",
            template: concat!(
                r#"{"Conditions":{"Never":{"Fn::Equals":["a","b"]}},"#,
                r#""Resources":{"Gone":{"Type":"AWS::SQS::Queue","Condition":"Never"},"#,
                r#""Param":{"Type":"AWS::SSM::Parameter","Properties":"#,
                r#"{"Type":"String","Value":{"Ref":"Gone"}}}}}"#
            ),
            message: "Unresolved resource dependencies [Gone] in the Resources block of the \
                      template",
        },
        Refused {
            case: "an export name carrying an underscore",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"A":{"Value":"v","Export":{"Name":"under_score"}}}}"#
            ),
            message: "Template format error: Output A is malformed. The Name field of every \
                      Export member must be specified and consist only of alphanumeric \
                      characters, colons, or hyphens.",
        },
        Refused {
            case: "an export name carrying a space",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"A":{"Value":"v","Export":{"Name":"two words"}}}}"#
            ),
            message: "Template format error: Output A is malformed. The Name field of every \
                      Export member must be specified and consist only of alphanumeric \
                      characters, colons, or hyphens.",
        },
        Refused {
            case: "an export name stated empty",
            template: concat!(
                r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}},"#,
                r#""Outputs":{"A":{"Value":"v","Export":{"Name":""}}}}"#
            ),
            message: "Template format error: Output A is malformed. The Name field of every \
                      Export member must be specified and consist only of alphanumeric \
                      characters, colons, or hyphens.",
        },
    ]
}

/// RULE: each of these templates is refused by `CreateStack` with HTTP 400 `ValidationError`
/// and the sentence its own defect is worded with.
#[tokio::test]
async fn a_template_this_service_cannot_resolve_is_refused_with_its_own_sentence() {
    let router = router();
    for row in refused() {
        let (status, body) = create_stack(&router, "refused-by-rule", row.template, &[]).await;
        let (code, message) = refusal(&body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationError", row.message),
            "case {:?}: expected the refusal {:?}, got {status} {code:?} {message:?}",
            row.case,
            row.message
        );
    }
}

/// RULE: the export-name LENGTH bound is the published maximum — a name of exactly that many
/// characters is accepted and one character more is refused, naming the output.
#[tokio::test]
async fn an_export_name_is_held_to_the_published_length_bound() {
    let router = router();
    let rows: Vec<(&str, usize, Option<String>)> = vec![
        ("an export name at the published maximum", 256, None),
        (
            "an export name one character past the maximum",
            257,
            Some(
                "Template format error: Output A is malformed. The Name field of every Export \
                 member must not be longer than 256 characters."
                    .to_string(),
            ),
        ),
    ];
    for (case, length, expected) in rows {
        let template = format!(
            r#"{{"Resources":{{"Handle":{HANDLE}}},"Outputs":{{"A":{{"Value":"v",
               "Export":{{"Name":"{}"}}}}}}}}"#,
            export_name_of(length)
        );
        let stack = format!("export-length-{length}");
        let (status, body) = create_stack(&router, &stack, &template, &[]).await;
        let (code, message) = refusal(&body);
        match &expected {
            Some(sentence) => assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationError", sentence.as_str()),
                "case {case:?}: expected the refusal {sentence:?}, got {status} {code:?} \
                 {message:?}"
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: the name at the bound must be accepted, got {status} {body}"
            ),
        }
    }
}

/// The other half of the rule: the same shapes, well declared, which these checks must leave
/// alone.
fn accepted() -> Vec<(&'static str, String)> {
    vec![
        (
            "two outputs publishing two different export names",
            format!(
                r#"{{"Resources":{{"Handle":{HANDLE}}},"Outputs":{{
                   "First":{{"Value":"one","Export":{{"Name":"first-name"}}}},
                   "Second":{{"Value":"two","Export":{{"Name":"second-name"}}}}}}}}"#
            ),
        ),
        (
            "an export name carrying the colons and hyphens an export name may carry",
            format!(
                r#"{{"Resources":{{"Handle":{HANDLE}}},"Outputs":{{
                   "A":{{"Value":"v","Export":{{"Name":"ns:part-two:3"}}}}}}}}"#
            ),
        ),
        (
            "an Fn::If selecting on a condition the template declares",
            format!(
                r#"{{"Conditions":{{"Always":{{"Fn::Equals":["a","a"]}}}},
                   "Resources":{{"Handle":{HANDLE}}},
                   "Outputs":{{"Chosen":{{"Value":{{"Fn::If":["Always","yes","no"]}}}}}}}}"#
            ),
        ),
        (
            "a condition that names another condition without coming back to itself",
            format!(
                r#"{{"Conditions":{{"Base":{{"Fn::Equals":["a","a"]}},
                   "Derived":{{"Fn::Not":[{{"Condition":"Base"}}]}},
                   "Both":{{"Fn::And":[{{"Condition":"Base"}},{{"Condition":"Derived"}}]}}}},
                   "Resources":{{"Handle":{HANDLE}}}}}"#
            ),
        ),
        (
            // The branch a condition does not CHOOSE is no part of the document the
            // deployment reads, so the reference standing there is one it never makes.
            "a reference to an excluded resource in the branch an Fn::If does not choose",
            format!(
                r#"{{"Conditions":{{"Never":{{"Fn::Equals":["a","b"]}}}},
                   "Resources":{{"Gone":{{"Type":"AWS::CloudFormation::WaitConditionHandle",
                   "Condition":"Never"}},"Kept":{HANDLE}}},
                   "Outputs":{{"Out":{{"Value":{{"Fn::If":["Never",{{"Ref":"Gone"}},"none"]}}}}}}}}"#
            ),
        ),
        (
            // The resource IS excluded, and so is the output that reads it: neither is part
            // of what the deployment reads.
            "an excluded output reading an excluded resource",
            format!(
                r#"{{"Conditions":{{"Never":{{"Fn::Equals":["a","b"]}}}},
                   "Resources":{{"Gone":{{"Type":"AWS::CloudFormation::WaitConditionHandle",
                   "Condition":"Never"}},"Kept":{HANDLE}}},
                   "Outputs":{{"Out":{{"Condition":"Never","Value":{{"Ref":"Gone"}}}}}}}}"#
            ),
        ),
    ]
}

/// RULE: a well-declared template is accepted — these checks refuse what is wrong with a
/// template and nothing else.
#[tokio::test]
async fn a_well_declared_template_is_accepted() {
    let router = router();
    for (index, (case, template)) in accepted().into_iter().enumerate() {
        let stack = format!("accepted-{index}");
        let (status, body) = create_stack(&router, &stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must accept the template, got {status} {body}"
        );
    }
}

/// RULE: a refused create writes NOTHING, so the stack name it asked for is still free — the
/// same name, with a template that resolves, is then created.
#[tokio::test]
async fn a_refused_create_leaves_the_name_free() {
    let router = router();
    let name = "name-stays-free";
    for row in refused() {
        let (status, body) = create_stack(&router, name, row.template, &[]).await;
        assert_eq!(
            status, 400,
            "case {:?}: the create must be refused, got {status} {body}",
            row.case
        );
        let (status, described) =
            call(&router, "DescribeStacks", &[member("StackName", name)]).await;
        assert_eq!(
            status, 400,
            "case {:?}: a refused create must leave no stack, got {status} {described}",
            row.case
        );
    }
    let template = format!(r#"{{"Resources":{{"Handle":{HANDLE}}}}}"#);
    let (status, body) = create_stack(&router, name, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case \"the name after every refusal\": a resolvable template must be created under \
         the name the refusals left free, got {status} {body}"
    );
}

/// RULE: the template is validated on every create, so a request naming a stack that is
/// already live is answered for the TEMPLATE defect rather than for the name it asked for —
/// and the stack holding the name is left alone.
#[tokio::test]
async fn an_invalid_template_is_refused_for_the_template_and_not_for_the_name() {
    let router = router();
    let name = "already-held";
    let holding = format!(r#"{{"Resources":{{"Handle":{HANDLE}}}}}"#);
    let (status, body) = create_stack(&router, name, &holding, &[]).await;
    assert_eq!(
        status, 200,
        "the stack holding the name must be created first, got {status} {body}"
    );

    for row in refused() {
        let (status, body) = create_stack(&router, name, row.template, &[]).await;
        let (code, message) = refusal(&body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationError", row.message),
            "case {:?}: expected the template's own refusal {:?} even for a name already \
             held, got {status} {code:?} {message:?}",
            row.case,
            row.message
        );
    }

    // ...and a create that only repeats the NAME, with a template that resolves, is still the
    // modelled collision.
    let (status, body) = create_stack(&router, name, &holding, &[]).await;
    let (code, message) = refusal(&body);
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "AlreadyExistsException",
            format!("Stack [{name}] already exists").as_str()
        ),
        "case \"the same name with a resolvable template\": expected the modelled collision, \
         got {status} {code:?} {message:?}"
    );
}

/// RULE: the duplicate-export rule is about what the DEPLOYMENT would publish, not about the
/// document's own declarations, so `ValidateTemplate` — whose answer is a verdict on the
/// document — validates that same body clean while `CreateStack` refuses it.
#[tokio::test]
async fn validate_template_gives_a_verdict_on_the_document_alone() {
    let router = router();
    let duplicate = refused()
        .into_iter()
        .find(|row| row.case == "two outputs publishing one export name")
        .expect("the duplicate-export row is in the table");

    let (status, body) = call(
        &router,
        "ValidateTemplate",
        &[member("TemplateBody", duplicate.template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the duplicate-export body, validated\": ValidateTemplate must give a verdict \
         on the document alone, got {status} {body}"
    );

    let (status, body) = create_stack(&router, "duplicate-exports", duplicate.template, &[]).await;
    let (code, message) = refusal(&body);
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "ValidationError", duplicate.message),
        "case \"the duplicate-export body, submitted\": expected the deployment's own \
         refusal, got {status} {code:?} {message:?}"
    );
}

/// RULE: the names reported are the ones the SECTION declares more than once, taken from the
/// template rather than fixed in the sentence.
#[tokio::test]
async fn the_duplicate_export_refusal_names_the_template_s_own_export_name() {
    let router = router();
    for name in ["probe-one", "another:name", "Third-9"] {
        let template = format!(
            r#"{{"Resources":{{"Handle":{HANDLE}}},"Outputs":{{
               "First":{{"Value":"one","Export":{{"Name":"{name}"}}}},
               "Second":{{"Value":"two","Export":{{"Name":"{name}"}}}}}}}}"#
        );
        let (status, body) = create_stack(&router, "duplicate-name-probe", &template, &[]).await;
        let (code, message) = refusal(&body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationError", duplicate_exports(name).as_str()),
            "case {name:?}: expected the refusal to name the template's own export name, got \
             {status} {code:?} {message:?}"
        );
    }
}
