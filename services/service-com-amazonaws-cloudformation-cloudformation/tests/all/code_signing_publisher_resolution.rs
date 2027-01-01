// SPDX-License-Identifier: CC0-1.0

//! How a trusted publisher of an `AWS::Lambda::CodeSigningConfig` is WRITTEN in the template
//! versus whether the configuration deploys.
//!
//! RULE: **a property whose value an intrinsic function produces is judged against the value that
//! function RESOLVES to, so an item of `AllowedPublishers.SigningProfileVersionArns` is admitted
//! when the resolved value is inside the ARN spelling the type's schema publishes and refused when
//! it is not — whichever expression wrote it (a literal, a `Ref` to a stack parameter, an
//! `Fn::Sub`, an `Fn::Join`, an `Fn::GetAtt` reading a sibling resource's live attribute) — and the
//! configuration AWS Lambda then holds carries the RESOLVED publishers, not the expressions.**
//!
//! A resolved value judged as if it were still an expression refuses the deployment AWS completes:
//! a stack whose publisher is read off the signing profile it declares beside the configuration —
//! the only way a template can name a live profile version at all — would roll back, taking the
//! profile with it, so no CloudFormation-managed code signing could be provisioned at all. Judging
//! the expression instead of its value also lets a non-ARN reach AWS Lambda whenever a template
//! hides it behind an intrinsic, which is the same defect in the other direction.
//!
//! The rule is about the VALUE a property carries, so it holds on an UPDATE exactly as on a create:
//! the third case below changes the expression of an already-deployed configuration and asserts the
//! same judgement, and that a refused change leaves the configuration AWS Lambda holds as it was.
//!
//! Three services have to agree, so this suite runs on the same three-service mount its sibling
//! [`crate::code_signing_stack_outputs`] builds — all three on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them — and reads what AWS Lambda holds through that suite's own
//! readers ([`crate::code_signing_stack_outputs::emulator`],
//! [`crate::code_signing_stack_outputs::code_signing_config`],
//! [`crate::code_signing_stack_outputs::listed_configurations`]), so neither suite can drift about
//! which services are there or how the configuration is read back: CloudFormation resolves the
//! template and makes the calls, AWS Signer mints the profile's version ARN, and AWS Lambda mints
//! and holds the configuration. That sibling suite is where the round trip through the stack's
//! `Outputs` and the refusal of a LITERAL outside the spelling live; what this suite adds is the
//! expression each item is sourced from, and the same judgement on an update.
//!
//! The rows differ along that expression form, along whether the value it resolves to is inside the
//! published spelling, along how many items the list carries and along which item is the offending
//! one. Nothing here sleeps for a span the emulator owes: the only wait is
//! [`crate::harness::settled_stack`]'s poll for the stack's settled status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::code_signing_stack_outputs::{
    code_signing_config, emulator, get, listed_configurations,
};
use crate::harness::{
    call, create_stack, envelope_parts, member, reported_failures, settled_stack, xml_blocks,
    xml_text, REGION,
};

/// The logical ids the templates below declare.
const PROFILE: &str = "Profile";
const CSC: &str = "Csc";

/// The parameter every template declares, whose value the expression forms below read.
const PUBLISHER_PARAMETER: &str = "Publisher";

/// The signing platform the declared profile is created on: the one AWS Signer publishes for
/// signing a Lambda deployment package.
const PLATFORM: &str = "AWSLambda-SHA384-ECDSA";

/// The name the declared profile is created under, so a case that reads the profile's live version
/// ARN back out of AWS Signer can address it.
const PROFILE_NAME: &str = "resolved_publisher_profile";

/// The one output every template publishes: the configuration's ARN.
const CSC_ARN_OUT: &str = "CscArnOut";

/// The policy every template declares, so a deployed case's read-back proves the whole declaration
/// reached AWS Lambda and not only its publishers.
const POLICY: &str = "Enforce";

/// The statuses a stack operation settles in, as the wire spells them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";

/// The statuses a resource its provider refused reports, on a create and on an update.
const CREATE_FAILED: &str = "CREATE_FAILED";
const UPDATE_FAILED: &str = "UPDATE_FAILED";

