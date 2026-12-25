// SPDX-License-Identifier: CC0-1.0

//! How a template's own DECLARATIONS have to be spelled, end to end over the awsQuery wire.
//!
//! These are template-FORMAT rules: each is decided from the submitted document alone, before
//! anything is resolved and before anything is deployed, so the operation that only VALIDATES
//! a body gives the same verdict as the ones that submit it for deployment. Four rules, each
//! asserted over a table whose rows differ along what the rule generalises over:
//!
//! * **A declared parameter `Type` is one of the published parameter types**: `String`,
//!   `Number`, `List<Number>`, `CommaDelimitedList`, the AWS-specific parameter types and the
//!   SSM parameter types. Any other type names nothing CloudFormation could read a value as,
//!   so the declaration is refused naming the type AS THE TEMPLATE DECLARED IT. The rows
//!   differ along the form of the type (a scalar one, a `List<…>`, an AWS-specific one, an
//!   SSM-typed one) and along how a refused one misses (wrong case, a `List<…>` of a type the
//!   list form is not published for, a misspelled AWS-specific type).
//! * **A parameter's `AllowedValues` is an array**: a declaration stating it as anything else
//!   states no allowed values at all. The rows differ along the spelling it states instead.
//! * **The `Mappings` section names and nests its entries the way the format fixes**: a
//!   mapping's NAME is alphanumeric, and the section, its members and their own top-level keys
//!   are each a map — the refusal naming the KEY that holds no map, at whichever of the two
//!   levels it sits, in the order the body declares those keys. The rows differ along the
//!   level the mistake sits at and along the character a name carries.
//! * **An `Fn::Sub` variable name carries only the characters a variable name may**:
//!   alphanumerics, `_`, `.` and `:`. The rows differ along the character and along where in
//!   the `${…}` it sits, and the rule is asked BEFORE what the variable refers to is — a
//!   dotted reference whose own spelling is wrong is refused for the spelling, not for the
//!   resource attribute it fails to name.
//! * **An intrinsic given arguments it does not take is refused in that function's own fixed
//!   sentence**, whose whole text names the parameters that function takes. The rows differ
//!   along how many arguments are given, along the spelling (a list, a scalar) and along the
//!   function, since no function borrows another's wording.
//!
//! Beside them: the sentence a request naming NO source for its template is refused with is
//! the service's one sentence for that condition, whichever operation's input carries the
//! `TemplateBody`/`TemplateURL` pair.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// A `Resources` section every row carries, so no row is refused for declaring none.
fn one_topic() -> serde_json::Value {
    json!({"Topic": {"Type": "AWS::SNS::Topic"}})
}

/// The `<Message>` of a refusal, or the whole body when it is no refusal.
fn message(body: &str) -> String {
    xml_text(body, "Message").unwrap_or_else(|| body.to_string())
}

/// `ValidateTemplate` over the body a row carries.
async fn validate(router: &MultiServiceRouter, template: &str) -> (u16, String) {
    call(
        router,
        "ValidateTemplate",
        &[member("TemplateBody", template)],
    )
    .await
}

