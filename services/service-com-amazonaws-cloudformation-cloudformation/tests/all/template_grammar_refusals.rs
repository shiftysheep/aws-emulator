// SPDX-License-Identifier: CC0-1.0

//! The template GRAMMAR this service holds a body to, end to end over the awsQuery wire.
//!
//! The rule under test: `ValidateTemplate` gives a verdict on the body the request carries, so a
//! body whose own grammar CloudFormation refuses is answered HTTP 400 `ValidationError` with the
//! sentence that names the defect — rather than validated clean, which would let a client deploy
//! a template the deployment then refuses. The same pass decides the verdict for every operation
//! that takes a body, so a refusal here is the refusal `CreateStack` gives too.
//!
//! The rows span the class the rule generalises over, one per kind of grammar a template can get
//! wrong, and each message is the one the service words for that class:
//!
//! * an intrinsic function spelled with arguments it does not take — the condition operators,
//!   the list functions, the string-valued functions and the address-block function, at each
//!   published bound and one past it;
//! * a `Conditions` block reading a RESOURCE, and one naming a condition the template does not
//!   declare;
//! * a member whose own form the template format fixes: `DependsOn`, a parameter's `Default`,
//!   and the `Condition` a declaration names;
//! * the `Outputs` grammar: the `Value` every output has to carry and what it may evaluate to,
//!   and the `Name` every `Export` has to state;
//! * an `Fn::ImportValue` whose imported NAME is computed from the deployment.
//!
//! Beside the refusals, a table pins the other half: the same shapes, well spelled, which this
//! pass must NOT refuse.

use crate::harness::{call, create_stack, member, refusal, router};

/// A body the grammar refuses, and the sentence the refusal carries.
struct Refused {
    case: &'static str,
    template: &'static str,
    /// The whole `Message`: these sentences are fixed text for their error class, so the row
    /// pins them character for character rather than by a substring.
    message: &'static str,
}

/// The sentence the condition operators that take a RANGE of operands are refused with, at the
/// bounds the service publishes for them ("a minimum of 2 conditions and a maximum of 10").
fn boolean_range(name: &str) -> String {
    format!(
        "Template error: every {name} object requires a list of at least 2 and at most 10 \
         boolean parameters."
    )
}

/// A template declaring one condition whose operands are `operands`, which is the shape every
/// condition-arity row varies.
fn condition_of(operator: &str, operands: &str) -> String {
    format!(
        r#"{{"Conditions":{{"A":{{"Fn::Equals":["a","a"]}},"Bad":{{"{operator}":{operands}}}}},"#
    ) + r#""Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#
}

