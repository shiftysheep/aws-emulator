// SPDX-License-Identifier: CC0-1.0

//! What a client reads back from a stack that deploys CODE SIGNING — an
//! `AWS::Signer::SigningProfile` and the `AWS::Lambda::CodeSigningConfig` that trusts its
//! versions — and what such a stack does with a publisher that is no ARN.
//!
//! RULE 1: **a declared resource of a type this emulator provisions is created through the OWNING
//! service's own API, so every value the stack publishes for it — the physical id a `Ref` resolves
//! to and each attribute an `Fn::GetAtt` names — is the identifier that service holds, and
//! `DescribeStacks` reports one `Output` per declared output carrying its `OutputKey` AND the
//! `OutputValue` that expression resolved to.** An entry with a key and no value is not a value a
//! client can route around: the standard `{o["OutputKey"]: o["OutputValue"]}` read of a deployed
//! stack raises on it, so nothing downstream of the deploy can be wired up at all.
//!
//! RULE 2: **a resource provider validates the MODEL it was handed against its type's schema
//! before it calls anybody, so a publisher outside the ARN spelling that schema publishes fails
//! the resource with the schema validator's own sentence at the offending item's JSON pointer —
//! the stack rolls back and NOTHING is created — while a declaration whose publishers that
//! spelling admits is deployed.** The refusal is selective: it is about the value, not the type.
//!
//! Three services have to agree for either rule to hold, so this suite mounts all three on ONE
//! engine exactly as `core/router/src/lib.rs` mounts them, as [`crate::acm_acme_resource_types`]
//! mounts the service that owns its declared types: CloudFormation makes the calls and resolves
//! the outputs, AWS Signer mints the profile's version and the ARN that carries it, and AWS Lambda
//! mints the configuration's `csc-` id and the ARN around it. Every identifier asserted on is one
//! of those services answered with.
//!
//! The rows differ along what each rule generalises over: the code-signing policy the template
//! declares (both modelled values and a template stating none, so AWS Lambda's own default
//! applies), whether the profile's name, a description, tags and a signature validity period are
//! declared, how many signing profiles the publisher list names, and which spelling the
//! `Fn::GetAtt` is written in — and, for the second rule, which ITEM of the publisher list is
//! outside the spelling, how many items the list carries, and the forms a value outside it takes.
//!
//! Nothing here sleeps for a span the emulator owes: the only wait is
//! [`crate::harness::settled_stack`]'s poll for the stack's settled status, under a deadline
//! generous enough that a loaded host cannot decide a row.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    create_stack, envelope_parts, is_a_request_id, reported_failures, settled_stack, xml_blocks,
    xml_text, REGION,
};

/// The logical ids the templates below declare.
const PROFILE: &str = "Profile";
const SECOND_PROFILE: &str = "OtherProfile";
const CSC: &str = "Csc";

/// The signing platform every declared profile is created on: the one AWS Signer publishes for
/// signing a Lambda deployment package.
const PLATFORM: &str = "AWSLambda-SHA384-ECDSA";

/// The output keys the round-trip templates publish.
const PROFILE_REF: &str = "ProfileRefOut";
const PROFILE_NAME: &str = "ProfileNameOut";
const PROFILE_VERSION_ARN: &str = "ProfileVersionArnOut";
const CSC_ARN: &str = "CscArnOut";
const CSC_ID: &str = "CscIdOut";

/// The statuses a stack operation settles in, as the wire spells them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The status a resource its provider refused reports.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `HandlerErrorCode` a provider files a refusal of the REQUEST it was handed under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The policy AWS Lambda applies where a template declares none
/// (`CodeSigningPolicies$UntrustedArtifactOnDeployment`: "Default value: `Warn`").
const DEFAULT_POLICY: &str = "Warn";

/// CloudFormation, which plans and deploys, and the two services that OWN the declared types — on
/// ONE engine.
///
/// Shared with [`crate::code_signing_publisher_resolution`], which asks what the deployment does
/// with the EXPRESSION a publisher is written as: both suites need the same three services on one
/// engine and the same reads of what AWS Lambda ended up holding, so the mount and those reads live
/// here once and cannot drift apart.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_signer_wallabyservice::EmulatedService::new(engine),
    );
    router
}

