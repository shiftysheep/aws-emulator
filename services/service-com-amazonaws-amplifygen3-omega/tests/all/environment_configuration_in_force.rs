// SPDX-License-Identifier: CC0-1.0

//! What an environment read reports about the configuration IN FORCE, end to end over the
//! wire, for an environment however it came to exist and after any number of updates.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol, the boundary constraint
//! validation and the handlers all run — and asserts the response BODY, which is the only
//! thing a client can see.
//!
//! The rule under test: every setting `GetEnvironmentResponse` models for an environment —
//! its gradual-rollout schedule, its VPC wiring, its web hosting settings (the alias
//! routing and the version skew protection) and its last-updated instant — is part of the
//! environment's record from the moment it is created, with this service's own defaults
//! for whatever the create request did not name, and the IAM role identity it reports is
//! the one the LAST request to name it supplied. So a read projects all of those members
//! whichever call created the environment, and reports the role ARN and permission mode of
//! the create or of the most recent update rather than the creation-time values.
//!
//! The rows differ along what the rule generalises over: which call created the
//! environment, whether the create named a permission mode, a rollout preset, a network
//! connector or alias routing of its own, and how many updates have since named the role
//! identity or the web settings.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::state::{
    DEFAULT_ALIAS_ROUTING_MODE, DEFAULT_PERMISSION_MODE, DEFAULT_ROLLOUT_PRESET,
    DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS, FULL_PERMISSION_MODE,
    SKEW_PROTECTION_ENABLED,
};
use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The names `CreateApp` gives the environments it creates with an app, from
/// `state::default_environment_name`.
const PRODUCTION_ENVIRONMENT: &str = "production";
const PREVIEW_ENVIRONMENT: &str = "preview";

/// The members `GetEnvironmentResponse` carries for every stored environment: the ones the
/// model makes `@required` plus the four whose value every environment has from the moment
/// it is created (`smithy_query query="operation" operation="GetEnvironment"`).
const ALWAYS_PROJECTED: &[&str] = &[
    "AppName",
    "EnvironmentName",
    "EnvironmentArn",
    "Type",
    "EnvironmentRoleArn",
    "EnvironmentRolePermissionMode",
    "CreatedAt",
    "UpdatedAt",
    "GradualRolloutConfig",
    "NetworkConfig",
    "Web",
];

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These requests carry an unverifiable placeholder signature: this suite tests the
    // operations, not SigV4.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one request through the router, exactly as the server front door does, and answer
/// its status and body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("amplifygen3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("the request builds"))
        .await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, body)
}

/// Send one request, assert it succeeded and answer its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answered) = send(router, method, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {method} {path}, got {status} {answered:?}"
    );
    answered
}

/// The IAM role an environment runs under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str, suffix: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}-{suffix}")
}

/// A network connector ARN, in the form `state::ARN_SERVICE`'s resources carry.
fn connector_arn(name: &str) -> String {
    format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:network-connector/{name}")
}

/// One row: an environment, how it came to exist, and the configuration a read of it must
/// report before anything updates it.
struct Row {
    case: &'static str,
    /// The app this environment belongs to, and the `CreateApp` body that creates it.
    app_name: &'static str,
    app: Value,
    /// The `CreateEnvironment` body that adds the environment, for a row whose environment
    /// is not one `CreateApp` created.
    added_environment: Option<Value>,
    environment_name: &'static str,
    environment_type: &'static str,
    role_arn: String,
    permission_mode: &'static str,
    gradual_rollout: Value,
    network: Value,
    alias: Value,
    skew: Value,
}

/// The gradual rollout, alias routing and skew protection an environment created without
/// any of them stated carries, from this service's own documented defaults.
fn default_rollout() -> Value {
    json!({"PresetConfig": {"Preset": DEFAULT_ROLLOUT_PRESET}})
}

fn default_alias() -> Value {
    json!({"RoutingMode": DEFAULT_ALIAS_ROUTING_MODE})
}

fn default_skew() -> Value {
    json!({
        "Status": SKEW_PROTECTION_ENABLED,
        "CookieMaxAgeSeconds": DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS,
    })
}