/// The condition operators' arity, over each published bound and one past it.
fn condition_arity_rows() -> Vec<(String, String, String)> {
    let truth = r#"{"Condition":"A"}"#;
    let ten = [truth; 10].join(",");
    let eleven = [truth; 11].join(",");
    vec![
        // "You can use ... a minimum of 2 conditions and a maximum of 10 conditions": one
        // under the floor, and one over the ceiling, for each operator that takes the range.
        (
            "an Fn::And over a single condition".to_string(),
            condition_of("Fn::And", &format!("[{truth}]")),
            boolean_range("Fn::And"),
        ),
        (
            "an Fn::And over eleven conditions".to_string(),
            condition_of("Fn::And", &format!("[{eleven}]")),
            boolean_range("Fn::And"),
        ),
        (
            "an Fn::Or over a single condition".to_string(),
            condition_of("Fn::Or", &format!("[{truth}]")),
            boolean_range("Fn::Or"),
        ),
        (
            "an Fn::Or over eleven conditions".to_string(),
            condition_of("Fn::Or", &format!("[{eleven}]")),
            boolean_range("Fn::Or"),
        ),
        (
            "an Fn::Or given no list at all".to_string(),
            condition_of("Fn::Or", r#""not-a-list""#),
            boolean_range("Fn::Or"),
        ),
        // ...and the operators that take a FIXED number of operands, each in its own sentence.
        (
            "an Fn::Equals comparing three values".to_string(),
            condition_of("Fn::Equals", r#"["a","a","a"]"#),
            "Template error: every Fn::Equals object requires a list of 2 string parameters."
                .to_string(),
        ),
        (
            "an Fn::Equals comparing one value".to_string(),
            condition_of("Fn::Equals", r#"["a"]"#),
            "Template error: every Fn::Equals object requires a list of 2 string parameters."
                .to_string(),
        ),
        (
            "an Fn::Not over two conditions".to_string(),
            condition_of("Fn::Not", &format!("[{truth},{truth}]")),
            "Template error: Fn::Not requires a list argument with one element".to_string(),
        ),
        (
            "an Fn::Not over no condition".to_string(),
            condition_of("Fn::Not", "[]"),
            "Template error: Fn::Not requires a list argument with one element".to_string(),
        ),
        // The ten the ceiling admits are NOT refused, which is the bound itself.
        (
            "an Fn::And over the ten conditions the ceiling admits".to_string(),
            condition_of("Fn::And", &format!("[{ten}]")),
            String::new(),
        ),
        (
            "an Fn::Or over the two the floor admits".to_string(),
            condition_of("Fn::Or", &format!("[{truth},{truth}]")),
            String::new(),
        ),
    ]
}

/// RULE: a condition operator spelled with a number of operands it does not take is refused in
/// the sentence the service words for that operator, and one spelled within its bounds is not.
#[tokio::test]
async fn a_condition_operator_is_held_to_the_operands_it_takes() {
    let router = router();
    for (case, template, message) in condition_arity_rows() {
        let (status, body) = validate(&router, &template).await;
        let (code, stated) = refusal(&body);
        if message.is_empty() {
            assert_eq!(
                (status, stated.as_str()),
                (200, ""),
                "case {case:?}: expected the template accepted, got {status} {stated:?}"
            );
            continue;
        }
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationError", message.as_str()),
            "case {case:?}: expected 400 ValidationError {message:?}, got {status} {code:?} \
             {stated:?}"
        );
    }
}

/// The value functions' own grammar: the arguments each takes, from the published intrinsic
/// function reference.
fn value_function_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "an Fn::Join given one parameter",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Join":[","]}}}}"#,
            message: "Template error: every Fn::Join object requires two parameters, (1) a \
                      string delimiter and (2) a list of strings to be joined or a function \
                      that returns a list of strings (such as Fn::GetAZs) to be joined.",
        },
        Refused {
            case: "an Fn::Join whose second parameter can be no list",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Join":[",","a"]}}}}"#,
            message: "Template error: every Fn::Join object requires two parameters, (1) a \
                      string delimiter and (2) a list of strings to be joined or a function \
                      that returns a list of strings (such as Fn::GetAZs) to be joined.",
        },
        Refused {
            case: "an Fn::Split given one parameter",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Join":[",",{"Fn::Split":[","]}]}}}}"#,
            message: "Template error: every Fn::Split object requires two parameters, (1) a \
                      string delimiter and (2) a string to be split or a function that returns \
                      a string to be split.",
        },
        Refused {
            case: "an Fn::Select given one element",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0"]}}}}"#,
            message: "Template error: Fn::Select requires a list argument with two elements: an \
                      integer index and a list",
        },
        Refused {
            case: "an Fn::Select given three elements",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0",["a"],"b"]}}}}"#,
            message: "Template error: Fn::Select requires a list argument with two elements: an \
                      integer index and a list",
        },
        Refused {
            case: "an Fn::Base64 over a list",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Base64":["a"]}}}}"#,
            message: "Template error: every Fn::Base64 object must have a String-typed value.",
        },
        Refused {
            case: "an Fn::GetAZs over a list",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Join":[",",{"Fn::GetAZs":["us-east-1"]}]}}}}"#,
            message: "Template error: every Fn::GetAZs object must have a String-typed value.",
        },
        Refused {
            case: "an Fn::ImportValue over a list",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::ImportValue":["a"]}}}}"#,
            message: "Template error: every Fn::ImportValue object must have a String-typed \
                      value.",
        },
        Refused {
            // "Fn::Cidr: [ipBlock, count, cidrBits]": the size of each subnet is stated too —
            // the service refuses the two-parameter spelling and accepts the three-parameter
            // one, which the accepted table below carries as its own row.
            case: "an Fn::Cidr given the block and the count alone",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0",{"Fn::Cidr":["192.0.2.0/24","4"]}]}}}}"#,
            message: "Template error: every Fn::Cidr object requires two parameters, (1) a \
                      string of CIDR Block, (2) a number of Count of subnets and (3 Optional) a \
                      number of Size of subnet",
        },
        Refused {
            case: "an Fn::Cidr given a fourth parameter",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0",{"Fn::Cidr":["192.0.2.0/24","4","6","8"]}]}}}}"#,
            message: "Template error: every Fn::Cidr object requires two parameters, (1) a \
                      string of CIDR Block, (2) a number of Count of subnets and (3 Optional) a \
                      number of Size of subnet",
        },
        Refused {
            case: "an Fn::Cidr whose count is no number",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0",{"Fn::Cidr":["192.0.2.0/24","many","6"]}]}}}}"#,
            message: "Template error: every Fn::Cidr object requires two parameters, (1) a \
                      string of CIDR Block, (2) a number of Count of subnets and (3 Optional) a \
                      number of Size of subnet",
        },
    ]
}