/// The `HandlerErrorCode` a provider files a refusal of the REQUEST it was handed under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// An account id's worth of digits, for the publisher ARNs the cases write out themselves: what
/// such a case states is the SPELLING the schema publishes (`smithy_query(query="shape",
/// shape="SigningProfileVersionArns")` on the AWS Lambda model — the list's member targets `Arn`
/// under `@length(min: 0, max: 10000)` and an `@pattern` whose account segment is `(\d{12})?`), so
/// the digits stand for an account rather than naming one.
const ACCOUNT_DIGITS: &str = "000000000000";

/// The version segment a written-out publisher ARN ends on, in the shape AWS Signer's own
/// `profileVersion` takes.
const VERSION_SEGMENT: &str = "ABCDEFGHIJ";

/// A version ARN written out in that spelling, for the cases that state an item literally or pass
/// one through a parameter.
const WELL_FORMED: &str =
    "arn:aws:signer:us-east-1:000000000000:/signing-profiles/trusted_publisher/ABCDEFGHIJ";

/// A profile name, for the cases whose expression builds an ARN AROUND the parameter rather than
/// taking the parameter as the whole value.
const A_PROFILE_NAME: &str = "trusted_publisher";

/// A parameter value that is no ARN at all.
const NOT_AN_ARN: &str = "not-an-arn-trusted_publisher";