/// One `restJson1` GET on the front door of `signing_name`, signed for this suite's Region.
pub(crate) async fn get(
    router: &MultiServiceRouter,
    signing_name: &str,
    uri: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// `GetSigningProfile` for `name`, asserted to resolve.
async fn signing_profile(case: &str, router: &MultiServiceRouter, name: &str) -> Value {
    let (status, answered) = get(router, "signer", &format!("/signing-profiles/{name}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetSigningProfile({name:?}) to resolve the profile the stack \
         reported, got {status} {answered}"
    );
    answered
}

/// `GetCodeSigningConfig` for `arn`, asserted to resolve, answered with the configuration itself.
pub(crate) async fn code_signing_config(
    case: &str,
    router: &MultiServiceRouter,
    arn: &str,
) -> Value {
    let (status, answered) = get(
        router,
        "lambda",
        &format!("/2020-04-22/code-signing-configs/{arn}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCodeSigningConfig({arn:?}) to resolve the configuration the \
         stack reported, got {status} {answered}"
    );
    answered["CodeSigningConfig"].clone()
}

/// Every code signing configuration AWS Lambda holds, by ARN.
pub(crate) async fn listed_configurations(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let (status, answered) = get(router, "lambda", "/2020-04-22/code-signing-configs").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListCodeSigningConfigs to answer 200, got {status} {answered}"
    );
    answered["CodeSigningConfigs"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|config| {
            config["CodeSigningConfigArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The `Outputs` of a settled stack as the map a client builds out of them, holding every entry
/// to RULE 1: a key AND a value.
///
/// Read from the `Outputs` block and then per `<member>`, so a key is never paired with another
/// entry's value and an entry carrying a key and NO value comes back as such rather than being
/// dropped — which is the very thing this suite is about.
fn outputs_of(case: &str, described: &str, declared: &[&str]) -> BTreeMap<String, String> {
    let block = xml_blocks(described, "Outputs")
        .into_iter()
        .next()
        .unwrap_or_default();
    let entries: Vec<(Option<String>, Option<String>)> = xml_blocks(&block, "member")
        .iter()
        .map(|member| (xml_text(member, "OutputKey"), xml_text(member, "OutputValue")))
        .collect();
    let valueless: Vec<String> = entries
        .iter()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.clone().unwrap_or_default())
        .collect();
    assert!(
        valueless.is_empty(),
        "case {case:?}: expected every Outputs entry of a {CREATE_COMPLETE} stack to carry its \
         OutputValue, so a client can build {{OutputKey: OutputValue}} over the whole list; \
         {valueless:?} carry none in {described}"
    );
    let built: BTreeMap<String, String> = entries
        .into_iter()
        .filter_map(|(key, value)| Some((key?, value?)))
        .collect();
    let reported: Vec<&str> = built.keys().map(String::as_str).collect();
    let mut expected: Vec<&str> = declared.to_vec();
    expected.sort_unstable();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the stack to report exactly the outputs its template publishes, \
         got {reported:?} in {described}"
    );
    built
}

/// Deploy `template` as `stack` and answer the `DescribeStacks` body of the completed stack,
/// failing with every reason the deployment recorded when it did not complete.
async fn completed_stack(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    template: &str,
) -> String {
    let (status, answered) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStack to be accepted, got {status} {answered}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    if settled != CREATE_COMPLETE {
        let failures = reported_failures(router, REGION, stack).await;
        panic!(
            "case {case:?}: expected {stack:?} to settle at {CREATE_COMPLETE}, got {settled:?}; \
             the failures it reported: {failures:?}; last answer {described}"
        );
    }
    described
}

/// One row of the round-trip table.
struct Row {
    case: &'static str,
    /// The policy the template declares, or `None` for a template that declares none.
    policy: Option<&'static str>,
    /// The description the template declares, or `None`.
    description: Option<&'static str>,
    /// The name the template declares for its first profile, or `None` for a template that names
    /// none — which is created under the identifier CloudFormation computes.
    profile_name: Option<&'static str>,
    /// Whether the profile declares a signature validity period and a tag of its own.
    validity_period: bool,
    tagged: bool,
    /// How many signing profiles the publisher list names.
    publishers: usize,
    /// Whether the `Fn::GetAtt` is written in the dotted short form rather than as a list.
    dotted: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "Enforce, a declared name, described, tagged, a validity period, one publisher",
        policy: Some("Enforce"),
        description: Some("the publishers this account trusts"),
        profile_name: Some("declared_signing_profile"),
        validity_period: true,
        tagged: true,
        publishers: 1,
        dotted: false,
    },
    Row {
        case: "no policy declared, so AWS Lambda's own default applies; nothing else declared",
        policy: None,
        description: None,
        profile_name: None,
        validity_period: false,
        tagged: false,
        publishers: 1,
        dotted: true,
    },
    Row {
        case: "Warn, two publishers, the GetAtt written as a list",
        policy: Some("Warn"),
        description: Some("two trusted publishers"),
        profile_name: None,
        validity_period: false,
        tagged: true,
        publishers: 2,
        dotted: false,
    },
];

/// The `Fn::GetAtt` reading one profile's version ARN, in the spelling the row writes.
fn version_arn_of(logical_id: &str, dotted: bool) -> Value {
    match dotted {
        true => json!({ "Fn::GetAtt": format!("{logical_id}.ProfileVersionArn") }),
        false => json!({ "Fn::GetAtt": [logical_id, "ProfileVersionArn"] }),
    }
}

/// One signing-profile declaration, as the row states it. `name` is the `ProfileName` it asks
/// for, where it asks for one.
fn profile_declaration(row: &Row, name: Option<&str>) -> Value {
    let mut properties = json!({ "PlatformId": PLATFORM });
    if let Some(name) = name {
        properties["ProfileName"] = json!(name);
    }
    if row.validity_period {
        properties["SignatureValidityPeriod"] = json!({ "Type": "DAYS", "Value": 135 });
    }
    if row.tagged {
        properties["Tags"] = json!([{ "Key": "Owner", "Value": "platform" }]);
    }
    json!({ "Type": "AWS::Signer::SigningProfile", "Properties": properties })
}

/// The template one row deploys: its signing profiles, the configuration that trusts their
/// versions, and the five outputs every row publishes.
fn template_of(row: &Row) -> String {
    let logical_ids: Vec<&str> = match row.publishers {
        1 => vec![PROFILE],
        _ => vec![PROFILE, SECOND_PROFILE],
    };
    let mut resources = serde_json::Map::new();
    for logical_id in &logical_ids {
        // Only the FIRST profile takes the declared name: a second one of that name would be a
        // second profile under one name, which AWS Signer refuses.
        let named = row.profile_name.filter(|_| *logical_id == PROFILE);
        resources.insert((*logical_id).to_string(), profile_declaration(row, named));
    }
    let publishers: Vec<Value> = logical_ids
        .iter()
        .map(|logical_id| version_arn_of(logical_id, row.dotted))
        .collect();
    let mut configuration = json!({
        "AllowedPublishers": { "SigningProfileVersionArns": publishers },
    });
    if let Some(policy) = row.policy {
        configuration["CodeSigningPolicies"] = json!({ "UntrustedArtifactOnDeployment": policy });
    }
    if let Some(description) = row.description {
        configuration["Description"] = json!(description);
    }
    resources.insert(
        CSC.to_string(),
        json!({ "Type": "AWS::Lambda::CodeSigningConfig", "Properties": configuration }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": {
            PROFILE_REF: { "Value": { "Ref": PROFILE } },
            PROFILE_NAME: { "Value": { "Fn::GetAtt": [PROFILE, "ProfileName"] } },
            PROFILE_VERSION_ARN: { "Value": version_arn_of(PROFILE, row.dotted) },
            CSC_ARN: { "Value": { "Ref": CSC } },
            CSC_ID: { "Value": { "Fn::GetAtt": [CSC, "CodeSigningConfigId"] } },
        },
    })
    .to_string()
}

/// RULE 1, every row: the stack completes, every declared output carries the value the owning
/// service holds, and both services resolve the identifiers the stack published to the resources
/// the template configured.
#[tokio::test]
async fn a_code_signing_stack_publishes_the_identifiers_its_services_minted() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("code-signing-stack-{index}");
        let described = completed_stack(case, &router, &stack, &template_of(row)).await;

        let outputs = outputs_of(
            case,
            &described,
            &[
                PROFILE_REF,
                PROFILE_NAME,
                PROFILE_VERSION_ARN,
                CSC_ARN,
                CSC_ID,
            ],
        );
        let read = |key: &str| outputs.get(key).cloned().unwrap_or_default();

        // The values the profile's outputs carry are the SIGNING PROFILE's own, as AWS Signer
        // reports them for the name the stack published.
        let profile_name = read(PROFILE_NAME);
        let profile = signing_profile(case, &router, &profile_name).await;
        assert_eq!(
            profile["arn"].as_str(),
            Some(read(PROFILE_REF).as_str()),
            "case {case:?}: expected Ref to be the profile ARN AWS Signer holds, got {profile}"
        );
        assert_eq!(
            profile["profileVersionArn"].as_str(),
            Some(read(PROFILE_VERSION_ARN).as_str()),
            "case {case:?}: expected the published version ARN to be AWS Signer's own, got \
             {profile}"
        );
        assert_eq!(
            profile["platformId"].as_str(),
            Some(PLATFORM),
            "case {case:?}: expected the declared platform, got {profile}"
        );
        assert_eq!(
            profile["status"].as_str(),
            Some("Active"),
            "case {case:?}: expected the created profile to be active, got {profile}"
        );
        if let Some(declared) = row.profile_name {
            assert_eq!(
                profile_name, declared,
                "case {case:?}: expected the profile to be created under the name the template \
                 declared, got {profile_name:?}"
            );
        }

        // ...and the configuration's outputs carry the CONFIGURATION's own, as AWS Lambda reports
        // them for the ARN the stack published.
        let config_arn = read(CSC_ARN);
        let config = code_signing_config(case, &router, &config_arn).await;
        assert_eq!(
            config["CodeSigningConfigId"].as_str(),
            Some(read(CSC_ID).as_str()),
            "case {case:?}: expected the published id to be the one AWS Lambda minted, got \
             {config}"
        );
        let publishers: Vec<String> = config["AllowedPublishers"]["SigningProfileVersionArns"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|arn| arn.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            publishers.len(),
            row.publishers,
            "case {case:?}: expected {} trusted publisher(s), got {config}",
            row.publishers
        );
        assert!(
            publishers.contains(&read(PROFILE_VERSION_ARN)),
            "case {case:?}: expected the trusted publishers to carry the profile version the \
             stack published, got {config}"
        );
        assert_eq!(
            config["CodeSigningPolicies"]["UntrustedArtifactOnDeployment"].as_str(),
            Some(row.policy.unwrap_or(DEFAULT_POLICY)),
            "case {case:?}: expected the declared policy, got {config}"
        );
        assert_eq!(
            config["Description"].as_str(),
            Some(row.description.unwrap_or_default()),
            "case {case:?}: expected the declared description — AWS Lambda renders the member as \
             the empty string for a configuration nobody described — got {config}"
        );

        // And the configuration the stack reported is one AWS Lambda LISTS: a stack reports a
        // resource created only where the service that owns it answers for it.
        let listed = listed_configurations(case, &router).await;
        assert!(
            listed.contains(&config_arn),
            "case {case:?}: expected AWS Lambda to list {config_arn:?}, it lists {listed:?}"
        );
    }
}