/// The rows: the four ways an environment of this service comes to exist, each naming a
/// different part of the configuration at create time.
fn rows() -> Vec<Row> {
    // An app whose two default environments name only the role each runs under.
    let plain_defaults = |app_name: &str| {
        json!([
            {
                "EnvironmentType": "PRODUCTION",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "prod")},
            },
            {
                "EnvironmentType": "PREVIEW",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "preview")},
            },
        ])
    };

    vec![
        Row {
            case: "a default environment whose permissions config names no mode",
            app_name: "plain-defaults",
            app: json!({
                "AppName": "plain-defaults",
                "DefaultEnvironmentsConfiguration": plain_defaults("plain-defaults"),
            }),
            added_environment: None,
            environment_name: PRODUCTION_ENVIRONMENT,
            environment_type: "PRODUCTION",
            role_arn: role_arn("plain-defaults", "prod"),
            // "The permission mode for the environment's IAM role. The default is SCOPED."
            permission_mode: DEFAULT_PERMISSION_MODE,
            gradual_rollout: default_rollout(),
            network: json!({}),
            alias: default_alias(),
            skew: default_skew(),
        },
        Row {
            case: "a default environment created FULL and wired to a build connector",
            app_name: "wired-defaults",
            app: json!({
                "AppName": "wired-defaults",
                "DefaultEnvironmentsConfiguration": [
                    {
                        "EnvironmentType": "PRODUCTION",
                        "EnvironmentPermissionsConfig": {
                            "ExecutionRoleArn": role_arn("wired-defaults", "prod"),
                        },
                    },
                    {
                        "EnvironmentType": "PREVIEW",
                        "EnvironmentPermissionsConfig": {
                            "ExecutionRoleArn": role_arn("wired-defaults", "preview"),
                            "PermissionMode": FULL_PERMISSION_MODE,
                        },
                        "EnvironmentNetworkConfig": {
                            "BuildNetworkConnectorArn": connector_arn("build"),
                        },
                    },
                ],
            }),
            added_environment: None,
            environment_name: PREVIEW_ENVIRONMENT,
            environment_type: "PREVIEW",
            role_arn: role_arn("wired-defaults", "preview"),
            permission_mode: FULL_PERMISSION_MODE,
            gradual_rollout: default_rollout(),
            network: json!({"BuildNetworkConnectorArn": connector_arn("build")}),
            alias: default_alias(),
            skew: default_skew(),
        },
        Row {
            case: "an added environment naming only the members the model requires",
            app_name: "bare-added",
            app: json!({
                "AppName": "bare-added",
                "DefaultEnvironmentsConfiguration": plain_defaults("bare-added"),
            }),
            added_environment: Some(json!({
                "EnvironmentName": "staging",
                "EnvironmentRoleArn": role_arn("bare-added", "staging"),
            })),
            environment_name: "staging",
            environment_type: "CUSTOM",
            role_arn: role_arn("bare-added", "staging"),
            permission_mode: DEFAULT_PERMISSION_MODE,
            gradual_rollout: default_rollout(),
            network: json!({}),
            alias: default_alias(),
            skew: default_skew(),
        },
        Row {
            case: "an added environment naming its rollout, alias routing and compute connector",
            app_name: "configured-added",
            app: json!({
                "AppName": "configured-added",
                "DefaultEnvironmentsConfiguration": plain_defaults("configured-added"),
            }),
            added_environment: Some(json!({
                "EnvironmentName": "canary",
                "EnvironmentRoleArn": role_arn("configured-added", "canary"),
                "EnvironmentRolePermissionMode": FULL_PERMISSION_MODE,
                "GradualRolloutConfig": {"PresetConfig": {"Preset": "CANARY_10_PERCENT_5_MINUTES"}},
                "Web": {"EnvironmentAliasConfig": {"RoutingMode": "MANUAL"}},
                "NetworkConfig": {"ComputeNetworkConnectorArn": connector_arn("compute")},
            })),
            environment_name: "canary",
            environment_type: "CUSTOM",
            role_arn: role_arn("configured-added", "canary"),
            permission_mode: FULL_PERMISSION_MODE,
            gradual_rollout: json!({"PresetConfig": {"Preset": "CANARY_10_PERCENT_5_MINUTES"}}),
            network: json!({"ComputeNetworkConnectorArn": connector_arn("compute")}),
            alias: json!({"RoutingMode": "MANUAL"}),
            // A create request cannot name the skew protection status of an environment
            // this service creates, so every environment starts with the service's own.
            skew: default_skew(),
        },
    ]
}

