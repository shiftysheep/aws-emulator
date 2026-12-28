// SPDX-License-Identifier: CC0-1.0

//! The customer managed KMS key a configuration profile, and a deployment, name — the
//! cryptographic calls AppConfig makes on it, and what every projection reports about it.
//!
//! RULE: naming a key is not metadata. "The identifier for an Key Management Service key to
//! encrypt new configuration data versions in the AppConfig hosted configuration store …
//! The identifier can be an KMS key ID, alias, or the Amazon Resource Name (ARN) of the key
//! ID or alias"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`),
//! so writing a hosted configuration version and starting a deployment under such a key draw
//! a data key from it and serving that version's bytes opens the data key again — each a
//! cryptographic operation the KEY's own authority decides, made under an encryption context
//! naming the resource being encrypted, so a key the caller may not use for that resource
//! refuses the call and a key policy scoped to ONE resource admits that one and refuses the
//! next. Every projection of a resource that named a key reports the ARN of what the
//! identifier named as `KmsKeyArn`.
//!
//! AppConfig and the key service are mounted on ONE shared engine — the same assembly
//! `core/router` performs — so the key policy that decides these calls is a document the key
//! service itself holds, written through its own wire and handed to AppConfig by nothing in
//! this suite.
//!
//! The tables span what the rule generalises over: which cryptographic action the key policy
//! grants (both, each one alone, and neither), which resource a scoped policy confines the
//! key to (the first version or deployment, and the next one under the same key), and which
//! of the four forms a key identifier takes (a key id, a key ARN, an alias name and an alias
//! ARN).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile_from, deployment_in_state,
    instant_deployment_strategy, json_call, send, Answer, TERMINAL_DEPLOYMENT_STATES,
};

/// The Region every request in this suite is signed for, which is the Region the keys are
/// created in and the one the ARNs carry.
const REGION: &str = "us-east-1";

/// The error code AppConfig refuses a call it could not make on the configuration's key
/// with: the class each of these operations models for a request that cannot be served as
/// sent (`BadRequestException`, HTTP 400).
const REFUSAL_CODE: &str = "BadRequestException";

/// What the relayed clause of such a refusal opens with, for a cryptographic operation no
/// authority in force reached: the service that answered, the status its class is answered
/// with and the code it was stated under. The identifier of the answer follows, and the
/// clause closes with [`RELAY_CLOSE`].
const DENIED_RELAY: &str =
    "(Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ";

/// What every relayed clause closes with, after the identifier of the answer it wraps.
const RELAY_CLOSE: &str = "; Proxy: null)";

/// Assert that `message` is the key service's own answer about `key_arn`, relayed: the
/// sentence naming the principal, the action and the key, then the clause naming the answer
/// it came in.
fn assert_relays_the_key_service(case: &str, action: &str, key_arn: &str, message: &str) {
    for (what, holds) in [
        ("name the action the key refused", message.contains(action)),
        ("name the key", message.contains(key_id_of(key_arn))),
        ("relay the answer it came in", message.contains(DENIED_RELAY)),
        ("close the relayed clause", message.ends_with(RELAY_CLOSE)),
    ] {
        assert!(
            holds,
            "case {case:?}: the refusal must {what}, got {message:?}"
        );
    }
}

/// The `kms:` actions a write of configuration data and a read of it each need, as a key
/// policy spells them.
const GENERATE_DATA_KEY: &str = "kms:GenerateDataKey";
const DECRYPT: &str = "kms:Decrypt";

/// AppConfig and the key service on one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// One awsJson1_1 call to the key service's own wire.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/kms/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the key service request body serializes"),
        ))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A key policy granting the account `actions` on the key, under `condition` when the row
