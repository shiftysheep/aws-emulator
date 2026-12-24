// SPDX-License-Identifier: CC0-1.0

//! A configuration profile whose configuration lives in a Secrets Manager secret, read
//! through both readers of a deployed configuration — this service's own `GetConfiguration`
//! and the AppConfigData session poll — and the two rules that bound such a profile.
//!
//! RULE: a configuration profile's `LocationUri` names the store its configuration lives in,
//! and for `secretsmanager://<secret name>` that store is Secrets Manager: a deployment of
//! such a profile names a version of the SOURCE — "for all other configurations, you must
//! specify the version number"
//! (`smithy_query(query="doc",shape="StartDeploymentRequest",member="ConfigurationVersion")`),
//! and the version number of a secret is its `VersionId` — so every reader of the deployed
//! configuration serves the bytes that secret version holds, reports that `VersionId` as the
//! configuration's version, and describes them with the media type of the member the value
//! travels in. A `VersionId` the secret never minted names no value to deploy, so the
//! deployment is refused where AppConfig reads the source rather than recorded and found
//! missing when a client polls.
//!
//! RULE: a feature-flags configuration profile stores its flag document in AppConfig's own
//! hosted store — "for the AppConfig hosted configuration store and for feature flags,
//! specify `hosted`"
//! (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`)
//! — so declaring `Type` `AWS.AppConfig.FeatureFlags` over a `LocationUri` naming any other
//! store is refused, whichever other store that is.
//!
//! The secret is a record of Secrets Manager's own store, so it is written through that
//! service's own wire; AppConfig, Secrets Manager and AppConfig's data plane are mounted
//! beside one another on ONE engine, the way the assembled emulator mounts them.
//!
//! The rows differ along what each rule generalises over: the member the secret's value
//! travels in (`SecretString` and `SecretBinary`), the shape of the secret's name, the
//! spelling the `LocationUri` names the secret by (its name and its ARN), the bytes of each
//! version — and, for the feature-flags rule, which non-hosted store the location names.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_appconfig_amazonappconfig::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile_from, deployment_in_state,
    instant_deployment_strategy, json_call, send, Answer, RETRIEVAL_ROLE,
    TERMINAL_DEPLOYMENT_STATES,
};

/// The Region every call below is signed for, which is where the secret lives too: a source is
/// resolved through the endpoint the reading request was signed for.
const REGION: &str = "us-east-1";

/// The media type AppConfig's own JSON requests travel with.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The media type Secrets Manager's `awsJson1_1` wire carries.
const SECRETS_CONTENT_TYPE: &str = "application/x-amz-json-1.1";

/// The media type a secret version whose value is `SecretString` is described by; see
/// `state::configuration_sources::SECRET_TEXT_CONTENT_TYPE`.
const SECRET_TEXT_CONTENT_TYPE: &str = "application/json";

/// The media type a secret version whose value is `SecretBinary` is described by; see
/// `state::configuration_sources::SECRET_BINARY_CONTENT_TYPE`.
const SECRET_BINARY_CONTENT_TYPE: &str = "application/octet-stream";

/// Which member of a secret version a row's value travels in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueMember {
    /// `SecretString`: "the text data to encrypt and store in this new version of the secret".
    Text,
    /// `SecretBinary`: "the binary data to encrypt and store in the new version of the
    /// secret", which travels base64-encoded on the wire.
    Binary,
}

impl ValueMember {
    /// The media type a reader of the deployed configuration describes this member's bytes
    /// with.
    fn content_type(self) -> &'static str {
        match self {
            Self::Text => SECRET_TEXT_CONTENT_TYPE,
            Self::Binary => SECRET_BINARY_CONTENT_TYPE,
        }
    }

    /// The request members that carry `value` for a write of this kind of value.
    fn written_as(self, value: &[u8]) -> Value {
        match self {
            Self::Text => json!({
                "SecretString": String::from_utf8(value.to_vec())
                    .expect("a text row's value must be UTF-8"),
            }),
            Self::Binary => json!({
                "SecretBinary": ::base64::Engine::encode(
                    &::base64::engine::general_purpose::STANDARD,
                    value,
                ),
            }),
        }
    }
}