/// One `UpdateEnvironment` applied to the row's environment, and what it changes about
/// the configuration in force: a member it leaves `None` is one this update does not name,
/// so the value already in force stays.
struct Step {
    label: &'static str,
    body: Value,
    role_arn: Option<String>,
    permission_mode: Option<&'static str>,
    skew: Option<Value>,
}

/// What a read of the environment must report at this point in the row.
struct Expected {
    environment_type: &'static str,
    role_arn: String,
    permission_mode: String,
    gradual_rollout: Value,
    network: Value,
    alias: Value,
    skew: Value,
}

/// Read the environment and assert it projects every modelled member and the configuration
/// `expected` says is in force; answer the `UpdatedAt` instant it reported.
async fn assert_projection(
    router: &MultiServiceRouter,
    case: &str,
    app_name: &str,
    environment_name: &str,
    expected: &Expected,
) -> f64 {
    let path = format!("/apps/{app_name}/environments/{environment_name}");
    let environment = ok(router, case, "GET", &path, None).await;

    for member in ALWAYS_PROJECTED {
        assert!(
            environment.get(member).is_some_and(|value| !value.is_null()),
            "case {case:?}: expected the read to project {member}, got {:?}",
            environment.get(member)
        );
    }
    assert_eq!(
        environment["AppName"].as_str(),
        Some(app_name),
        "case {case:?}: expected the holding app's name, got {:?}",
        environment["AppName"]
    );
    assert_eq!(
        environment["EnvironmentName"].as_str(),
        Some(environment_name),
        "case {case:?}: expected the stored environment name, got {:?}",
        environment["EnvironmentName"]
    );
    assert_eq!(
        environment["EnvironmentArn"].as_str(),
        Some(
            format!(
                "arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/{app_name}/environment/\
                 {environment_name}"
            )
            .as_str()
        ),
        "case {case:?}: expected the environment ARN under the app's, got {:?}",
        environment["EnvironmentArn"]
    );
    assert_eq!(
        environment["Type"].as_str(),
        Some(expected.environment_type),
        "case {case:?}: expected Type {}, got {:?}",
        expected.environment_type,
        environment["Type"]
    );
    assert_eq!(
        environment["EnvironmentRoleArn"].as_str(),
        Some(expected.role_arn.as_str()),
        "case {case:?}: expected the role ARN in force, got {:?}",
        environment["EnvironmentRoleArn"]
    );
    assert_eq!(
        environment["EnvironmentRolePermissionMode"].as_str(),
        Some(expected.permission_mode.as_str()),
        "case {case:?}: expected the permission mode in force, got {:?}",
        environment["EnvironmentRolePermissionMode"]
    );
    assert_eq!(
        environment["GradualRolloutConfig"], expected.gradual_rollout,
        "case {case:?}: expected the rollout schedule in force, got {:?}",
        environment["GradualRolloutConfig"]
    );
    assert_eq!(
        environment["NetworkConfig"], expected.network,
        "case {case:?}: expected the VPC wiring in force, got {:?}",
        environment["NetworkConfig"]
    );
    assert_eq!(
        environment["Web"]
            .get("EnvironmentAliasConfig")
            .cloned()
            .unwrap_or(Value::Null),
        expected.alias,
        "case {case:?}: expected the alias routing in force, got {:?}",
        environment["Web"].get("EnvironmentAliasConfig")
    );
    assert_eq!(
        environment["Web"]
            .get("SkewProtectionConfig")
            .cloned()
            .unwrap_or(Value::Null),
        expected.skew,
        "case {case:?}: expected the skew protection in force, got {:?}",
        environment["Web"].get("SkewProtectionConfig")
    );

    let created_at = environment["CreatedAt"].as_f64().unwrap_or_default();
    let updated_at = environment["UpdatedAt"].as_f64().unwrap_or_default();
    assert!(
        created_at > 0.0,
        "case {case:?}: expected a CreatedAt instant, got {:?}",
        environment["CreatedAt"]
    );
    assert!(
        updated_at >= created_at,
        "case {case:?}: expected UpdatedAt at or after CreatedAt {created_at}, got \
         {updated_at}"
    );

    // A read reports; it changes nothing a later caller sees.
    let again = ok(router, case, "GET", &path, None).await;
    assert_eq!(
        again, environment,
        "case {case:?}: two reads of one environment must report the same thing"
    );

    updated_at
}