/// RULE: a value function spelled with arguments it does not take is refused in the sentence the
/// service words for that function.
#[tokio::test]
async fn a_value_function_is_held_to_the_arguments_it_takes() {
    let router = router();
    assert_each_refusal(&router, &value_function_rows()).await;
}

/// The grammar of the sections a template declares: what a `Conditions` block may read, the
/// members whose form the format fixes, and the `Outputs` grammar.
fn section_grammar_rows() -> Vec<Refused> {
    vec![
        Refused {
            // A condition is decided before any resource of the template exists.
            case: "a condition reading a resource of the same template",
            template: r#"{"Conditions":{"Bad":{"Fn::Equals":[{"Ref":"Topic"},"x"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Unresolved dependencies [Topic]. Cannot reference \
                      resources in the Conditions block of the template",
        },
        Refused {
            case: "a condition reading an attribute off a resource",
            template: r#"{"Conditions":{"Bad":{"Fn::Equals":[{"Fn::GetAtt":["Topic","TopicName"]},"x"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Unresolved dependencies [Topic]. Cannot reference \
                      resources in the Conditions block of the template",
        },
        Refused {
            case: "a condition substituting two resources of the same template",
            template: r#"{"Conditions":{"Bad":{"Fn::Equals":[{"Fn::Sub":"${Topic}-${Queue}"},"x"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"},"Queue":{"Type":"AWS::SQS::Queue"}}}"#,
            message: "Template format error: Unresolved dependencies [Topic, Queue]. Cannot \
                      reference resources in the Conditions block of the template",
        },
        Refused {
            case: "a condition naming a condition the template does not declare",
            template: r#"{"Conditions":{"Bad":{"Fn::Not":[{"Condition":"Missing"}]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Unresolved condition dependencies [Missing] in the \
                      Conditions block of the template",
        },
        Refused {
            case: "a DependsOn stated as a mapping",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","DependsOn":{"Ref":"Queue"}},"Queue":{"Type":"AWS::SQS::Queue"}}}"#,
            message: "Template format error: DependsOn must be a string or list of strings.",
        },
        Refused {
            case: "a DependsOn list carrying something that is no name",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","DependsOn":["Queue",{"Ref":"Queue"}]},"Queue":{"Type":"AWS::SQS::Queue"}}}"#,
            message: "Template format error: DependsOn must be a string or list of strings.",
        },
        Refused {
            case: "a parameter Default stated as a mapping",
            template: r#"{"Parameters":{"P":{"Type":"String","Default":{"Ref":"AWS::Region"}}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Every Default member must be a string.",
        },
        Refused {
            case: "a parameter Default stated as a list",
            template: r#"{"Parameters":{"P":{"Type":"CommaDelimitedList","Default":["a","b"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Every Default member must be a string.",
        },
        Refused {
            case: "a resource Condition stated as an intrinsic",
            template: r#"{"Conditions":{"A":{"Fn::Equals":["a","a"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Condition":{"Ref":"A"}}}}"#,
            message: "Template format error: Every Condition member must be a string.",
        },
        Refused {
            case: "an output Condition stated as an intrinsic",
            template: r#"{"Conditions":{"A":{"Fn::Equals":["a","a"]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":"v","Condition":{"Ref":"A"}}}}"#,
            message: "Template format error: Every Condition member must be a string.",
        },
        Refused {
            case: "a condition naming another with something that is no name",
            template: r#"{"Conditions":{"A":{"Fn::Equals":["a","a"]},"Bad":{"Fn::Not":[{"Condition":{"Ref":"A"}}]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
            message: "Template format error: Every Condition member must be a string.",
        },
        Refused {
            case: "an output declaring no Value at all",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Description":"d"}}}"#,
            message: "Template format error: Every Outputs member must contain a Value object",
        },
        Refused {
            case: "an output whose Value is a list",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":["a","b"]}}}"#,
            message: "Template format error: The Value field of every Outputs member must \
                      evaluate to a String.",
        },
        Refused {
            // "Fn::GetAZs returns an array", so an output stating one states no string.
            case: "an output whose Value is a list-valued function",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":{"Fn::GetAZs":""}}}}"#,
            message: "Template format error: The Value field of every Outputs member must \
                      evaluate to a String.",
        },
        Refused {
            case: "an output whose Export states no Name",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":"v","Export":{"Description":"d"}}}}"#,
            message: "Template format error: Output Out is malformed. The Name field of every \
                      Export member is required.",
        },
        Refused {
            case: "an Fn::ImportValue importing a name computed from a resource",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":{"Fn::ImportValue":{"Fn::Sub":"${Topic}-export"}}}}}"#,
            message: "Template error: the attribute in Fn::ImportValue must not depend on any \
                      resources, imported values, or Fn::GetAZs",
        },
        Refused {
            case: "an Fn::ImportValue importing a name computed from another import",
            template: r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":{"Fn::ImportValue":{"Fn::ImportValue":"other"}}}}}"#,
            message: "Template error: the attribute in Fn::ImportValue must not depend on any \
                      resources, imported values, or Fn::GetAZs",
        },
    ]
}