/// How a row's `LocationUri` names the secret: Secrets Manager resolves "the ARN or name of
/// the secret" itself, so both spellings reach the same secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NamedBy {
    /// The secret's own name.
    Name,
    /// The secret's full ARN, as `CreateSecret` answered it.
    Arn,
}

/// One row of the serving rule: the secret a profile points at, how the location names it,
/// which member its value travels in, and the two versions the row writes.
struct Row {
    /// The row's name, which every assertion of it reports.
    case: &'static str,
    /// The name Secrets Manager holds the secret under.
    secret_name: &'static str,
    named_by: NamedBy,
    member: ValueMember,
    /// The value of the version the deployment names.
    first: &'static [u8],
    /// The value written AFTER that deployment, which mints a version of its own and must
    /// leave the deployed one where it is.
    second: &'static [u8],
}

const ROWS: &[Row] = &[
    Row {
        case: "a JSON document in SecretString, named by secret name",
        secret_name: "fleet-config",
        named_by: NamedBy::Name,
        member: ValueMember::Text,
        first: br#"{"palette":"amber","retries":2}"#,
        second: br#"{"palette":"teal","retries":5}"#,
    },
    Row {
        case: "a hierarchical secret name, named by its ARN",
        secret_name: "fleet/eu/limits",
        named_by: NamedBy::Arn,
        member: ValueMember::Text,
        first: br#"{"limit":5,"mode":"canary"}"#,
        second: br#"{"limit":9,"mode":"wide"}"#,
    },
    Row {
        case: "bytes in SecretBinary, named by secret name",
        secret_name: "fleet_binary.config-1",
        named_by: NamedBy::Name,
        member: ValueMember::Binary,
        first: &[0x00, 0x01, 0xfe, 0xff, 0x10],
        second: &[0x7f, 0x80, 0x00],
    },
];

/// AppConfig, Secrets Manager and AppConfig's own DATA plane on ONE engine, the way the
/// assembled emulator mounts them: the secret a profile points at is a record of this
/// emulator's own Secrets Manager, and what a running application receives is read where that
/// application reads it.
fn router_with_secrets_manager() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_appconfigdata_appconfigdata::EmulatedService::new(engine),
    );
    router
}