/// One row of the model-validation table.
struct Refused {
    case: &'static str,
    /// The publisher list the template declares.
    publishers: &'static [&'static str],
    /// The JSON pointer the validator's sentence must name, or `None` for a declaration whose
    /// items the spelling admits — which must deploy.
    pointer: Option<&'static str>,
}

/// A well-formed signing profile version ARN, written out rather than read off a resource: what
/// the admitted rows state literally is the SPELLING the schema publishes, not one run's value.
const WELL_FORMED_PUBLISHER: &str =
    "arn:aws:signer:us-east-1:000000000000:/signing-profiles/trusted_publisher/ABCDEFGHIJ";

const REFUSED: &[Refused] = &[
    Refused {
        case: "the one item is no ARN at all",
        publishers: &["not-an-arn-trusted_publisher"],
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
    Refused {
        case: "the SECOND item is the one outside the spelling",
        publishers: &[WELL_FORMED_PUBLISHER, "not-an-arn-trusted_publisher"],
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/1"),
    },
    Refused {
        case: "an item that opens as an ARN but carries too few segments",
        publishers: &["arn:aws:signer"],
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
    Refused {
        case: "an empty item",
        publishers: &[""],
        pointer: Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
    },
    Refused {
        case: "items the published spelling admits, which deploy",
        publishers: &[WELL_FORMED_PUBLISHER],
        pointer: None,
    },
];

/// The template one refused row deploys: the same shape as the round-trip rows, with the
/// publisher list stated literally.
fn refused_template(publishers: &[&str]) -> String {
    json!({
        "Resources": {
            PROFILE: {
                "Type": "AWS::Signer::SigningProfile",
                "Properties": { "PlatformId": PLATFORM },
            },
            CSC: {
                "Type": "AWS::Lambda::CodeSigningConfig",
                "Properties": {
                    "AllowedPublishers": { "SigningProfileVersionArns": publishers },
                    "CodeSigningPolicies": { "UntrustedArtifactOnDeployment": "Enforce" },
                },
            },
        },
        "Outputs": { CSC_ARN: { "Value": { "Ref": CSC } } },
    })
    .to_string()
}

/// RULE 2, every row: the stack rolls back carrying the validator's own sentence on the
/// configuration's own failed event, AWS Lambda holds no configuration for it, and a declaration
/// whose publishers the spelling admits deploys instead.
#[tokio::test]
async fn a_publisher_outside_the_published_spelling_rolls_the_stack_back() {
    for (index, row) in REFUSED.iter().enumerate() {
        // One emulator per row: what a refused row asserts is that NOTHING was created, which is
        // a statement about the whole account's code signing configurations.
        let router = emulator();
        let case = row.case;
        let stack = format!("code-signing-refusal-{index}");
        let template = refused_template(row.publishers);

        let Some(pointer) = row.pointer else {
            // The control: the same template with publishers the spelling admits reaches
            // CREATE_COMPLETE, so the refusal above is about the VALUE and not about the type.
            let described = completed_stack(case, &router, &stack, &template).await;
            let outputs = outputs_of(case, &described, &[CSC_ARN]);
            let config_arn = outputs.get(CSC_ARN).cloned().unwrap_or_default();
            let listed = listed_configurations(case, &router).await;
            assert!(
                listed.contains(&config_arn),
                "case {case:?}: expected AWS Lambda to list {config_arn:?}, it lists {listed:?}"
            );
            continue;
        };

        let (status, answered) = create_stack(&router, &stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status} {answered}"
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").unwrap_or_default(),
            ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused stack to roll back, got {described}"
        );

        let failures: Vec<String> = reported_failures(&router, REGION, &stack)
            .await
            .into_iter()
            .filter(|(logical, reported, _)| logical == CSC && reported == CREATE_FAILED)
            .map(|(_, _, reason)| reason)
            .collect();
        assert_eq!(
            failures.len(),
            1,
            "case {case:?}: expected exactly one {CREATE_FAILED} event for {CSC}, got {failures:?}"
        );
        let (message, token, class) = envelope_parts(case, &failures[0]);
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the envelope to carry this resource request's own token, got \
             {token:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the {INVALID_REQUEST} class, got {:?}",
            failures[0]
        );
        let expected = format!(
            "Model validation failed ({pointer}: failed validation constraint for keyword \
             [pattern])"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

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