/// RULE: a template section whose own grammar the format fixes is held to it, in the sentence
/// the service words for that member.
#[tokio::test]
async fn a_sections_grammar_is_held_to_the_form_the_format_fixes() {
    let router = router();
    assert_each_refusal(&router, &section_grammar_rows()).await;
}

/// The other half of the rule: the same shapes, well spelled, which the pass must not refuse.
fn accepted() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "an Fn::Cidr carrying all three parameters, inside a selection",
            r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Select":["0",{"Fn::Cidr":["192.0.2.0/24","4","6"]}]}}}}"#,
        ),
        (
            "an Fn::Join over the Availability Zones of the Region",
            r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"V":{"Value":{"Fn::Join":[",",{"Fn::GetAZs":""}]},"Export":{"Name":{"Fn::Sub":"${AWS::StackName}-zones"}}}}}"#,
        ),
        (
            "a condition reading a parameter and a pseudo parameter",
            r#"{"Parameters":{"Stage":{"Type":"String","Default":"prod"}},"Conditions":{"Prod":{"Fn::And":[{"Fn::Equals":[{"Ref":"Stage"},"prod"]},{"Fn::Not":[{"Fn::Equals":[{"Ref":"AWS::Region"},"us-west-2"]}]}]}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Condition":"Prod"}}}"#,
        ),
        (
            "a DependsOn in both the spellings the attribute takes",
            r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue"},"Topic":{"Type":"AWS::SNS::Topic","DependsOn":"Queue"},"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle","DependsOn":["Queue","Topic"]}}}"#,
        ),
        (
            "an output importing a value by a name the template states itself",
            r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},"Outputs":{"Out":{"Value":{"Fn::ImportValue":{"Fn::Sub":"${AWS::StackName}-other"}}}}}"#,
        ),
        (
            "a parameter whose Default is the text of a number",
            r#"{"Parameters":{"Size":{"Type":"Number","Default":"5"}},"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#,
        ),
    ]
}