/// One Secrets Manager `awsJson1_1` RPC. The router picks the service by the credential
/// scope, so this call carries `secretsmanager`'s rather than AppConfig's.
///
/// `pub(crate)`: the suite that drives the READ AppConfig makes at a secret through a retrieval
/// role ([`super::secret_retrieval_role`]) writes its secrets through this one dispatcher.
pub(crate) async fn secrets(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    let host = format!("secretsmanager.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.clone())
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=emulator-test-key/20260101/{REGION}/secretsmanager/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", SECRETS_CONTENT_TYPE)
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .body(bytes::Bytes::from(body.to_string().into_bytes()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The request one version-creating write of `secret_name` travels in: the member each
/// operation addresses the secret by, the value members, and the `ClientRequestToken` such a
/// write carries — "if you generate a raw HTTP request you must generate a ClientRequestToken
/// yourself" — which IS the new version's id.
fn version_write(
    operation: &str,
    secret_name: &str,
    member: ValueMember,
    value: &[u8],
    token: &str,
) -> Value {
    let mut request = match operation {
        // `CreateSecret` addresses the secret it creates by `Name`; every later write
        // addresses an existing one by `SecretId`.
        "CreateSecret" => json!({ "Name": secret_name }),
        _ => json!({ "SecretId": secret_name }),
    };
    let members = request
        .as_object_mut()
        .expect("a request body is a JSON object");
    if let Value::Object(value_members) = member.written_as(value) {
        members.extend(value_members);
    }
    members.insert("ClientRequestToken".to_string(), json!(token));
    request
}

/// Write one version of `row`'s secret, answering the `VersionId` and the secret's ARN as
/// Secrets Manager reported them.
async fn write_version(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    operation: &str,
    value: &[u8],
    token: &str,
) -> (String, String) {
    let answered = secrets(
        router,
        operation,
        &version_write(operation, row.secret_name, row.member, value, token),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: {operation}({:?}) must succeed, got {} / {}",
        row.secret_name,
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    let version_id = answered.string("VersionId").unwrap_or_else(|| {
        panic!(
            "case {case:?}: {operation}({:?}) answered no VersionId: {}",
            row.secret_name,
            String::from_utf8_lossy(&answered.body)
        )
    });
    let arn = answered.string("ARN").unwrap_or_else(|| {
        panic!(
            "case {case:?}: {operation}({:?}) answered no ARN: {}",
            row.secret_name,
            String::from_utf8_lossy(&answered.body)
        )
    });
    (version_id, arn)
}

/// What Secrets Manager itself holds for `version_id`, which every assertion below is
/// grounded in: nothing here can pass against a secret whose version was never written.
async fn value_at_the_source(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    version_id: &str,
) -> Vec<u8> {
    let answered = secrets(
        router,
        "GetSecretValue",
        &json!({ "SecretId": row.secret_name, "VersionId": version_id }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetSecretValue({version_id:?}) must succeed, got {} / {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    match row.member {
        ValueMember::Text => answered
            .string("SecretString")
            .unwrap_or_else(|| {
                panic!("case {case:?}: GetSecretValue({version_id:?}) answered no SecretString")
            })
            .into_bytes(),
        ValueMember::Binary => {
            let encoded = answered.string("SecretBinary").unwrap_or_else(|| {
                panic!("case {case:?}: GetSecretValue({version_id:?}) answered no SecretBinary")
            });
            ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, encoded)
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: SecretBinary must be base64, got {error}")
                })
        }
    }
}

/// `GetConfiguration` of the deployed configuration.
async fn get_configuration(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!(
            "/applications/{application}/environments/{environment}/configurations/{profile}\
             ?client_id=test-client"
        ),
        JSON_CONTENT_TYPE,
        Vec::new(),
        &[],
    )
    .await
}

/// Open one configuration session over the triple through the data plane, answering its
/// initial token.
async fn start_session(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    environment: &str,
    profile: &str,
) -> String {
    let started = json_call(
        router,
        "POST",
        "/configurationsessions",
        &json!({
            "ApplicationIdentifier": application,
            "EnvironmentIdentifier": environment,
            "ConfigurationProfileIdentifier": profile,
        }),
    )
    .await;
    assert_eq!(
        started.status,
        201,
        "case {case:?}: StartConfigurationSession must answer 201, got {} / {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    started
        .string("InitialConfigurationToken")
        .unwrap_or_else(|| panic!("case {case:?}: StartConfigurationSession answered no token"))
}

/// One poll of a session, answering what it served and the media type it described those
/// bytes with. The poll's response carries no configuration version of its own
/// (`smithy_query(query="operation",operation="GetLatestConfiguration")` of the data plane's
/// model binds only the token, the interval, the content type and the version LABEL), so what
/// a reader reports as the version is asserted at `GetConfiguration`.
async fn poll(router: &MultiServiceRouter, case: &str, token: &str) -> (Vec<u8>, Option<String>) {
    let polled = send(
        router,
        "GET",
        &format!("/configuration?configuration_token={token}"),
        JSON_CONTENT_TYPE,
        Vec::new(),
        &[],
    )
    .await;
    assert_eq!(
        polled.status,
        200,
        "case {case:?}: GetLatestConfiguration must answer 200, got {} / {}",
        polled.status,
        String::from_utf8_lossy(&polled.body)
    );
    (polled.body.to_vec(), polled.header("Content-Type"))
}

/// Start a deployment of `configuration_version` into the triple, answering what
/// `StartDeployment` said.
async fn start_deployment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
    strategy: &str,
    configuration_version: &str,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": configuration_version,
        }),
    )
    .await
}

/// RULE (above), at both readers of a deployed configuration: what a secret-backed profile
/// serves is the value of the secret version the deployment named, described by the media
/// type of the member it travels in and reported under that `VersionId` — and a LATER
/// version of the same secret leaves the deployed one in service, because a deployment names
/// one version and a write mints another.
#[tokio::test]
async fn a_deployed_secret_version_is_served_to_both_readers() {
    let router = router_with_secrets_manager();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let first_token = format!("deployed-version-token-{index}-aaaaaaaaaaaa");
        let (first_version, arn) = write_version(
            &router,
            case,
            row,
            "CreateSecret",
            row.first,
            &first_token,
        )
        .await;
        let held = value_at_the_source(&router, case, row, &first_version).await;
        assert_eq!(
            held,
            row.first,
            "case {case:?}: the source must hold the value that was written, got {:?}",
            String::from_utf8_lossy(&held)
        );

        let location_uri = match row.named_by {
            NamedBy::Name => format!("secretsmanager://{}", row.secret_name),
            NamedBy::Arn => format!("secretsmanager://{arn}"),
        };
        let application = create_application(&router, &format!("secret-source-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let strategy =
            instant_deployment_strategy(&router, &format!("instant-secret-{index}")).await;
        let profile = create_profile_from(
            &router,
            &application,
            case,
            &json!({
                "Name": format!("secret-source-profile-{index}"),
                "LocationUri": location_uri,
                "RetrievalRoleArn": RETRIEVAL_ROLE,
                "Type": "AWS.Freeform",
            }),
        )
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));

        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &first_version,
        )
        .await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: StartDeployment({first_version:?}) must be accepted, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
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
            settled["State"],
            json!("COMPLETE"),
            "case {case:?}: the deployment must complete, got {settled}"
        );

        // This service's own reader.
        let read = get_configuration(&router, &application, &environment, &profile).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetConfiguration must answer 200, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.body.as_ref(),
            row.first,
            "case {case:?}: expected the deployed secret version's value {:?}, got {:?}",
            String::from_utf8_lossy(row.first),
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.header("Configuration-Version").as_deref(),
            Some(first_version.as_str()),
            "case {case:?}: expected the deployed VersionId {first_version:?} reported back, got \
             {:?}",
            read.header("Configuration-Version")
        );
        assert_eq!(
            read.header("Content-Type").as_deref(),
            Some(row.member.content_type()),
            "case {case:?}: expected the media type of the value's member {:?}, got {:?}",
            row.member.content_type(),
            read.header("Content-Type")
        );

        // The data plane, where a running application reads it.
        let token = start_session(&router, case, &application, &environment, &profile).await;
        let (served, content_type) = poll(&router, case, &token).await;
        assert_eq!(
            served,
            row.first,
            "case {case:?}: the first poll must serve the deployed value {:?}, got {:?}",
            String::from_utf8_lossy(row.first),
            String::from_utf8_lossy(&served)
        );
        assert_eq!(
            content_type.as_deref(),
            Some(row.member.content_type()),
            "case {case:?}: the poll must describe the bytes with {:?}, got {content_type:?}",
            row.member.content_type()
        );

        // A later write at the source mints a version of its own and leaves the deployed one
        // where it was, so neither reader serves it until a deployment names it.
        let second_token = format!("later-version-token-{index}-aaaaaaaaaaaaaa");
        let (second_version, _) = write_version(
            &router,
            case,
            row,
            "PutSecretValue",
            row.second,
            &second_token,
        )
        .await;
        assert_ne!(
            second_version, first_version,
            "case {case:?}: the second write must mint a version of its own"
        );
        let read = get_configuration(&router, &application, &environment, &profile).await;
        assert_eq!(
            read.body.as_ref(),
            row.first,
            "case {case:?}: the deployment stays pinned to {first_version:?}, got {:?}",
            String::from_utf8_lossy(&read.body)
        );

        // Once a deployment names the newer version, both readers serve it.
        let promoted = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &second_version,
        )
        .await;
        assert_eq!(
            promoted.status,
            201,
            "case {case:?}: StartDeployment({second_version:?}) must be accepted, got {} / {}",
            promoted.status,
            String::from_utf8_lossy(&promoted.body)
        );
        deployment_in_state(
            &router,
            case,
            &application,
            &environment,
            2,
            TERMINAL_DEPLOYMENT_STATES,
        )
        .await;
        let read = get_configuration(&router, &application, &environment, &profile).await;
        assert_eq!(
            read.body.as_ref(),
            row.second,
            "case {case:?}: expected the newly deployed value {:?}, got {:?}",
            String::from_utf8_lossy(row.second),
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.header("Configuration-Version").as_deref(),
            Some(second_version.as_str()),
            "case {case:?}: expected VersionId {second_version:?} reported back, got {:?}",
            read.header("Configuration-Version")
        );
        let fresh = start_session(&router, case, &application, &environment, &profile).await;
        let (served, _) = poll(&router, case, &fresh).await;
        assert_eq!(
            served,
            row.second,
            "case {case:?}: a fresh session must be served {:?}, got {:?}",
            String::from_utf8_lossy(row.second),
            String::from_utf8_lossy(&served)
        );
    }
}

