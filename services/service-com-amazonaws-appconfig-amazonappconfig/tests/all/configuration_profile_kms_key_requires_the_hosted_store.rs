// SPDX-License-Identifier: CC0-1.0

//! A configuration profile's customer managed key belongs to AppConfig's OWN store.
//!
//! RULE: `KmsKeyIdentifier` names the key "to encrypt new configuration data versions in the
//! AppConfig hosted configuration store … This attribute is only used for hosted
//! configuration types"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`),
//! so a configuration profile may name one only where AppConfig itself holds the
//! configuration data — the store `LocationUri` selects with `hosted`. A request that would
//! leave a profile of any other location naming a key is refused `BadRequestException` (400,
//! `smithy_query(query="operation",operation="CreateConfigurationProfile")`) and stores
//! nothing, whether it is the create or a later update that names it. The refusal is
//! AppConfig's own FIXED sentence for the rule — the cross-member semantic rule has a
//! sentence of its own rather than the validation template an input-shape constraint
//! violation renders — so it carries nothing of the request.
//!
//! The rows span what the rule generalises over: every location kind the model's
//! `LocationUri` documentation lists, crossed with each of the forms `KmsKeyIdentifier`
//! admits ("an KMS key ID, alias, or the Amazon Resource Name (ARN) of the key ID or
//! alias"), and the absence of the member — which every location admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state::configuration_key::NON_HOSTED_KEY_MESSAGE;

use super::appconfig_workflow::{
    create_application, create_profile_from, json_call, router, with_required_retrieval_role,
    Answer,
};

/// The Region every request in this suite is signed for, which is the Region the ARN of a key
/// named by a bare id or by an alias name carries.
const REGION: &str = "us-east-1";

/// The locations a configuration profile can name, as the model's own `LocationUri`
/// documentation lists them: "For the AppConfig hosted configuration store and for feature
/// flags, specify `hosted`. For an … Systems Manager Parameter Store parameter, specify
/// either the parameter name in the format `ssm-parameter://` or the ARN. For an … CodePipeline
/// pipeline, specify the URI in the following format: `codepipeline://`. For an Secrets Manager
/// secret, specify the URI in the following format: `secretsmanager://`. For an Amazon S3
/// object, specify the URI in the following format: `s3:///`".
///
/// Only the first selects AppConfig's own store; every other row is a store that holds the
/// configuration itself, which is why a key may not be named for it.
fn locations() -> Vec<(&'static str, &'static str)> {
    vec![
        ("the hosted store", "hosted"),
        ("an ssm parameter name", "ssm-parameter://my-parameter"),
        (
            "an ssm parameter arn",
            "arn:aws:ssm:us-east-1:000000000000:parameter/my-parameter",
        ),
        ("a codepipeline pipeline", "codepipeline://my-pipeline"),
        ("a secrets manager secret", "secretsmanager://my-secret"),
        (
            "an s3 object",
            "s3://amzn-s3-demo-bucket/my-app/us-east-1/my-config.json",
        ),
    ]
}

/// The key identifiers a profile can name, one of each form the member admits.
fn identifiers() -> Vec<(&'static str, String)> {
    let account = engine::emulator_account_id();
    let key_id = "3f2b8c1d-1111-2222-3333-444455556666";
    vec![
        ("a bare key id", key_id.to_string()),
        ("an alias name", "alias/configuration".to_string()),
        (
            "a key arn",
            format!("arn:aws:kms:{REGION}:{account}:key/{key_id}"),
        ),
        (
            "an alias arn",
            format!("arn:aws:kms:{REGION}:{account}:alias/configuration"),
        ),
    ]
}

/// The ARN of the key `identifier` names, spelled out here rather than taken from the
/// implementation: an identifier that is already an ARN is reported as given, `alias/<name>`
/// names an ALIAS whose own ARN is reported, and a bare key id names a key of this Region and
/// the account this emulator presents.
fn kms_key_arn(identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    let account = engine::emulator_account_id();
    if identifier.starts_with("alias/") {
        return format!("arn:aws:kms:{REGION}:{account}:{identifier}");
    }
    format!("arn:aws:kms:{REGION}:{account}:key/{identifier}")
}