/// RULE: the same shapes, well spelled, are validated clean — the grammar refuses what is wrong
/// with a template and nothing else.
#[tokio::test]
async fn a_well_spelled_template_is_validated_clean() {
    let router = router();
    for (case, template) in accepted() {
        let (status, body) = validate(&router, template).await;
        let (_, stated) = refusal(&body);
        assert_eq!(
            (status, stated.as_str()),
            (200, ""),
            "case {case:?}: expected the template accepted, got {status} {stated:?}"
        );
    }
}

/// RULE: the grammar is ONE pass over a submitted body, so the operation that submits a template
/// for DEPLOYMENT refuses it with the same sentence `ValidateTemplate` gives — and writes no
/// stack.
#[tokio::test]
async fn a_submitting_operation_refuses_the_same_grammar_in_the_same_words() {
    let router = router();
    // One row from each table, named by its own case so inserting a row cannot silently change
    // what this test exercises.
    let tables = [section_grammar_rows(), value_function_rows()];
    let named = |case: &str| -> Refused {
        let found = tables
            .iter()
            .flatten()
            .find(|row| row.case == case)
            .unwrap_or_else(|| panic!("case {case:?}: no such row in the tables above"));
        Refused {
            case: found.case,
            template: found.template,
            message: found.message,
        }
    };
    let rows = [
        named("a condition reading a resource of the same template"),
        named("an output declaring no Value at all"),
        named("an Fn::Cidr given the block and the count alone"),
    ];
    for row in rows {
        let (status, body) = create_stack(&router, "grammar-stack", row.template, &[]).await;
        let (code, stated) = refusal(&body);
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationError", row.message),
            "case {:?}: expected CreateStack refused with {:?}, got {status} {code:?} {stated:?}",
            row.case,
            row.message
        );
    }
    let (status, body) = call(&router, "DescribeStacks", &[]).await;
    assert!(
        status == 200 && !body.contains("grammar-stack"),
        "case \"a refused grammar writes no stack\": expected no stack, got {status} {body}"
    );
}

/// RULE: a `TemplateURL` past the maximum the model declares for it is refused with the
/// constraint clause quoting the URL the request sent WHOLE — the value echoed is the value the
/// caller sent, which is the one place the refusal reports the offending input back.
#[tokio::test]
async fn a_template_url_past_its_maximum_is_refused_quoting_it_whole() {
    let router = router();
    // `TemplateURL`'s own declared maximum
    // (`smithy_query(query="shape",shape="TemplateURL")` gives `@length(1..5120)`).
    const MAXIMUM: usize = 5120;
    let prefix = "https://s3.amazonaws.com/a-bucket/template.json?pad=";
    for past in [1_usize, 400, 2_000] {
        let url = format!("{prefix}{}", "p".repeat(MAXIMUM + past - prefix.len()));
        let (status, body) = call(&router, "ValidateTemplate", &[member("TemplateURL", &url)]).await;
        let (code, message) = refusal(&body);
        let expected = format!(
            "1 validation error detected: Value '{url}' at 'templateURL' failed to satisfy \
             constraint: Member must have length less than or equal to {MAXIMUM}"
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationError", expected.as_str()),
            "case \"a URL {past} bytes past the maximum\": expected the clause quoting the URL \
             whole, got {status} {code:?} a {}-byte message",
            message.len()
        );
    }
}

/// `ValidateTemplate` over one body.
async fn validate(
    router: &::smithy_server_runtime::MultiServiceRouter,
    template: &str,
) -> (u16, String) {
    call(
        router,
        "ValidateTemplate",
        &[member("TemplateBody", template)],
    )
    .await
}

/// Every row's body is refused 400 `ValidationError` with the row's own sentence, whole.
async fn assert_each_refusal(
    router: &::smithy_server_runtime::MultiServiceRouter,
    rows: &[Refused],
) {
    for row in rows {
        let (status, body) = validate(router, row.template).await;
        let (code, stated) = refusal(&body);
        assert_eq!(
            (status, code.as_str(), stated.as_str()),
            (400, "ValidationError", row.message),
            "case {:?}: expected 400 ValidationError {:?}, got {status} {code:?} {stated:?}",
            row.case,
            row.message
        );
    }
}