/// Rule: a read projects the whole configuration in force and the role identity the last
/// request to name it supplied — at create, and after every update.
#[tokio::test]
async fn an_environment_reports_the_configuration_and_role_identity_in_force() {
    for row in rows() {
        let router = emulator();
        ok(&router, row.case, "POST", "/apps", Some(&row.app)).await;
        if let Some(body) = row.added_environment.as_ref() {
            ok(
                &router,
                row.case,
                "POST",
                &format!("/apps/{}/environments", row.app_name),
                Some(body),
            )
            .await;
        }

        let mut expected = Expected {
            environment_type: row.environment_type,
            role_arn: row.role_arn.clone(),
            permission_mode: row.permission_mode.to_string(),
            gradual_rollout: row.gradual_rollout.clone(),
            network: row.network.clone(),
            alias: row.alias.clone(),
            skew: row.skew.clone(),
        };

        let case = format!("{}: as created", row.case);
        let mut previous_updated_at = assert_projection(
            &router,
            &case,
            row.app_name,
            row.environment_name,
            &expected,
        )
        .await;

        // The updates, in order. Each names some members and leaves the rest alone, so
        // what a read reports afterwards is the value the LAST request to name each
        // member supplied. Raising the mode to the full one takes the role it applies to
        // in the same request, which is why the first row names both.
        let steps = vec![
            Step {
                label: "a rotation naming a new role and raising the mode",
                body: json!({
                    "EnvironmentRoleArn": role_arn(row.app_name, "rotated"),
                    "EnvironmentRolePermissionMode": FULL_PERMISSION_MODE,
                }),
                role_arn: Some(role_arn(row.app_name, "rotated")),
                permission_mode: Some(FULL_PERMISSION_MODE),
                skew: None,
            },
            Step {
                label: "a second rotation naming only the role",
                body: json!({"EnvironmentRoleArn": role_arn(row.app_name, "rerotated")}),
                role_arn: Some(role_arn(row.app_name, "rerotated")),
                permission_mode: None,
                skew: None,
            },
            Step {
                label: "an update of the skew protection cookie alone",
                body: json!({"Web": {"SkewProtectionConfig": {
                    "Status": SKEW_PROTECTION_ENABLED,
                    "CookieMaxAgeSeconds": 3600,
                }}}),
                role_arn: None,
                permission_mode: None,
                skew: Some(
                    json!({"Status": SKEW_PROTECTION_ENABLED, "CookieMaxAgeSeconds": 3600}),
                ),
            },
            Step {
                label: "an update lowering the mode back",
                body: json!({"EnvironmentRolePermissionMode": DEFAULT_PERMISSION_MODE}),
                role_arn: None,
                permission_mode: Some(DEFAULT_PERMISSION_MODE),
                skew: None,
            },
        ];

        for step in steps {
            let case = format!("{}: after {}", row.case, step.label);
            ok(
                &router,
                &case,
                "PATCH",
                &format!(
                    "/apps/{}/environments/{}",
                    row.app_name, row.environment_name
                ),
                Some(&step.body),
            )
            .await;

            if let Some(role) = step.role_arn {
                expected.role_arn = role;
            }
            if let Some(mode) = step.permission_mode {
                expected.permission_mode = mode.to_string();
            }
            if let Some(skew) = step.skew {
                expected.skew = skew;
            }

            let updated_at = assert_projection(
                &router,
                &case,
                row.app_name,
                row.environment_name,
                &expected,
            )
            .await;
            assert!(
                updated_at >= previous_updated_at,
                "case {case:?}: expected UpdatedAt at or after the previous \
                 {previous_updated_at}, got {updated_at}"
            );
            previous_updated_at = updated_at;
        }
    }
}