/// scopes the grant.
///
/// The statement names the account's own principal because that is who these calls are made
/// for: AppConfig performs them FOR the caller, so the caller's own authority on the key is
/// what they are decided by.
///
/// Beside it the document keeps the account's own `kms:PutKeyPolicy`, and nothing else:
/// replacing a key's policy is a permission that policy grants ("Required permissions:
/// kms:PutKeyPolicy (key policy)"), and the rows below replace the document on a key they
/// created. It decides no row — a statement allowing that one action allows none of the
/// data-plane actions a row is about — which is why the manageability statement the policy
/// lockout safety check asks for (`kms:*`) is still not what these documents carry.
fn key_policy(actions: &[&str], condition: Option<Value>) -> String {
    let account_root = format!("arn:aws:iam::{}:root", engine::emulator_account_id());
    let mut statement = json!({
        "Sid": "AppConfigConfigurationData",
        "Effect": "Allow",
        "Principal": {"AWS": account_root.clone()},
        "Action": actions,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement,
            {
                "Sid": "AccountAdministersTheKeyPolicy",
                "Effect": "Allow",
                "Principal": {"AWS": account_root},
                "Action": "kms:PutKeyPolicy",
                "Resource": "*",
            },
        ],
    })
    .to_string()
}

/// Create a key holding `policy` and answer its ARN.
///
/// `BypassPolicyLockoutSafetyCheck` is set because each policy here is written to grant only
/// the actions its row is about: the manageability statement the safety check demands would
/// grant `kms:*` and decide every row the same way.
async fn created_key(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let (status, parsed) = kms(
        router,
        "CreateKey",
        &json!({"Policy": policy, "BypassPolicyLockoutSafetyCheck": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must succeed, got {status} {parsed}"
    );
    parsed["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a created key carries an Arn, got {parsed}"))
        .to_string()
}

/// Point `alias_name` at `key_arn`, answering the alias's own ARN.
async fn created_alias(
    router: &MultiServiceRouter,
    case: &str,
    alias_name: &str,
    key_arn: &str,
) -> String {
    let (status, parsed) = kms(
        router,
        "CreateAlias",
        &json!({"AliasName": alias_name, "TargetKeyId": key_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAlias({alias_name:?}) must succeed, got {status} {parsed}"
    );
    format!(
        "arn:aws:kms:{REGION}:{}:{alias_name}",
        engine::emulator_account_id()
    )
}

/// The key id of a key ARN, which is the part a refusal naming the key carries whichever
/// form the request addressed it by.
fn key_id_of(key_arn: &str) -> &str {
    key_arn.rsplit('/').next().unwrap_or(key_arn)
}

/// Create an application and a hosted configuration profile naming `identifier` as the key
/// its configuration data is encrypted under, answering the two ids and the create's own
/// projection of the profile.
async fn application_with_keyed_profile(
    router: &MultiServiceRouter,
    case: &str,
    identifier: Option<&str>,
) -> (String, String, Answer) {
    let application = create_application(router, &format!("app-{case}")).await;
    let mut body = json!({"Name": format!("profile-{case}"), "LocationUri": "hosted"});
    if let Some(identifier) = identifier {
        body["KmsKeyIdentifier"] = Value::from(identifier);
    }
    let created = create_profile_from(router, &application, case, &body).await;
    let profile = created
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the created profile carries an Id"));
    (application, profile, created)
}

/// Write one hosted configuration version of `profile`, answering what AppConfig answered.
async fn write_version(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    content: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions"
        ),
        "application/json",
        content.as_bytes().to_vec(),
        &[],
    )
    .await
}

/// Read one hosted configuration version back, answering what AppConfig answered.
async fn read_version(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    version: i64,
) -> Answer {
    send(
        router,
        "GET",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions/{version}"
        ),
        "application/json",
        Vec::new(),
        &[],
    )
    .await
}

/// One row of the authorization table: which cryptographic actions the key policy grants,
/// and whether a write of a configuration version and a read of it are then served.
struct PolicyRow {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The `kms:` actions the key policy grants the account.
    granted: &'static [&'static str],
    /// Whether the write that draws the data key is served.
    write_served: bool,
    /// Whether the read that opens it again is served; only reached when the write was.
    read_served: bool,
}