/// RULE (above): AppConfig resolves the version a deployment names AT THE SOURCE before it
/// records the deployment, so a `VersionId` the secret never minted is refused there and then
/// — `ResourceNotFoundException`, in AppConfig's own sentence for a secret source it could not
/// resolve, naming the location the profile points at — and nothing is deployed.
///
/// The rows differ along the identifier the deployment names: one no write ever used, and the
/// id of a version of ANOTHER secret, which this secret still holds none under.
#[tokio::test]
async fn a_deployment_of_a_secret_version_the_secret_never_minted_is_refused() {
    let router = router_with_secrets_manager();
    let row = &ROWS[0];
    let (held_version, _) = write_version(
        &router,
        "the deployed secret",
        row,
        "CreateSecret",
        row.first,
        "never-minted-held-token-aaaaaaaaaa",
    )
    .await;
    let other = Row {
        case: "another secret",
        secret_name: "other-fleet-config",
        ..*row
    };
    let (other_version, _) = write_version(
        &router,
        "another secret",
        &other,
        "CreateSecret",
        row.second,
        "never-minted-other-token-aaaaaaaaa",
    )
    .await;

    let location_uri = format!("secretsmanager://{}", row.secret_name);
    let application = create_application(&router, "secret-missing-version-app").await;
    let environment = create_environment(&router, &application, "production").await;
    let strategy = instant_deployment_strategy(&router, "instant-secret-missing").await;
    let profile = create_profile_from(
        &router,
        &application,
        "the deployed secret",
        &json!({
            "Name": "secret-missing-version-profile",
            "LocationUri": location_uri,
            "RetrievalRoleArn": RETRIEVAL_ROLE,
        }),
    )
    .await
    .string("Id")
    .expect("the profile answered no Id");

    let rows: &[(&str, &str)] = &[
        (
            "an identifier no write ever used",
            "11111111-2222-3333-4444-555555555555",
        ),
        ("a version id of another secret", other_version.as_str()),
    ];
    for (case, configuration_version) in rows {
        let refused = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            configuration_version,
        )
        .await;
        assert_eq!(
            refused.status,
            404,
            "case {case:?}: StartDeployment({configuration_version:?}) must be refused 404, got \
             {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.error_code().ends_with("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            refused.error_code()
        );
        let message = refused.string("Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("Secret {location_uri} not found"),
            "case {case:?}: expected AppConfig's own sentence for a secret source it could not \
             resolve, got {message:?}"
        );
    }

    // Nothing was deployed, so the version the secret DOES hold still deploys as the first
    // deployment of this environment.
    let accepted = start_deployment(
        &router,
        &application,
        &environment,
        &profile,
        &strategy,
        &held_version,
    )
    .await;
    assert_eq!(
        accepted.status,
        201,
        "case \"the version the secret holds\": StartDeployment({held_version:?}) must be \
         accepted, got {} / {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    assert_eq!(
        accepted.json()["DeploymentNumber"].as_i64(),
        Some(1),
        "case \"the version the secret holds\": the refusals must consume no deployment number, \
         got {}",
        accepted.json()
    );
}