/// Assert that every operation reading a body gives `expected` for `template`: the one that
/// VALIDATES it and the one that SUBMITS it for deployment, since a template-format rule is
/// decided from the document rather than from what the operation does with it.
///
/// `expected` is `None` for a template the format admits, which both operations must accept.
async fn each_reader_answers(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    expected: Option<&str>,
) {
    let (status, body) = validate(router, template).await;
    match expected {
        Some(expected) => {
            assert_eq!(
                status, 400,
                "case \"ValidateTemplate\" {case:?}: expected the body refused, got {status} \
                 {body}"
            );
            assert_eq!(
                xml_text(&body, "Code").as_deref(),
                Some("ValidationError"),
                "case \"ValidateTemplate\" {case:?}: expected a ValidationError, got {body}"
            );
            let reported = message(&body);
            assert_eq!(
                reported, expected,
                "case \"ValidateTemplate\" {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
        None => assert_eq!(
            status, 200,
            "case \"ValidateTemplate\" {case:?}: expected the body read, got {status} {body}"
        ),
    }
    let Some(expected) = expected else {
        // A template the format admits is left to the suites that assert what a DEPLOYMENT
        // then does with it: nothing here waits for a stack to settle.
        return;
    };
    let (status, body) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        status, 400,
        "case \"CreateStack\" {case:?}: expected the body refused, got {status} {body}"
    );
    let reported = message(&body);
    assert_eq!(
        reported, expected,
        "case \"CreateStack\" {case:?}: expected {expected:?}, got {reported:?}"
    );
}

// ---------------------------------------------------------------------------
// The Type a parameter is declared with
// ---------------------------------------------------------------------------

/// One row of the parameter-type table: the `Type` a declaration states, and whether the
/// service publishes it.
struct TypeRow {
    case: &'static str,
    declared: &'static str,
    published: bool,
}

/// Every form the published catalogues come in, and the near misses that are no type at all.
///
/// Source: the `Parameters` section's own `Type` member ("String, Number, List<Number>,
/// CommaDelimitedList, AWS-specific parameter types, SSM parameter types"), with the
/// AWS-specific and SSM entries taken from the two lists that publish them.
fn type_rows() -> Vec<TypeRow> {
    vec![
        TypeRow {
            case: "a literal string",
            declared: "String",
            published: true,
        },
        TypeRow {
            case: "a number",
            declared: "Number",
            published: true,
        },
        TypeRow {
            case: "an array of numbers",
            declared: "List<Number>",
            published: true,
        },
        TypeRow {
            case: "a comma-delimited list",
            declared: "CommaDelimitedList",
            published: true,
        },
        TypeRow {
            case: "an AWS-specific type",
            declared: "AWS::EC2::VPC::Id",
            published: true,
        },
        // An entry of the catalogue whose resource another service owns.
        TypeRow {
            case: "a hosted zone id",
            declared: "AWS::Route53::HostedZone::Id",
            published: true,
        },
        TypeRow {
            case: "an array of an AWS-specific type",
            declared: "List<AWS::EC2::Subnet::Id>",
            published: true,
        },
        TypeRow {
            case: "a parameter store key",
            declared: "AWS::SSM::Parameter::Name",
            published: true,
        },
        TypeRow {
            case: "a value read out of Parameter Store",
            declared: "AWS::SSM::Parameter::Value<String>",
            published: true,
        },
        TypeRow {
            case: "an array of strings read out of Parameter Store",
            declared: "AWS::SSM::Parameter::Value<List<String>>",
            published: true,
        },
        // The near misses: the published spelling in another case, the array of strings the
        // published list spells `CommaDelimitedList`, a misspelled AWS-specific type, and a
        // type of a service the catalogue does not carry.
        TypeRow {
            case: "a lower-case string",
            declared: "string",
            published: false,
        },
        TypeRow {
            case: "an array of strings",
            declared: "List<String>",
            published: false,
        },
        TypeRow {
            case: "a misspelled AWS-specific type",
            declared: "AWS::EC2::Vpc::Id",
            published: false,
        },
        TypeRow {
            case: "a resource type that is no parameter type",
            declared: "AWS::S3::Bucket",
            published: false,
        },
        TypeRow {
            case: "an inner type the SSM list does not carry",
            declared: "AWS::SSM::Parameter::Value<Number>",
            published: false,
        },
    ]
}

#[tokio::test]
async fn a_declared_parameter_type_is_one_the_service_publishes() {
    let router = router();
    for (index, row) in type_rows().into_iter().enumerate() {
        let template = json!({
            "Parameters": {"Declared": {"Type": row.declared}},
            "Resources": one_topic()
        })
        .to_string();
        let expected = (!row.published).then(|| {
            format!(
                "Template format error: Unrecognized parameter type: {}",
                row.declared
            )
        });
        each_reader_answers(
            &router,
            row.case,
            &format!("declared-type-{index}"),
            &template,
            expected.as_deref(),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// How AllowedValues is spelled
// ---------------------------------------------------------------------------

/// The one sentence the service refuses that member's other spellings with: fixed text,
/// naming the member rather than the declaration.
const ALLOWED_VALUES_NOT_A_LIST: &str =
    "Template format error: Every AllowedValues member must be a list.";

#[tokio::test]
async fn a_declarations_allowed_values_is_an_array() {
    let router = router();
    let rows: Vec<(&str, serde_json::Value, bool)> = vec![
        ("an array of values", json!(["dev", "prod"]), true),
        ("an array of one value", json!(["prod"]), true),
        ("an empty array", json!([]), true),
        ("a scalar value", json!("prod"), false),
        ("a number", json!(7), false),
        ("a mapping of values", json!({"first": "prod"}), false),
    ];
    for (index, (case, stated, a_list)) in rows.into_iter().enumerate() {
        let template = json!({
            "Parameters": {"Stage": {"Type": "String", "AllowedValues": stated}},
            "Resources": one_topic()
        })
        .to_string();
        each_reader_answers(
            &router,
            case,
            &format!("allowed-values-{index}"),
            &template,
            (!a_list).then_some(ALLOWED_VALUES_NOT_A_LIST),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// How the Mappings section names and nests its entries
// ---------------------------------------------------------------------------

/// One row of the Mappings table: the section a template declares, and the sentence every
/// reader of the body answers with (`None` for a section the format admits).
struct MappingsRow {
    case: &'static str,
    mappings: serde_json::Value,
    expected: Option<String>,
}

/// How the service refuses a key of the section that holds no map, at either level.
fn not_a_map(name: &str) -> Option<String> {
    Some(format!(
        "Template format error: Every Mappings member {name} must be a map"
    ))
}

/// How the service refuses a mapping NAME that is not alphanumeric.
fn non_alphanumeric(name: &str) -> Option<String> {
    Some(format!(
        "Template format error: Mappings name '{name}' is non alphanumeric."
    ))
}

fn mappings_rows() -> Vec<MappingsRow> {
    vec![
        MappingsRow {
            case: "a name carrying a hyphen",
            mappings: json!({"Region-Map": {"prod": {"Size": "large"}}}),
            expected: non_alphanumeric("Region-Map"),
        },
        MappingsRow {
            case: "a name carrying an underscore",
            mappings: json!({"Region_Map": {"prod": {"Size": "large"}}}),
            expected: non_alphanumeric("Region_Map"),
        },
        MappingsRow {
            case: "a name carrying a period",
            mappings: json!({"Region.Map": {"prod": {"Size": "large"}}}),
            expected: non_alphanumeric("Region.Map"),
        },
        MappingsRow {
            // The NAME is what the rule is about: the KEYS a mapping holds are the author's
            // own strings, and a Region name full of hyphens is what such a key usually is.
            case: "an alphanumeric name over keys carrying hyphens",
            mappings: json!({"RegionMap": {"us-east-1": {"Account": "111111111111"}}}),
            expected: None,
        },
        MappingsRow {
            case: "a member stated as a scalar",
            mappings: json!({"StageConfig": "alpha"}),
            expected: not_a_map("StageConfig"),
        },
        MappingsRow {
            // The member IS a map, so the key that holds no map is the one named — not the
            // member that holds it.
            case: "a top-level key holding a scalar",
            mappings: json!({"StageConfig": {"alpha": "small"}}),
            expected: not_a_map("alpha"),
        },
        MappingsRow {
            case: "a top-level key holding a list",
            mappings: json!({"StageConfig": {"alpha": ["small"]}}),
            expected: not_a_map("alpha"),
        },
        MappingsRow {
            // Two keys hold no map: the one the BODY declares first is reported, which is not
            // the first in name order.
            case: "two top-level keys holding no map, declared out of name order",
            mappings: json!({"StageConfig": {"zeta": "small", "alpha": "large"}}),
            expected: not_a_map("zeta"),
        },
        MappingsRow {
            case: "the second member's key, the first member being well formed",
            mappings: json!({"Sizes": {"small": {"Type": "t3.micro"}},
                             "StageConfig": {"alpha": "small"}}),
            expected: not_a_map("alpha"),
        },
        MappingsRow {
            case: "a well-formed section of two maps",
            mappings: json!({"Sizes": {"small": {"Type": "t3.micro"}},
                             "StageConfig": {"alpha": {"Size": "small"}}}),
            expected: None,
        },
    ]
}

#[tokio::test]
async fn the_mappings_section_names_and_nests_its_entries_as_the_format_fixes() {
    let router = router();
    for (index, row) in mappings_rows().into_iter().enumerate() {
        let template = json!({"Mappings": row.mappings, "Resources": one_topic()}).to_string();
        each_reader_answers(
            &router,
            row.case,
            &format!("mappings-spelling-{index}"),
            &template,
            row.expected.as_deref(),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// The characters an Fn::Sub variable name carries
// ---------------------------------------------------------------------------

/// The one sentence the service refuses a badly spelled variable with: fixed text, naming the
/// characters a name may carry.
const VARIABLE_CHARACTERS: &str = "Template error: variable names in Fn::Sub syntax must \
                                   contain only alphanumeric characters, underscores, \
                                   periods, and colons";

#[tokio::test]
async fn an_fn_sub_variable_name_carries_only_the_characters_a_name_may() {
    let router = router();
    // Each row's argument is read in a template that declares the names a well-spelled
    // variable could refer to, so a row is refused for the SPELLING and nothing else.
    let rows: Vec<(&str, serde_json::Value, Option<&str>)> = vec![
        ("a bare name of a declared parameter", json!("${Stage}"), None),
        ("an attribute of a declared resource", json!("${Topic.Arn}"), None),
        (
            "a pseudo parameter, whose name carries colons",
            json!("${AWS::Region}"),
            None,
        ),
        // A name the substitution's own variable map supplies is a name the SOURCE spells, so
        // it is held to the same characters — and the underscore is one of them.
        (
            "a supplied name carrying an underscore",
            json!(["${Stage_Name}", {"Stage_Name": "prod"}]),
            None,
        ),
        // "To write a dollar sign and curly braces so that it isn't interpreted": the escape
        // names no variable at all, so its text is not held to the rule.
        (
            "the literal escape, which names no variable",
            json!("${!Not-A-Variable}"),
            None,
        ),
        ("text outside the braces carrying a hyphen", json!("${Stage}-suffix"), None),
        ("a bare name carrying a hyphen", json!("${my-stage}"), Some(VARIABLE_CHARACTERS)),
        ("a bare name carrying a space", json!("${my stage}"), Some(VARIABLE_CHARACTERS)),
        ("a bare name carrying a slash", json!("${my/stage}"), Some(VARIABLE_CHARACTERS)),
        // A map key cannot rescue a name the source string may not spell.
        (
            "a supplied name carrying a hyphen",
            json!(["${my-stage}", {"my-stage": "prod"}]),
            Some(VARIABLE_CHARACTERS),
        ),
        // The recorded shape of the mistake: a DOTTED reference whose middle segment is a
        // Region name. The spelling is answered before what the reference reads is, so this
        // is not reported as a resource attribute the template does not declare.
        (
            "a dotted reference whose segment carries hyphens",
            json!("${RegionMap.us-east-1.Account}"),
            Some(VARIABLE_CHARACTERS),
        ),
        (
            "a dotted reference whose first segment carries a hyphen",
            json!("${my-topic.Arn}"),
            Some(VARIABLE_CHARACTERS),
        ),
    ];
    for (index, (case, argument, expected)) in rows.into_iter().enumerate() {
        let template = json!({
            "Parameters": {"Stage": {"Type": "String", "Default": "prod"}},
            "Resources": {"Topic": {"Type": "AWS::SNS::Topic",
                                    "Properties": {"DisplayName": {"Fn::Sub": argument}}}}
        })
        .to_string();
        each_reader_answers(
            &router,
            case,
            &format!("sub-variable-{index}"),
            &template,
            expected,
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// The sentence an intrinsic given the wrong arguments is refused with
// ---------------------------------------------------------------------------

/// One row of the arity table: a template whose intrinsic is given arguments it does not take,
/// and the WHOLE sentence the service refuses it with.
///
/// Each sentence is fixed text naming that function's own parameters, so nothing of the
/// template reaches it: a row that re-words one must fail.
struct ArityRow {
    case: &'static str,
    template: &'static str,
    expected: &'static str,
}

fn arity_rows() -> Vec<ArityRow> {
    vec![
        ArityRow {
            case: "an Fn::FindInMap given two parameters",
            template: r#"{"Mappings":{"Sizes":{"small":{"Type":"t3.micro"}}},
                          "Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},
                          "Outputs":{"V":{"Value":{"Fn::FindInMap":["Sizes","small"]}}}}"#,
            expected: "Template error: every Fn::FindInMap object requires three parameters, \
                       the map name, map key and the attribute for return value",
        },
        ArityRow {
            case: "an Fn::FindInMap given one parameter",
            template: r#"{"Mappings":{"Sizes":{"small":{"Type":"t3.micro"}}},
                          "Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},
                          "Outputs":{"V":{"Value":{"Fn::FindInMap":["Sizes"]}}}}"#,
            expected: "Template error: every Fn::FindInMap object requires three parameters, \
                       the map name, map key and the attribute for return value",
        },
        ArityRow {
            case: "an Fn::FindInMap given a scalar instead of a list",
            template: r#"{"Mappings":{"Sizes":{"small":{"Type":"t3.micro"}}},
                          "Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},
                          "Outputs":{"V":{"Value":{"Fn::FindInMap":"Sizes"}}}}"#,
            expected: "Template error: every Fn::FindInMap object requires three parameters, \
                       the map name, map key and the attribute for return value",
        },
        // The sibling function whose own sentence names its own parameters, so neither
        // borrows the other's wording.
        ArityRow {
            case: "an Fn::If given two parameters",
            template: r#"{"Conditions":{"IsProd":{"Fn::Equals":["a","a"]}},
                          "Resources":{"Topic":{"Type":"AWS::SNS::Topic"}},
                          "Outputs":{"V":{"Value":{"Fn::If":["IsProd","yes"]}}}}"#,
            expected: "Template error: every Fn::If object requires three parameters, the \
                       condition name and the values to return when it holds and when it does \
                       not",
        },
    ]
}

#[tokio::test]
async fn an_intrinsic_given_the_wrong_arguments_is_refused_in_its_own_sentence() {
    let router = router();
    for (index, row) in arity_rows().into_iter().enumerate() {
        each_reader_answers(
            &router,
            row.case,
            &format!("arity-{index}"),
            row.template,
            Some(row.expected),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// The sentence a request naming no template source is refused with
// ---------------------------------------------------------------------------

/// The service's one sentence for a request that names no source for its template, spelled out
/// here rather than read from the crate: the sentence IS the requirement, so a reworded one
/// must fail this suite.
const NO_TEMPLATE_SOURCE: &str = "Either Template URL or Template Body must be specified.";

#[tokio::test]
async fn a_request_naming_no_template_source_is_refused_in_one_wording() {
    let router = router();
    // Every operation whose input carries the TemplateBody/TemplateURL pair, with whatever
    // else it needs to reach the rule.
    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        ("ValidateTemplate", vec![]),
        ("EstimateTemplateCost", vec![]),
        ("CreateStack", vec![member("StackName", "no-source-stack")]),
        (
            "CreateStackSet",
            vec![member("StackSetName", "no-source-set")],
        ),
    ];
    for (action, members) in rows {
        let (status, body) = call(&router, action, &members).await;
        assert_eq!(
            status, 400,
            "case {action:?}: expected the request refused, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some("ValidationError"),
            "case {action:?}: expected a ValidationError, got {body}"
        );
        let reported = message(&body);
        assert_eq!(
            reported, NO_TEMPLATE_SOURCE,
            "case {action:?}: expected {NO_TEMPLATE_SOURCE:?}, got {reported:?}"
        );
    }
}