/// What a key policy grants decides each call on the configuration data on its own: the
/// write needs the data key, the read needs to open it again, and a policy granting one and
/// not the other serves exactly that one.
#[tokio::test]
async fn the_key_policy_decides_each_call_on_the_configuration_data() {
    let rows = [
        PolicyRow {
            case: "both-operations",
            granted: &[GENERATE_DATA_KEY, DECRYPT],
            write_served: true,
            read_served: true,
        },
        PolicyRow {
            case: "data-key-only",
            granted: &[GENERATE_DATA_KEY],
            write_served: true,
            read_served: false,
        },
        PolicyRow {
            case: "decrypt-only",
            granted: &[DECRYPT],
            write_served: false,
            read_served: false,
        },
        PolicyRow {
            case: "neither-operation",
            granted: &["kms:DescribeKey"],
            write_served: false,
            read_served: false,
        },
    ];
    let router = emulator();
    for row in &rows {
        let case = row.case;
        let key = created_key(&router, case, &key_policy(row.granted, None)).await;
        let (application, profile, _) =
            application_with_keyed_profile(&router, case, Some(&key)).await;

        let written = write_version(&router, &application, &profile, r#"{"feature":"enabled"}"#)
            .await;
        if !row.write_served {
            assert_eq!(
                written.status,
                400,
                "case {case:?}: the write must be refused, got {} / {}",
                written.status,
                String::from_utf8_lossy(&written.body)
            );
            assert_eq!(
                written.error_code(),
                REFUSAL_CODE,
                "case {case:?}: expected {REFUSAL_CODE}, got {}",
                written.error_code()
            );
            let message = written.string("Message").unwrap_or_default();
            assert_relays_the_key_service(case, GENERATE_DATA_KEY, &key, &message);
            continue;
        }
        assert_eq!(
            written.status,
            201,
            "case {case:?}: the write must be served, got {} / {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        assert_eq!(
            written.header("KmsKeyArn"),
            Some(key.clone()),
            "case {case:?}: the stored version must report the key it was encrypted under, \
             got {:?}",
            written.header("KmsKeyArn")
        );

        let read = read_version(&router, &application, &profile, 1).await;
        if row.read_served {
            assert_eq!(
                read.status,
                200,
                "case {case:?}: the read must be served, got {} / {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            assert_eq!(
                read.body.as_ref(),
                br#"{"feature":"enabled"}"#,
                "case {case:?}: the read must serve the bytes that were written, got {}",
                String::from_utf8_lossy(&read.body)
            );
            assert_eq!(
                read.header("KmsKeyArn"),
                Some(key.clone()),
                "case {case:?}: the read must report the key the version is encrypted under, \
                 got {:?}",
                read.header("KmsKeyArn")
            );
        } else {
            assert_eq!(
                read.status,
                400,
                "case {case:?}: the read must be refused, got {} / {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            assert_eq!(
                read.error_code(),
                REFUSAL_CODE,
                "case {case:?}: expected {REFUSAL_CODE}, got {}",
                read.error_code()
            );
            let message = read.string("Message").unwrap_or_default();
            assert_relays_the_key_service(case, DECRYPT, &key, &message);
        }
    }
}

/// A key policy whose condition scopes the grant to ONE hosted configuration version admits
/// that version and refuses the NEXT one under the same key: each call carries the ARN of
/// the version it encrypts in the encryption context, so the condition decides them apart.
#[tokio::test]
async fn a_key_scoped_to_one_version_refuses_the_next_version() {
    let case = "version-scope";
    let router = emulator();
    // The key is created before the profile, so the condition can name the version the
    // first write will create: the profile and application ids are minted below, which is
    // why the policy is put on the key only once they exist.
    let key = created_key(&router, case, &key_policy(&[GENERATE_DATA_KEY, DECRYPT], None)).await;
    let (application, profile, _) = application_with_keyed_profile(&router, case, Some(&key)).await;
    let first_version_arn = format!(
        "arn:aws:appconfig:{REGION}:{}:application/{application}/configurationprofile/{profile}\
         /hostedconfigurationversion/1",
        engine::emulator_account_id()
    );
    let (status, parsed) = kms(
        &router,
        "PutKeyPolicy",
        &json!({
            "KeyId": key,
            "Policy": key_policy(
                &[GENERATE_DATA_KEY, DECRYPT],
                Some(json!({
                    "StringEquals": {
                        "kms:EncryptionContext:aws:appconfig:hostedconfigurationversion:arn":
                            first_version_arn,
                    }
                })),
            ),
            "BypassPolicyLockoutSafetyCheck": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutKeyPolicy must succeed, got {status} {parsed}"
    );

    let first = write_version(&router, &application, &profile, r#"{"feature":"one"}"#).await;
    assert_eq!(
        first.status,
        201,
        "case {case:?}: the version the policy names must be stored, got {} / {}",
        first.status,
        String::from_utf8_lossy(&first.body)
    );
    assert_eq!(
        first.header("Version-Number").as_deref(),
        Some("1"),
        "case {case:?}: expected version 1, got {:?}",
        first.header("Version-Number")
    );

    let next = write_version(&router, &application, &profile, r#"{"feature":"two"}"#).await;
    assert_eq!(
        next.status,
        400,
        "case {case:?}: the NEXT version under the same key must be refused, got {} / {}",
        next.status,
        String::from_utf8_lossy(&next.body)
    );
    assert_eq!(
        next.error_code(),
        REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE}, got {}",
        next.error_code()
    );

    // Nothing was stored for the refused write: the profile still holds exactly the version
    // the policy admits.
    let listed = json_call(
        &router,
        "GET",
        &format!("/applications/{application}/configurationprofiles/{profile}\
                  /hostedconfigurationversions"),
        &Value::Null,
    )
    .await;
    let items = listed.json();
    let numbers: Vec<i64> = items["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["VersionNumber"].as_i64())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        numbers,
        vec![1],
        "case {case:?}: the refused write must store nothing, got {numbers:?}"
    );
}

/// The same rule one resource down: a key policy scoped to ONE deployment admits that
/// deployment and refuses the next one under the same key.
#[tokio::test]
async fn a_key_scoped_to_one_deployment_refuses_the_next_deployment() {
    let case = "deployment-scope";
    let router = emulator();
    let key = created_key(&router, case, &key_policy(&[GENERATE_DATA_KEY, DECRYPT], None)).await;
    // The configuration itself is on no customer managed key here: what the rows are about
    // is the key the DEPLOYMENT names.
    let (application, profile, _) = application_with_keyed_profile(&router, case, None).await;
    let environment = create_environment(&router, &application, "deployment-scope-env").await;
    let strategy = instant_deployment_strategy(&router, "deployment-scope-strategy").await;
    for content in [r#"{"feature":"one"}"#, r#"{"feature":"two"}"#] {
        let written = write_version(&router, &application, &profile, content).await;
        assert_eq!(
            written.status,
            201,
            "case {case:?}: hosting a version must succeed, got {} / {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
    }
    let first_deployment_arn = format!(
        "arn:aws:appconfig:{REGION}:{}:application/{application}/environment/{environment}\
         /deployment/1",
        engine::emulator_account_id()
    );
    let (status, parsed) = kms(
        &router,
        "PutKeyPolicy",
        &json!({
            "KeyId": key,
            "Policy": key_policy(
                &[GENERATE_DATA_KEY, DECRYPT],
                Some(json!({
                    "StringEquals": {
                        "kms:EncryptionContext:aws:appconfig:deployment:arn": first_deployment_arn,
                    }
                })),
            ),
            "BypassPolicyLockoutSafetyCheck": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutKeyPolicy must succeed, got {status} {parsed}"
    );

    let deploy = |version: &'static str| {
        let application = application.clone();
        let environment = environment.clone();
        let profile = profile.clone();
        let strategy = strategy.clone();
        let key = key.clone();
        let router = &router;
        async move {
            json_call(
                router,
                "POST",
                &format!("/applications/{application}/environments/{environment}/deployments"),
                &json!({
                    "DeploymentStrategyId": strategy,
                    "ConfigurationProfileId": profile,
                    "ConfigurationVersion": version,
                    "KmsKeyIdentifier": key,
                }),
            )
            .await
        }
    };

    let first = deploy("1").await;
    assert_eq!(
        first.status,
        201,
        "case {case:?}: the deployment the policy names must be accepted, got {} / {}",
        first.status,
        String::from_utf8_lossy(&first.body)
    );
    assert_eq!(
        first.json()["KmsKeyArn"].as_str(),
        Some(key.as_str()),
        "case {case:?}: the deployment must report the key it was encrypted under, got {}",
        first.json()
    );
    // The environment takes one deployment at a time, so the next one is asked for only once
    // this one has settled — the condition this waits for, not a span.
    deployment_in_state(
        &router,
        case,
        &application,
        &environment,
        1,
        TERMINAL_DEPLOYMENT_STATES,
    )
    .await;

    let next = deploy("2").await;
    assert_eq!(
        next.status,
        400,
        "case {case:?}: the NEXT deployment under the same key must be refused, got {} / {}",
        next.status,
        String::from_utf8_lossy(&next.body)
    );
    assert_eq!(
        next.error_code(),
        REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE}, got {}",
        next.error_code()
    );
    let listed = json_call(
        &router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &Value::Null,
    )
    .await;
    let numbers: Vec<i64> = listed.json()["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["DeploymentNumber"].as_i64())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        numbers,
        vec![1],
        "case {case:?}: the refused deployment must leave no record, got {numbers:?}"
    );
}

/// Every projection of a resource that named a key reports the ARN of WHAT THE IDENTIFIER
/// NAMED: a key id and a key ARN report that key's ARN, an alias name and an alias ARN
/// report the alias's own.
///
/// That an ALIAS is reported as an alias rather than resolved to the key behind it is
/// RECORDED behaviour, grounded where
/// [`service_com_amazonaws_appconfig_amazonappconfig::state::configuration_key::key_arn`]
/// states it: the recording this suite's rule comes from reads the created profile's
/// `(KmsKeyIdentifier, KmsKeyArn)` back as `(alias, <the alias's ARN>)`.
///
/// The rows are the four forms `KmsKeyIdentifier` admits.
#[tokio::test]
async fn the_key_a_resource_names_is_reported_as_an_arn() {
    let router = emulator();
    let key = created_key(
        &router,
        "arn-forms",
        &key_policy(&[GENERATE_DATA_KEY, DECRYPT], None),
    )
    .await;
    let alias_name = "alias/appconfig-configuration";
    let alias_arn = created_alias(&router, "arn-forms", alias_name, &key).await;
    let rows: Vec<(&str, String, String)> = vec![
        ("a key id", key_id_of(&key).to_string(), key.clone()),
        ("a key ARN", key.clone(), key.clone()),
        ("an alias name", alias_name.to_string(), alias_arn.clone()),
        ("an alias ARN", alias_arn.clone(), alias_arn.clone()),
    ];
    for (case, identifier, expected) in rows {
        let (application, profile, created) =
            application_with_keyed_profile(&router, case, Some(&identifier)).await;
        assert_eq!(
            created.string("KmsKeyArn"),
            Some(expected.clone()),
            "case {case:?}: CreateConfigurationProfile must report {expected:?}, got {:?}",
            created.string("KmsKeyArn")
        );
        let profile_read = json_call(
            &router,
            "GET",
            &format!("/applications/{application}/configurationprofiles/{profile}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            profile_read.string("KmsKeyArn"),
            Some(expected.clone()),
            "case {case:?}: GetConfigurationProfile must report {expected:?}, got {:?}",
            profile_read.string("KmsKeyArn")
        );

        let written = write_version(&router, &application, &profile, r#"{"feature":"on"}"#).await;
        assert_eq!(
            written.status,
            201,
            "case {case:?}: the write must be served, got {} / {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        assert_eq!(
            written.header("KmsKeyArn"),
            Some(expected.clone()),
            "case {case:?}: the created version must report {expected:?}, got {:?}",
            written.header("KmsKeyArn")
        );
        let read = read_version(&router, &application, &profile, 1).await;
        assert_eq!(
            read.header("KmsKeyArn"),
            Some(expected.clone()),
            "case {case:?}: GetHostedConfigurationVersion must report {expected:?}, got {:?}",
            read.header("KmsKeyArn")
        );
        let listed = json_call(
            &router,
            "GET",
            &format!(
                "/applications/{application}/configurationprofiles/{profile}\
                 /hostedconfigurationversions"
            ),
            &Value::Null,
        )
        .await;
        let reported = listed.json()["Items"][0]["KmsKeyArn"]
            .as_str()
            .map(str::to_string);
        assert_eq!(
            reported,
            Some(expected.clone()),
            "case {case:?}: ListHostedConfigurationVersions must report {expected:?}, got \
             {reported:?}"
        );

        let environment = create_environment(&router, &application, &format!("env-{case}")).await;
        let strategy = instant_deployment_strategy(&router, &format!("strategy-{case}")).await;
        let deployment = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/environments/{environment}/deployments"),
            &json!({
                "DeploymentStrategyId": strategy,
                "ConfigurationProfileId": profile,
                "ConfigurationVersion": "1",
                "KmsKeyIdentifier": identifier,
            }),
        )
        .await;
        assert_eq!(
            deployment.status,
            201,
            "case {case:?}: StartDeployment must be served, got {} / {}",
            deployment.status,
            String::from_utf8_lossy(&deployment.body)
        );
        assert_eq!(
            deployment.json()["KmsKeyArn"].as_str().map(str::to_string),
            Some(expected.clone()),
            "case {case:?}: StartDeployment must report {expected:?}, got {}",
            deployment.json()
        );
        let settled = deployment_in_state(
            &router,
            case,
            &application,
            &environment,
            1,
            TERMINAL_DEPLOYMENT_STATES,
        )
        .await;
        assert_eq!(
            settled["KmsKeyArn"].as_str().map(str::to_string),
            Some(expected.clone()),
            "case {case:?}: GetDeployment must report {expected:?}, got {settled}"
        );
    }
}

/// A profile may name a key the key service holds NONE of yet: the profile is created and
/// reports that identifier's ARN, and it is the WRITE under it — the call that has to draw a
/// data key — that is refused until the key is there.
///
/// Recorded behaviour, and what separates the two questions: what a projection reports is the
/// ARN of what the request named, while what a cryptographic operation needs is a key the
/// service can resolve.
#[tokio::test]
async fn a_profile_may_name_a_key_the_service_holds_none_of_yet() {
    let case = "pending-alias";
    let router = emulator();
    let pending = "alias/appconfig-not-created-yet";
    let pending_arn = format!(
        "arn:aws:kms:{REGION}:{}:{pending}",
        engine::emulator_account_id()
    );
    let (application, profile, created) =
        application_with_keyed_profile(&router, case, Some(pending)).await;
    assert_eq!(
        (created.string("KmsKeyIdentifier"), created.string("KmsKeyArn")),
        (Some(pending.to_string()), Some(pending_arn.clone())),
        "case {case:?}: the profile must report the identifier it named and that identifier's \
         ARN, got {:?}",
        created.json()
    );

    let refused = write_version(&router, &application, &profile, r#"{"feature":"on"}"#).await;
    assert_eq!(
        refused.status,
        400,
        "case {case:?}: a write under a key the service holds none of must be refused, got {} \
         / {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
    assert_eq!(
        refused.error_code(),
        REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE}, got {}",
        refused.error_code()
    );

    // Once the alias is there, the same write is served and reports the alias the profile
    // named — the projection did not change, the key did.
    let key = created_key(
        &router,
        case,
        &key_policy(&[GENERATE_DATA_KEY, DECRYPT], None),
    )
    .await;
    created_alias(&router, case, pending, &key).await;
    let written = write_version(&router, &application, &profile, r#"{"feature":"on"}"#).await;
    assert_eq!(
        written.status,
        201,
        "case {case:?}: the write must be served once the alias exists, got {} / {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    assert_eq!(
        written.header("KmsKeyArn"),
        Some(pending_arn),
        "case {case:?}: the stored version must report the alias its profile named, got {:?}",
        written.header("KmsKeyArn")
    );
}

/// A resource that names NO key has no cryptographic call to make and reports no
/// `KmsKeyArn`: the member is absent rather than carrying an ARN nothing encrypted anything
/// under.
#[tokio::test]
async fn a_resource_naming_no_key_reports_none() {
    let case = "no-key";
    let router = emulator();
    let (application, profile, created) = application_with_keyed_profile(&router, case, None).await;
    assert_eq!(
        created.string("KmsKeyArn"),
        None,
        "case {case:?}: a profile naming no key must report no KmsKeyArn, got {:?}",
        created.string("KmsKeyArn")
    );
    let written = write_version(&router, &application, &profile, r#"{"feature":"off"}"#).await;
    assert_eq!(
        written.status,
        201,
        "case {case:?}: the write must be served, got {} / {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    assert_eq!(
        written.header("KmsKeyArn"),
        None,
        "case {case:?}: the created version must report no KmsKeyArn, got {:?}",
        written.header("KmsKeyArn")
    );
    let read = read_version(&router, &application, &profile, 1).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: the read must be served, got {} / {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        read.header("KmsKeyArn"),
        None,
        "case {case:?}: the read must report no KmsKeyArn, got {:?}",
        read.header("KmsKeyArn")
    );
}