/// `POST` a create request, without asserting what it answered.
async fn create_profile_answer(
    router: &MultiServiceRouter,
    application: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/configurationprofiles"),
        body,
    )
    .await
}

/// `PATCH` a profile.
async fn update_profile(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    patch: &Value,
) -> Answer {
    json_call(
        router,
        "PATCH",
        &format!("/applications/{application}/configurationprofiles/{profile}"),
        patch,
    )
    .await
}

/// `GET` a profile.
async fn get_profile(router: &MultiServiceRouter, application: &str, profile: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/applications/{application}/configurationprofiles/{profile}"),
        &Value::Null,
    )
    .await
}

/// Every configuration profile `application` holds, as `ListConfigurationProfiles` reports
/// them: what a refused create must not have added one to.
async fn listed_profiles(router: &MultiServiceRouter, application: &str) -> Vec<Value> {
    let answer = json_call(
        router,
        "GET",
        &format!("/applications/{application}/configurationprofiles"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "ListConfigurationProfiles must answer 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The refusal a request naming a key for a non-hosted location must carry: 400, the modelled
/// `BadRequestException`, and AppConfig's own fixed sentence for the rule — which carries
/// nothing of the request, neither the key named nor the location that forbids it.
fn assert_refused(case: &str, answer: &Answer, location_uri: &str, identifier: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("BadRequestException"),
        "case {case:?}: expected BadRequestException, got {:?}",
        answer.error_code()
    );
    let message = answer.string("Message").unwrap_or_default();
    assert_eq!(
        message, NON_HOSTED_KEY_MESSAGE,
        "case {case:?}: expected {NON_HOSTED_KEY_MESSAGE:?}, got {message:?}"
    );
    for withheld in [identifier, location_uri] {
        assert!(
            !message.contains(withheld),
            "case {case:?}: the sentence withholds {withheld:?}, got {message:?}"
        );
    }
}

/// A create naming a key is served only for the hosted store: it reports the identifier it
/// named and that key's ARN, and a later read reports the same pair. For every other location
/// it is refused and nothing is stored.
#[tokio::test]
async fn a_create_may_name_a_key_only_for_the_hosted_store() {
    let router = router();
    let application = create_application(&router, "profile-keys").await;
    let mut served = 0_usize;

    for (location_case, location_uri) in locations() {
        for (identifier_case, identifier) in identifiers() {
            let case = format!("{location_case}, {identifier_case}");
            let body = with_required_retrieval_role(json!({
                "Name": format!("profile-{}", case.replace([' ', ','], "-")),
                "LocationUri": location_uri,
                "KmsKeyIdentifier": identifier,
            }));
            let answer = create_profile_answer(&router, &application, &body).await;

            if location_uri == "hosted" {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: the hosted store admits a key, got {} / {}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                let expected_arn = kms_key_arn(&identifier);
                assert_eq!(
                    answer.string("KmsKeyIdentifier").as_deref(),
                    Some(identifier.as_str()),
                    "case {case:?}: expected KmsKeyIdentifier {identifier:?}, got {:?}",
                    answer.string("KmsKeyIdentifier")
                );
                assert_eq!(
                    answer.string("KmsKeyArn").as_deref(),
                    Some(expected_arn.as_str()),
                    "case {case:?}: expected KmsKeyArn {expected_arn:?}, got {:?}",
                    answer.string("KmsKeyArn")
                );
                let id = answer
                    .string("Id")
                    .unwrap_or_else(|| panic!("case {case:?}: no Id in {}", answer.json()));
                let read = get_profile(&router, &application, &id).await;
                assert_eq!(
                    (read.string("KmsKeyIdentifier"), read.string("KmsKeyArn")),
                    (Some(identifier.clone()), Some(expected_arn.clone())),
                    "case {case:?}: GetConfigurationProfile must report the stored pair, got {}",
                    read.json()
                );
                served += 1;
            } else {
                assert_refused(&case, &answer, location_uri, &identifier);
            }
        }
    }

    // Exactly the admitted creates are held: every refused one stored nothing.
    let held = listed_profiles(&router, &application).await;
    assert_eq!(
        held.len(),
        served,
        "expected only the {served} admitted profiles to be held, got {held:?}"
    );
}

/// A profile that names no key at all is admitted for every location — the rule is about the
/// key, not about where a configuration may live — and reports neither key member.
#[tokio::test]
async fn a_profile_naming_no_key_is_admitted_for_every_location() {
    let router = router();
    let application = create_application(&router, "keyless-profiles").await;

    for (location_case, location_uri) in locations() {
        let body = with_required_retrieval_role(json!({
            "Name": format!("profile-{}", location_case.replace(' ', "-")),
            "LocationUri": location_uri,
        }));
        let created = create_profile_from(&router, &application, location_case, &body).await;
        assert_eq!(
            (
                created.string("KmsKeyIdentifier"),
                created.string("KmsKeyArn")
            ),
            (None, None),
            "case {location_case:?}: a profile naming no key reports neither member, got {}",
            created.json()
        );
    }
}

/// An update is held to the same rule, read against the location the profile was created
/// with: a patch that would leave a non-hosted profile naming a key is refused and writes
/// nothing, one that names no key is applied, and the hosted store takes the key.
#[tokio::test]
async fn an_update_may_name_a_key_only_for_a_hosted_profile() {
    let router = router();
    let application = create_application(&router, "patched-profile-keys").await;

    for (location_case, location_uri) in locations() {
        for (identifier_case, identifier) in identifiers() {
            let case = format!("{location_case}, {identifier_case}");
            let body = with_required_retrieval_role(json!({
                "Name": format!("profile-{}", case.replace([' ', ','], "-")),
                "LocationUri": location_uri,
            }));
            let created = create_profile_from(&router, &application, &case, &body).await;
            let id = created
                .string("Id")
                .unwrap_or_else(|| panic!("case {case:?}: no Id in {}", created.json()));

            let patch = json!({ "KmsKeyIdentifier": identifier });
            let updated = update_profile(&router, &application, &id, &patch).await;
            let read = get_profile(&router, &application, &id).await;

            if location_uri == "hosted" {
                let expected_arn = kms_key_arn(&identifier);
                assert_eq!(
                    updated.status,
                    200,
                    "case {case:?}: a hosted profile takes the key, got {} / {}",
                    updated.status,
                    String::from_utf8_lossy(&updated.body)
                );
                assert_eq!(
                    (read.string("KmsKeyIdentifier"), read.string("KmsKeyArn")),
                    (Some(identifier.clone()), Some(expected_arn.clone())),
                    "case {case:?}: expected the profile to hold the key, got {}",
                    read.json()
                );
            } else {
                assert_refused(&case, &updated, location_uri, &identifier);
                assert_eq!(
                    (read.string("KmsKeyIdentifier"), read.string("KmsKeyArn")),
                    (None, None),
                    "case {case:?}: a refused update must write nothing, got {}",
                    read.json()
                );
            }

            // A patch that carries the member but names no key is admitted everywhere: it
            // leaves the profile naming none.
            let cleared =
                update_profile(&router, &application, &id, &json!({ "KmsKeyIdentifier": "" })).await;
            assert_eq!(
                cleared.status,
                200,
                "case {case:?}: clearing the key names none, got {} / {}",
                cleared.status,
                String::from_utf8_lossy(&cleared.body)
            );
            assert_eq!(
                (
                    cleared.string("KmsKeyIdentifier"),
                    cleared.string("KmsKeyArn")
                ),
                (None, None),
                "case {case:?}: a cleared key reports neither member, got {}",
                cleared.json()
            );
        }
    }
}