/// The `profileVersionArn` AWS Signer holds for the declared profile — the value an `Fn::GetAtt`
/// case's item resolves to, read from the service that minted it rather than rebuilt here.
async fn live_version_arn(case: &str, router: &MultiServiceRouter) -> String {
    let (status, answered) = get(
        router,
        "signer",
        &format!("/signing-profiles/{PROFILE_NAME}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetSigningProfile({PROFILE_NAME:?}) to resolve the profile the \
         stack created, got {status} {answered}"
    );
    let version_arn = answered["profileVersionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // Never empty: an empty expectation compared against an empty answer would let a case that
    // reads this value pass without the profile's version having been published at all.
    assert!(
        version_arn.starts_with("arn:aws:signer:"),
        "case {case:?}: expected AWS Signer to report the profile's version ARN, got \
         {version_arn:?} in {answered}"
    );
    version_arn
}

/// The publishers one configuration trusts, in the order AWS Lambda reports them.
fn publishers_of(config: &Value) -> Vec<String> {
    config["AllowedPublishers"]["SigningProfileVersionArns"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

/// How one publisher item is WRITTEN in the template.
#[derive(Debug, Clone, Copy)]
enum Source {
    /// The value itself, written in the template.
    Literal(&'static str),
    /// `{"Ref": "Publisher"}` — the stack parameter's value, whatever the caller passed.
    Parameter,
    /// `{"Fn::Sub": "arn:…/${Publisher}/…"}` — an ARN built AROUND the parameter's value.
    Substituted,
    /// `{"Fn::Join": ["-", [<segments>, {"Ref": "Publisher"}]]}` — the segments and the
    /// parameter's value joined on `-`.
    Joined(&'static [&'static str]),
    /// `{"Fn::GetAtt": ["Profile", "ProfileVersionArn"]}`, written as a list or in the dotted short
    /// form — the live version ARN of the profile the same template declares.
    VersionArn { dotted: bool },
}

impl Source {
    /// The expression the template carries for this item.
    fn expression(self) -> Value {
        match self {
            Self::Literal(value) => json!(value),
            Self::Parameter => json!({ "Ref": PUBLISHER_PARAMETER }),
            Self::Substituted => json!({
                "Fn::Sub": format!(
                    "arn:aws:signer:{REGION}:{ACCOUNT_DIGITS}:/signing-profiles/\
                     ${{{PUBLISHER_PARAMETER}}}/{VERSION_SEGMENT}"
                )
            }),
            Self::Joined(segments) => {
                let mut parts: Vec<Value> = segments.iter().map(|part| json!(part)).collect();
                parts.push(json!({ "Ref": PUBLISHER_PARAMETER }));
                json!({ "Fn::Join": ["-", parts] })
            }
            Self::VersionArn { dotted: true } => {
                json!({ "Fn::GetAtt": format!("{PROFILE}.ProfileVersionArn") })
            }
            Self::VersionArn { dotted: false } => {
                json!({ "Fn::GetAtt": [PROFILE, "ProfileVersionArn"] })
            }
        }
    }

    /// The value that expression resolves to, given the parameter the case passes and the version
    /// ARN AWS Signer minted for the declared profile.
    fn resolves_to(self, parameter: &str, version_arn: &str) -> String {
        match self {
            Self::Literal(value) => value.to_string(),
            Self::Parameter => parameter.to_string(),
            Self::Substituted => format!(
                "arn:aws:signer:{REGION}:{ACCOUNT_DIGITS}:/signing-profiles/{parameter}/\
                 {VERSION_SEGMENT}"
            ),
            Self::Joined(segments) => {
                let mut parts: Vec<&str> = segments.to_vec();
                parts.push(parameter);
                parts.join("-")
            }
            Self::VersionArn { .. } => version_arn.to_string(),
        }
    }
}

/// What every item of one declaration resolves to.
fn resolved(publishers: &[Source], parameter: &str, version_arn: &str) -> Vec<String> {
    publishers
        .iter()
        .map(|source| source.resolves_to(parameter, version_arn))
        .collect()
}

/// One row: the publisher items a template declares, the parameter its expressions read, and what
/// the deployment must do with them.
struct Row {
    case: &'static str,
    /// The items of `AllowedPublishers.SigningProfileVersionArns`, in declaration order.
    publishers: &'static [Source],
    /// The value the stack is created with for [`PUBLISHER_PARAMETER`].
    parameter: &'static str,
    /// The JSON pointer the validator's sentence must name, or `None` for a declaration whose
    /// resolved items the published spelling admits — which must deploy.
    pointer: Option<&'static str>,
}

const ROWS: &[Row] = &[
    // The expression forms whose RESOLVED value is inside the spelling: each deploys, and the
    // publisher AWS Lambda ends up holding is that resolved value.
    Row {
        case: "the item is the live version ARN of the profile the template declares beside it",
        publishers: &[Source::VersionArn { dotted: false }],
        parameter: A_PROFILE_NAME,
        pointer: None,
    },
    Row {
        case: "the same read written in the dotted short form",
        publishers: &[Source::VersionArn { dotted: true }],
        parameter: A_PROFILE_NAME,
        pointer: None,
    },
    Row {
        case: "the item is a Ref to a stack parameter carrying a version ARN",
        publishers: &[Source::Parameter],
        parameter: WELL_FORMED,
        pointer: None,
    },
    Row {
        case: "Fn::Sub builds the ARN around the parameter's profile name",
        publishers: &[Source::Substituted],
        parameter: A_PROFILE_NAME,
        pointer: None,
    },
    Row {
        case: "two items: the declared profile's live version ARN and a literal one",
        publishers: &[
            Source::VersionArn { dotted: false },
            Source::Literal(WELL_FORMED),
        ],
        parameter: A_PROFILE_NAME,
        pointer: None,
    },
    // ...and the same expression forms resolving to a value the spelling does NOT admit: each is
    // refused at the offending ITEM's own pointer, and nothing is created.
    Row {
        case: "a Ref to a parameter carrying no ARN at all",
        publishers: &[Source::Parameter],
        parameter: NOT_AN_ARN,
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
    Row {
        case: "Fn::Join joins the parameter into a value that is no ARN",
        publishers: &[Source::Joined(&["not", "an", "arn"])],
        parameter: A_PROFILE_NAME,
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
    Row {
        case: "the SECOND item is the Ref that resolves outside the spelling",
        publishers: &[Source::VersionArn { dotted: false }, Source::Parameter],
        parameter: NOT_AN_ARN,
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/1"),
    },
    Row {
        case: "the FIRST item opens as an ARN but carries too few segments, beside a Ref the \
               spelling admits",
        publishers: &[Source::Literal("arn:aws:signer"), Source::Parameter],
        parameter: WELL_FORMED,
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
];

/// The template that declares `publishers`: the signing profile an `Fn::GetAtt` item reads, the
/// configuration whose publishers the case writes, and the configuration's ARN as the one output.
fn template_of(publishers: &[Source]) -> String {
    let declared: Vec<Value> = publishers.iter().map(|source| source.expression()).collect();
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": { PUBLISHER_PARAMETER: { "Type": "String" } },
        "Resources": {
            PROFILE: {
                "Type": "AWS::Signer::SigningProfile",
                "Properties": { "ProfileName": PROFILE_NAME, "PlatformId": PLATFORM },
            },
            CSC: {
                "Type": "AWS::Lambda::CodeSigningConfig",
                "Properties": {
                    "AllowedPublishers": { "SigningProfileVersionArns": declared },
                    "CodeSigningPolicies": { "UntrustedArtifactOnDeployment": POLICY },
                },
            },
        },
        "Outputs": { CSC_ARN_OUT: { "Value": { "Ref": CSC } } },
    })
    .to_string()
}

/// The `OutputValue` of `key` on a settled stack's `DescribeStacks` body.
fn output(case: &str, described: &str, key: &str) -> String {
    let block = xml_blocks(described, "Outputs")
        .into_iter()
        .next()
        .unwrap_or_default();
    let found = xml_blocks(&block, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "OutputKey").as_deref() == Some(key))
        .and_then(|entry| xml_text(&entry, "OutputValue"));
    match found {
        Some(value) => value,
        None => panic!("case {case:?}: expected the stack to publish {key:?}, got {described}"),
    }
}

/// The parameter members one deployment passes.
fn parameter_members(parameter: &str) -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", PUBLISHER_PARAMETER),
        member("Parameters.member.1.ParameterValue", parameter),
    ]
}

/// Deploy one declaration as `stack` and answer the settled stack's `DescribeStacks` body.
async fn deploy(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    publishers: &[Source],
    parameter: &str,
) -> String {
    let (status, answered) = create_stack(
        router,
        stack,
        &template_of(publishers),
        &parameter_members(parameter),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStack to be accepted, got {status} {answered}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// Hand `stack` a changed declaration and answer the settled stack's `DescribeStacks` body.
async fn redeploy(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    publishers: &[Source],
    parameter: &str,
) -> String {
    let mut members = vec![
        member("StackName", stack),
        member("TemplateBody", &template_of(publishers)),
    ];
    members.extend(parameter_members(parameter));
    let (status, answered) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {status} {answered}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// The reasons the resources of `stack` whose `LogicalResourceId` is the configuration failed with,
/// under `status`.
async fn refusals_of_the_configuration(
    router: &MultiServiceRouter,
    stack: &str,
    status: &str,
) -> Vec<String> {
    reported_failures(router, REGION, stack)
        .await
        .into_iter()
        .filter(|(logical, reported, _)| logical == CSC && reported == status)
        .map(|(_, _, reason)| reason)
        .collect()
}

/// The sentence the schema validator words for an item outside the published spelling.
fn validation_message(pointer: &str) -> String {
    format!(
        "Model validation failed ({pointer}: failed validation constraint for keyword [pattern])"
    )
}

/// Hold one refusal to the validator's own sentence at the offending item's pointer, filed under
/// the class a provider reports a refused REQUEST as.
fn assert_refusal(case: &str, reasons: &[String], status: &str, pointer: &str) {
    assert_eq!(
        reasons.len(),
        1,
        "case {case:?}: expected exactly one {status} event for {CSC}, got {reasons:?}"
    );
    let (message, _, class) = envelope_parts(case, &reasons[0]);
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the {INVALID_REQUEST} class, got {:?}",
        reasons[0]
    );
    let expected = validation_message(pointer);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// The RULE for a declaration whose items resolve INSIDE the published spelling: the stack
/// completes and AWS Lambda holds the configuration with the RESOLVED publishers.
#[tokio::test]
async fn a_publisher_an_expression_resolves_into_the_spelling_is_deployed() {
    for (index, row) in ROWS.iter().enumerate() {
        if row.pointer.is_some() {
            continue;
        }
        let router = emulator();
        let case = row.case;
        let stack = format!("resolved-publisher-{index}");
        let described = deploy(case, &router, &stack, row.publishers, row.parameter).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        if settled != CREATE_COMPLETE {
            let failures = reported_failures(&router, REGION, &stack).await;
            panic!(
                "case {case:?}: expected {stack:?} to settle at {CREATE_COMPLETE}, got \
                 {settled:?}; the failures it reported: {failures:?}"
            );
        }

        // What the items resolved to: the live version ARN comes from AWS Signer, which minted it.
        let version_arn = live_version_arn(case, &router).await;
        let expected = resolved(row.publishers, row.parameter, &version_arn);

        let config_arn = output(case, &described, CSC_ARN_OUT);
        let config = code_signing_config(case, &router, &config_arn).await;
        assert_eq!(
            publishers_of(&config),
            expected,
            "case {case:?}: expected AWS Lambda to hold the publishers the template's expressions \
             resolved to, got {config}"
        );
        assert_eq!(
            config["CodeSigningPolicies"]["UntrustedArtifactOnDeployment"].as_str(),
            Some(POLICY),
            "case {case:?}: expected the declared policy, got {config}"
        );
        let listed = listed_configurations(case, &router).await;
        assert!(
            listed.contains(&config_arn),
            "case {case:?}: expected AWS Lambda to list {config_arn:?}, it lists {listed:?}"
        );
    }
}

/// The RULE for a declaration whose resolved item is OUTSIDE it: the configuration's own resource
/// fails with the schema validator's sentence at that item's pointer, the stack rolls back, and AWS
/// Lambda holds nothing.
#[tokio::test]
async fn a_publisher_an_expression_resolves_outside_the_spelling_is_refused() {
    for (index, row) in ROWS.iter().enumerate() {
        let Some(pointer) = row.pointer else { continue };
        let router = emulator();
        let case = row.case;
        let stack = format!("unresolved-publisher-{index}");
        let described = deploy(case, &router, &stack, row.publishers, row.parameter).await;
        assert_eq!(
            xml_text(&described, "StackStatus").unwrap_or_default(),
            ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused stack to roll back, got {described}"
        );

        let reasons = refusals_of_the_configuration(&router, &stack, CREATE_FAILED).await;
        assert_refusal(case, &reasons, CREATE_FAILED, pointer);

        // The visible effect of the rollback: nothing was created, so AWS Lambda holds no code
        // signing configuration at all.
        let listed = listed_configurations(case, &router).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the rolled-back stack to leave no code signing \
             configuration, AWS Lambda lists {listed:?}"
        );
    }
}

/// The same RULE on an UPDATE: a changed declaration whose items resolve inside the spelling is
/// applied to the configuration the stack already created, and one whose item resolves outside it
/// is refused the same way — leaving the publishers AWS Lambda held before the change.
#[tokio::test]
async fn a_changed_publisher_is_judged_by_what_it_resolves_to_as_well() {
    let router = emulator();
    let case = "an update changes the expression the one publisher is written as";
    let stack = "changed-publisher";

    let described = deploy(
        case,
        &router,
        stack,
        &[Source::VersionArn { dotted: false }],
        A_PROFILE_NAME,
    )
    .await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        CREATE_COMPLETE,
        "case {case:?}: expected the first deployment to complete, got {described}"
    );
    let config_arn = output(case, &described, CSC_ARN_OUT);
    let version_arn = live_version_arn(case, &router).await;

    // A changed declaration the spelling admits is APPLIED to the configuration the stack holds.
    let changed = &[Source::VersionArn { dotted: false }, Source::Parameter];
    let described = redeploy(case, &router, stack, changed, WELL_FORMED).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        UPDATE_COMPLETE,
        "case {case:?}: expected the changed declaration to be applied, got {described}; the \
         failures it reported: {:?}",
        reported_failures(&router, REGION, stack).await
    );
    let applied = resolved(changed, WELL_FORMED, &version_arn);
    let config = code_signing_config(case, &router, &config_arn).await;
    assert_eq!(
        publishers_of(&config),
        applied,
        "case {case:?}: expected the update to apply the publishers the changed expressions \
         resolved to, got {config}"
    );

    // ...and one whose resolved item is outside it is refused, leaving those publishers in place.
    let refused_case = "an update whose changed expression resolves outside the spelling";
    let refused = &[Source::Parameter, Source::Literal(WELL_FORMED)];
    let described = redeploy(refused_case, &router, stack, refused, NOT_AN_ARN).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        UPDATE_ROLLBACK_COMPLETE,
        "case {refused_case:?}: expected the refused change to roll back, got {described}"
    );
    let reasons = refusals_of_the_configuration(&router, stack, UPDATE_FAILED).await;
    assert_refusal(
        refused_case,
        &reasons,
        UPDATE_FAILED,
        "#/AllowedPublishers/SigningProfileVersionArns/0",
    );
    let config = code_signing_config(refused_case, &router, &config_arn).await;
    assert_eq!(
        publishers_of(&config),
        applied,
        "case {refused_case:?}: expected the refused change to leave the publishers the last \
         applied declaration resolved to, got {config}"
    );
}