/// RULE (above): a feature-flags profile's flag document lives in AppConfig's own hosted
/// store, so `Type` `AWS.AppConfig.FeatureFlags` is admitted only with `LocationUri` `hosted`
/// — every other store is refused `BadRequestException`, and the refusal states the type the
/// rule is about and the one location such a profile may carry.
///
/// The rows differ along which store the location names — each of the documented non-hosted
/// forms — and the hosted store itself, which is the one value admitted. A profile of any
/// other `Type` is admitted at every one of them, so the refusal is about the PAIR and not
/// about the location alone.
#[tokio::test]
async fn a_feature_flags_profile_is_refused_outside_the_hosted_store() {
    /// The clause such a create is refused with; see
    /// `state::location_uri_refusal_for_type`.
    const REFUSAL: &str = "ConfigurationProfiles of type 'AWS.AppConfig.FeatureFlags' can only \
                           have a locationUri of 'hosted'";

    let router = router_with_secrets_manager();
    let application = create_application(&router, "feature-flags-location-app").await;
    // The freeform profile each row also creates at the same location is REACHED before it is
    // recorded, so the secret the Secrets Manager row points at has to be one this emulator's
    // Secrets Manager holds (`state::source_retrieval::secret`); every other store named below has
    // no service mounted beside AppConfig here, so nothing is established about what it holds.
    write_version(
        &router,
        "the location the rows point at",
        &ROWS[0],
        "CreateSecret",
        ROWS[0].first,
        "feature-flags-location-token-aaaa",
    )
    .await;

    // Every documented `LocationUri` form
    // (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`),
    // with whether a feature-flags profile may be created at it.
    let rows: &[(&str, &str, bool)] = &[
        ("the hosted store", "hosted", true),
        (
            "a Secrets Manager secret",
            "secretsmanager://fleet-config",
            false,
        ),
        (
            "a Parameter Store parameter",
            "ssm-parameter://fleet-config",
            false,
        ),
        (
            "an Amazon S3 object",
            "s3://fleet-config-objects/flags.json",
            false,
        ),
        (
            "a CodePipeline pipeline",
            "codepipeline://fleet-pipeline",
            false,
        ),
        (
            "an SSM document",
            "ssm-document://fleet-flags",
            false,
        ),
    ];
    for (index, (case, location_uri, admitted)) in rows.iter().enumerate() {
        let body = |profile_type: &str, name: String| {
            let mut body = json!({
                "Name": name,
                "LocationUri": location_uri,
                "Type": profile_type,
            });
            if state::location_uri_requires_retrieval_role(location_uri) {
                body["RetrievalRoleArn"] = json!(RETRIEVAL_ROLE);
            }
            body
        };
        let answered = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/configurationprofiles"),
            &body(
                "AWS.AppConfig.FeatureFlags",
                format!("flags-profile-{index}"),
            ),
        )
        .await;
        if *admitted {
            assert_eq!(
                answered.status,
                201,
                "case {case:?}: a feature-flags profile must be created, got {} / {}",
                answered.status,
                String::from_utf8_lossy(&answered.body)
            );
        } else {
            assert_eq!(
                answered.status,
                400,
                "case {case:?}: a feature-flags profile must be refused 400, got {} / {}",
                answered.status,
                String::from_utf8_lossy(&answered.body)
            );
            assert!(
                answered.error_code().ends_with("BadRequestException"),
                "case {case:?}: expected BadRequestException, got {:?}",
                answered.error_code()
            );
            assert_eq!(
                answered.string("Message").as_deref(),
                Some(REFUSAL),
                "case {case:?}: expected {REFUSAL:?}, got {:?}",
                answered.string("Message")
            );
        }

        // The same location carries a freeform profile, so what the refusal is about is the
        // pair and not the store.
        let freeform = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/configurationprofiles"),
            &body("AWS.Freeform", format!("freeform-profile-{index}")),
        )
        .await;
        assert_eq!(
            freeform.status,
            201,
            "case {case:?}: a freeform profile must be created at the same location, got {} / {}",
            freeform.status,
            String::from_utf8_lossy(&freeform.body)
        );
    }
}
