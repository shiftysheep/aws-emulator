// SPDX-License-Identifier: CC0-1.0

//! An environment's access control configuration, end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through the router the sibling
//! suite `git_repository_file_read` assembles, whose harness this suite shares — so the
//! `restJson1` protocol, the boundary constraint validation and the handler all run, and
//! asserts the response BODY.
//!
//! The rules under test:
//!
//! 1. an environment has at most one access control configuration; a read or an update
//!    addressing the configuration of an environment that has none answers the operation's
//!    modelled `ResourceNotFoundException` (HTTP 404) saying access control is not enabled on
//!    that environment of that app — never a status or error type the operation does not
//!    model — while the `@idempotent` disable of such an environment succeeds, because the
//!    environment is already in the state it asks for;
//! 2. a listing of an app's configurations reports one per environment that has one, in the
//!    order environments are addressed by name, and reports the EMPTY list — the `@required`
//!    member present and carrying nothing — for an app that has none, while a listing
//!    addressed through an app that resolves to nothing is a 404 naming it;
//! 3. a configuration round-trips: what an enable stores is what the reads report, an update
//!    replaces the members it states and keeps the ones it leaves out, and a disable takes
//!    the configuration away, after which the reads report that access control is not
//!    enabled again;
//! 4. the status every read reports is the transition the clock owes — `ENABLING`,
//!    `UPDATING` or `DISABLING` while the write is being applied, and the settled state from
//!    then on;
//! 5. `ProviderType` is the type of the identity provider the APP signs its users in with,
//!    and is absent while the app has none configured.
//!
//! The rows differ along what the rules generalise over: which environment carries the
//! configuration (one `CreateApp` made and one `CreateEnvironment` added), which arm of
//! `AccessControlRule` the request states, whether it states a `Scope` at all, which
//! identity provider the app holds, the page size a listing is walked at, and whether the
//! environment never had a configuration or has had one taken away.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="GetAccessControl,ListAccessControls,EnableAccessControl,UpdateAccessControl,DisableAccessControl",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the five routes, their members and their modelled errors.
//! * `smithy_query(query="shape",shape="AccessControlStatus,AccessControlScope,ProviderType,AccessControlRule")`
//!   — the status, scope, provider-type and rule value sets quoted below.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The names `CreateApp` gives the two environments it creates, from
/// `state::default_environment_name`.
const PRODUCTION_ENVIRONMENT: &str = "production";
const PREVIEW_ENVIRONMENT: &str = "preview";

/// The `AccessControlStatus` values a configuration of this emulator passes through, from
/// `state::ACCESS_CONTROL_STATUS_*`. Written out here rather than read from the crate so a
/// change of what a write reports is caught rather than followed.
const STATUS_ENABLING: &str = "ENABLING";
const STATUS_ENABLED: &str = "ENABLED";
const STATUS_UPDATING: &str = "UPDATING";
const STATUS_DISABLING: &str = "DISABLING";

/// Two of `AccessControlScope`'s values, which a request may state and a read reports back.
const SCOPE_ALL_DEPLOYMENTS: &str = "ALL_DEPLOYMENTS";
const SCOPE_NON_ACTIVE_DEPLOYMENTS: &str = "NON_ACTIVE_DEPLOYMENTS";

/// How long a case may wait for a transition the clock owes a written configuration.
/// Generous against the span itself, so a loaded or slow host does not fail a case that is
/// only waiting for a condition to hold.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at a condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The IAM role an environment runs under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}")
}

/// The smallest `CreateApp` request for `app_name`: the two members the model makes
/// `@required`, one entry per `AppEnvironmentType` value.
fn minimal_app(app_name: &str) -> Value {
    json!({
        "AppName": app_name,
        "DefaultEnvironmentsConfiguration": [
            {
                "EnvironmentType": "PRODUCTION",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name)},
            },
            {
                "EnvironmentType": "PREVIEW",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name)},
            },
        ],
    })
}

/// `CreateApp`, with the two environments it creates.
async fn create_app(emulator: &Emulator, app_name: &str) {
    emulator
        .send_with("POST", "/apps", Some(&minimal_app(app_name)))
        .await
        .ok(&format!("CreateApp {app_name}"));
}

/// `CreateEnvironment`, which adds a `CUSTOM` environment to an app.
async fn create_environment(emulator: &Emulator, app_name: &str, environment_name: &str) {
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(&json!({
                "EnvironmentName": environment_name,
                "EnvironmentRoleArn": role_arn(app_name),
            })),
        )
        .await
        .ok(&format!("CreateEnvironment {app_name}/{environment_name}"));
}

/// `EnableAccessControl`: `POST /apps/{AppName}/environments/{EnvironmentName}/access-control`.
async fn enable(emulator: &Emulator, app: &str, environment: &str, body: &Value) -> Reply {
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app}/environments/{environment}/access-control"),
            Some(body),
        )
        .await
}

/// `UpdateAccessControl`: `PATCH` of the same path.
async fn update(emulator: &Emulator, app: &str, environment: &str, body: &Value) -> Reply {
    emulator
        .send_with(
            "PATCH",
            &format!("/apps/{app}/environments/{environment}/access-control"),
            Some(body),
        )
        .await
}

/// `DisableAccessControl`: `DELETE` of the same path.
async fn disable(emulator: &Emulator, app: &str, environment: &str) -> Reply {
    emulator
        .send(
            "DELETE",
            &format!("/apps/{app}/environments/{environment}/access-control"),
        )
        .await
}

/// `GetAccessControl`: `GET` of the same path.
async fn get(emulator: &Emulator, app: &str, environment: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/apps/{app}/environments/{environment}/access-control"),
        )
        .await
}

/// `ListAccessControls`: `GET /apps/{AppName}/access-controls`, with `maxResults` and
/// `nextToken` when they are given.
async fn list(
    emulator: &Emulator,
    app: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Reply {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={}", percent_encoded(next_token)));
    }
    let path = format!("/apps/{app}/access-controls");
    let path = if query.is_empty() {
        path
    } else {
        format!("{path}?{}", query.join("&"))
    };
    emulator.send("GET", &path).await
}

/// `PutIdentityProviderConfig`, the write that gives the app a provider for
/// `GetAccessControl` to report the TYPE of.
async fn put_identity_provider(emulator: &Emulator, app: &str, config: &Value) {
    emulator
        .send_with(
            "PUT",
            &format!("/apps/{app}/identity-provider-config"),
            Some(&json!({
                "IdentityProviderName": "the-provider",
                "IdentityProviderConfig": config,
            })),
        )
        .await
        .ok(&format!("PutIdentityProviderConfig {app}"));
}

/// The sentence every operation answers for an environment that has no access control
/// configuration, from `state::access_control_not_enabled_message`.
fn not_enabled_message(app: &str, environment: &str) -> String {
    format!("Access control is not enabled on environment '{environment}' in app '{app}'.")
}

/// The sentence a read of an app name nothing created answers, from
/// `state::app_not_found_message`.
fn app_not_found_message(app: &str) -> String {
    format!("App with name '{app}' not found")
}

/// The sentence every operation answers for an environment name the app it addressed does
/// not hold, from `state::environment_not_found_message`. Written out here rather than read
/// from the crate so a change of the wording is caught rather than followed.
fn environment_not_found_message(app: &str, environment: &str) -> String {
    format!("Environment with name '{environment}' not found in app '{app}'")
}

/// The `AccessControls` member of a listing, asserting the response carries one at all: the
/// member is `@required`, so it is present even when the app has no configuration.
fn listed(case: &str, body: &Value) -> Vec<Value> {
    let listed = body.get("AccessControls");
    assert!(
        listed.is_some_and(Value::is_array),
        "case {case:?}: expected an AccessControls list, got {body:?}"
    );
    listed
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Read the configuration until it reports `status`, or fail once the deadline has passed:
/// the transition the clock owes is waited for by LOOKING AGAIN, never by sleeping out the
/// span.
async fn read_until_status(
    emulator: &Emulator,
    case: &str,
    app: &str,
    environment: &str,
    status: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = get(emulator, app, environment).await;
        let body = reply.ok(case).clone();
        if body["Status"].as_str() == Some(status) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the configuration never reached {status}, last read {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the configuration until the environment no longer has one, or fail once the deadline
/// has passed.
async fn read_until_gone(emulator: &Emulator, case: &str, app: &str, environment: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = get(emulator, app, environment).await;
        if reply.status != 200 {
            return reply.refused(case, 404, "ResourceNotFoundException");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the configuration was never taken away, last read {:?}",
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Rule 1: every operation addressing the access control configuration of an environment
/// that has none answers the modelled 404 saying access control is not enabled on it, and one
/// addressing an app or an environment that resolves to nothing says THAT instead.
#[tokio::test]
async fn addressing_a_configuration_that_is_not_there_is_the_modelled_404() {
    let emulator = Emulator::new();
    const APP: &str = "ac-refusals";
    create_app(&emulator, APP).await;
    create_environment(&emulator, APP, "staging").await;

    // Rows differ along which environment is addressed: both environments `CreateApp`
    // made, and one `CreateEnvironment` added.
    for environment in [PRODUCTION_ENVIRONMENT, PREVIEW_ENVIRONMENT, "staging"] {
        let expected = not_enabled_message(APP, environment);
        for (operation, reply) in [
            ("GetAccessControl", get(&emulator, APP, environment).await),
            (
                "UpdateAccessControl",
                update(&emulator, APP, environment, &json!({})).await,
            ),
        ] {
            let case = format!("{operation} on {APP}/{environment}");
            let message = reply.refused(&case, 404, "ResourceNotFoundException");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
        // A disable is `@idempotent`: an environment with no configuration is already in
        // the state the call asks for, so it succeeds and leaves the environment alone.
        let case = format!("DisableAccessControl on {APP}/{environment}");
        disable(&emulator, APP, environment).await.ok(&case);
        let message = get(&emulator, APP, environment)
            .await
            .refused(&case, 404, "ResourceNotFoundException");
        assert_eq!(
            message, expected,
            "case {case:?}: a disable of nothing must leave the environment with no \
             configuration, got {message:?}"
        );
    }

    // An environment of the app that does not exist is a different refusal: it is the
    // ENVIRONMENT that resolves to nothing, not its configuration.
    for (operation, reply) in [
        ("GetAccessControl", get(&emulator, APP, "absent").await),
        (
            "UpdateAccessControl",
            update(&emulator, APP, "absent", &json!({})).await,
        ),
        (
            "EnableAccessControl",
            enable(&emulator, APP, "absent", &json!({})).await,
        ),
    ] {
        let case = format!("{operation} on an environment nothing created");
        let message = reply.refused(&case, 404, "ResourceNotFoundException");
        assert!(
            message.contains("absent") && !message.contains("Access control is not enabled"),
            "case {case:?}: expected the refusal to name the environment, got {message:?}"
        );
    }

    // An app nothing created is the app refusal, for every one of the five routes.
    for (operation, reply) in [
        ("GetAccessControl", get(&emulator, "absent-app", "production").await),
        (
            "UpdateAccessControl",
            update(&emulator, "absent-app", "production", &json!({})).await,
        ),
        (
            "EnableAccessControl",
            enable(&emulator, "absent-app", "production", &json!({})).await,
        ),
        (
            "DisableAccessControl",
            disable(&emulator, "absent-app", "production").await,
        ),
        ("ListAccessControls", list(&emulator, "absent-app", None, None).await),
    ] {
        let case = format!("{operation} on an app nothing created");
        let message = reply.refused(&case, 404, "ResourceNotFoundException");
        assert_eq!(
            message,
            app_not_found_message("absent-app"),
            "case {case:?}: expected the unknown-app sentence, got {message:?}"
        );
    }
}

/// Rule 2: a listing reports one summary per environment that has a configuration, in name
/// order and one page at a time, and an app with none answers 200 carrying the empty list.
#[tokio::test]
async fn a_listing_reports_every_configuration_of_the_app_and_nothing_else() {
    let emulator = Emulator::new();
    const APP: &str = "ac-listing";
    const OTHER_APP: &str = "ac-listing-other";
    for app in [APP, OTHER_APP] {
        create_app(&emulator, app).await;
    }

    // An app with no configuration at all: `AccessControls` is `@required`, so the
    // response carries it and it is empty.
    for app in [APP, OTHER_APP] {
        let case = format!("{app} before anything is enabled");
        let body = list(&emulator, app, None, None).await.ok(&case).clone();
        assert!(
            listed(&case, &body).is_empty(),
            "case {case:?}: expected an empty list, got {body:?}"
        );
        assert!(
            body.get("NextToken").is_none(),
            "case {case:?}: an empty last page carries no token, got {body:?}"
        );
    }

    // Enabled in an order that is NOT the name order, so a listing that reported insertion
    // order would fail. One environment of the OTHER app too, which this app's listing must
    // not report.
    for environment in ["staging", "alpha"] {
        create_environment(&emulator, APP, environment).await;
    }
    for environment in [PRODUCTION_ENVIRONMENT, "staging", "alpha"] {
        enable(&emulator, APP, environment, &json!({}))
            .await
            .ok(&format!("enable {APP}/{environment}"));
    }
    enable(&emulator, OTHER_APP, PREVIEW_ENVIRONMENT, &json!({}))
        .await
        .ok("enable the other app's preview environment");

    let mut expected = vec!["alpha", PRODUCTION_ENVIRONMENT, "staging"];
    expected.sort_unstable();

    // Page sizes spanning the span of pagings: one at a time, two unequal pages, a whole
    // page at once, a page larger than the collection, and no `MaxResults` at all.
    for max_results in [Some(1), Some(2), Some(3), Some(50), None] {
        let case = format!("maxResults {max_results:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..=expected.len() + 1 {
            let body = list(&emulator, APP, max_results, token.as_deref())
                .await
                .ok(&case)
                .clone();
            let page = listed(&case, &body);
            if let Some(size) = max_results {
                assert!(
                    page.len() <= size as usize,
                    "case {case:?}: a page holds more than {size}, got {}",
                    page.len()
                );
            }
            for summary in &page {
                walked.push(
                    summary["EnvironmentName"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
                assert_eq!(
                    summary["Status"].as_str(),
                    Some(STATUS_ENABLING),
                    "case {case:?}: expected the status the enable started, got {summary:?}"
                );
                assert!(
                    summary["EnabledAt"].as_f64().is_some_and(|at| at > 0.0),
                    "case {case:?}: expected an EnabledAt instant, got {summary:?}"
                );
                // `AccessControlSummary` models no `StatusReason` and no `UpdatedAt`.
                for member in ["StatusReason", "UpdatedAt", "AppName"] {
                    assert!(
                        summary.get(member).is_none(),
                        "case {case:?}: AccessControlSummary models no {member}, got {summary:?}"
                    );
                }
            }
            match body.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => token = Some(next.to_string()),
            }
        }
        assert_eq!(
            walked, expected,
            "case {case:?}: expected every configuration once in name order, got {walked:?}"
        );
    }

    // A token this listing did not issue names no position in it.
    let other_token = list(&emulator, APP, Some(1), None)
        .await
        .ok("the first page")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();
    let environments_token = emulator
        .send("GET", &format!("/apps/{APP}/environments?maxResults=1"))
        .await
        .ok("the first page of environments")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();
    for (case, token) in [
        ("a plain environment name", "alpha".to_string()),
        ("a token issued for the environment listing", environments_token),
    ] {
        list(&emulator, APP, Some(1), Some(&token))
            .await
            .refused(case, 400, "ValidationException");
    }
    // The token this listing DID issue still resumes it, so the refusals above are about
    // the token and not about the operation.
    list(&emulator, APP, Some(1), Some(&other_token))
        .await
        .ok("the page the issued token resumes");
}

/// Rules 3, 4 and 5: what an enable stores is what the reads report, an update replaces only
/// the members it states, a disable takes the configuration away, every status is the
/// transition the clock owes, and `ProviderType` is the app's provider's type.
#[tokio::test]
async fn a_configuration_round_trips_through_the_reads() {
    let emulator = Emulator::new();

    /// One enable request, and what the reads must then report.
    struct Row {
        case: &'static str,
        app: &'static str,
        /// The environment the configuration is enabled on: one `CreateApp` made, and one
        /// `CreateEnvironment` added.
        environment: &'static str,
        /// The app's identity provider configuration, whose type a read reports — or `None`
        /// for an app that holds none.
        identity_provider: Option<Value>,
        expected_provider_type: Option<&'static str>,
        /// The `Scope` the enable states, if any.
        scope: Option<&'static str>,
        /// The `Rule` the enable states: both arms of the union, and no rule at all.
        rule: Option<Value>,
    }

    let rows = vec![
        Row {
            case: "any authenticated user, on the environment CreateApp made",
            app: "ac-any-user",
            environment: PRODUCTION_ENVIRONMENT,
            identity_provider: Some(json!({"IamIdentityCenter": {
                "InstanceArn": format!("arn:aws:sso:::instance/ssoins-{ACCOUNT}"),
                "GroupId": "11111111-2222-3333-4444-555555555555",
            }})),
            expected_provider_type: Some("IAM_IDENTITY_CENTER"),
            scope: Some(SCOPE_ALL_DEPLOYMENTS),
            rule: Some(json!({"AnyAuthenticatedUser": {}})),
        },
        Row {
            case: "matching user claims, on an environment CreateEnvironment added",
            app: "ac-user-claims",
            environment: "staging",
            identity_provider: Some(json!({"Oidc": {
                "IssuerUrl": "https://login.example.test/oidc",
                "ClientId": "a-client",
                "ClientSecret": "a-secret",
                "AuthorizationEndpoint": "https://login.example.test/oidc/authorize",
                "TokenEndpoint": "https://login.example.test/oidc/token",
            }})),
            expected_provider_type: Some("OIDC"),
            scope: Some(SCOPE_NON_ACTIVE_DEPLOYMENTS),
            rule: Some(json!({"UserClaims": [
                {"Key": "email", "Operator": "ENDS_WITH", "Value": "@example.test"},
                {"Key": "groups", "Value": "engineering"},
            ]})),
        },
        Row {
            case: "neither scope nor rule stated, on an app with no identity provider",
            app: "ac-bare",
            environment: PREVIEW_ENVIRONMENT,
            identity_provider: None,
            expected_provider_type: None,
            scope: None,
            rule: None,
        },
    ];

    for row in rows {
        let case = row.case;
        create_app(&emulator, row.app).await;
        if row.environment != PRODUCTION_ENVIRONMENT && row.environment != PREVIEW_ENVIRONMENT {
            create_environment(&emulator, row.app, row.environment).await;
        }
        if let Some(config) = &row.identity_provider {
            put_identity_provider(&emulator, row.app, config).await;
        }

        let mut request = json!({});
        if let Some(scope) = row.scope {
            request["Scope"] = json!(scope);
        }
        if let Some(rule) = &row.rule {
            request["Rule"] = rule.clone();
        }
        let enabled = enable(&emulator, row.app, row.environment, &request)
            .await
            .ok(case)
            .clone();
        assert_eq!(
            enabled["Status"].as_str(),
            Some(STATUS_ENABLING),
            "case {case:?}: an enable reports the transition it started, got {enabled:?}"
        );
        assert!(
            enabled.get("StatusReason").is_none(),
            "case {case:?}: a configuration being applied carries no StatusReason, got \
             {enabled:?}"
        );

        // Rule 4: a caller reading straight after the call still sees the transition.
        let reading = get(&emulator, row.app, row.environment).await;
        let read = reading.ok(case).clone();
        assert_eq!(
            read["Status"].as_str(),
            Some(STATUS_ENABLING),
            "case {case:?}: expected {STATUS_ENABLING} straight after the enable, got {read:?}"
        );

        // Rule 3: every member the read reports is the one the enable stored.
        assert_eq!(
            (read["AppName"].as_str(), read["EnvironmentName"].as_str()),
            (Some(row.app), Some(row.environment)),
            "case {case:?}: expected the read to name what was addressed, got {read:?}"
        );
        assert_eq!(
            read.get("Scope").and_then(Value::as_str),
            row.scope,
            "case {case:?}: expected scope {:?}, got {:?}",
            row.scope,
            read.get("Scope")
        );
        assert_eq!(
            read.get("Rule"),
            row.rule.as_ref(),
            "case {case:?}: expected rule {:?}, got {:?}",
            row.rule,
            read.get("Rule")
        );
        // Rule 5.
        assert_eq!(
            read.get("ProviderType").and_then(Value::as_str),
            row.expected_provider_type,
            "case {case:?}: expected provider type {:?}, got {:?}",
            row.expected_provider_type,
            read.get("ProviderType")
        );
        let enabled_at = read["EnabledAt"].as_f64();
        assert!(
            enabled_at.is_some_and(|at| at > 0.0),
            "case {case:?}: expected an EnabledAt instant, got {read:?}"
        );

        // Rule 4: the configuration settles on its own, with nothing but the clock passing.
        let settled = read_until_status(&emulator, case, row.app, row.environment, STATUS_ENABLED)
            .await;
        assert_eq!(
            settled["EnabledAt"].as_f64(),
            enabled_at,
            "case {case:?}: settling must not move the instant access control was enabled"
        );
        assert_eq!(
            settled.get("Rule"),
            row.rule.as_ref(),
            "case {case:?}: settling must not change the stored rule, got {settled:?}"
        );

        // Rule 2: the listing reports the configuration the read reports, projected onto
        // the summary.
        let body = list(&emulator, row.app, None, None).await.ok(case).clone();
        let summaries = listed(case, &body);
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: expected the one configuration of this app, got {summaries:?}"
        );
        for member in ["EnvironmentName", "ProviderType", "Scope", "Rule", "Status", "EnabledAt"] {
            assert_eq!(
                summaries[0].get(member),
                settled.get(member),
                "case {case:?}: expected the summary's {member} to be the stored one {:?}, got \
                 {:?}",
                settled.get(member),
                summaries[0].get(member)
            );
        }

        // Rule 3: an update replaces the member it states and keeps the one it leaves out.
        let updated = update(
            &emulator,
            row.app,
            row.environment,
            &json!({"Scope": SCOPE_NON_ACTIVE_DEPLOYMENTS}),
        )
        .await
        .ok(case)
        .clone();
        assert_eq!(
            updated["Status"].as_str(),
            Some(STATUS_UPDATING),
            "case {case:?}: an update reports the transition it started, got {updated:?}"
        );
        let read = get(&emulator, row.app, row.environment).await.ok(case).clone();
        assert_eq!(
            read["Scope"].as_str(),
            Some(SCOPE_NON_ACTIVE_DEPLOYMENTS),
            "case {case:?}: expected the stated scope, got {read:?}"
        );
        assert_eq!(
            read.get("Rule"),
            row.rule.as_ref(),
            "case {case:?}: an update must keep a rule it does not state, got {read:?}"
        );
        assert_eq!(
            read["EnabledAt"].as_f64(),
            enabled_at,
            "case {case:?}: an update must keep the instant access control was enabled"
        );
        let settled =
            read_until_status(&emulator, case, row.app, row.environment, STATUS_ENABLED).await;
        assert_eq!(
            settled["Scope"].as_str(),
            Some(SCOPE_NON_ACTIVE_DEPLOYMENTS),
            "case {case:?}: expected the updated scope once settled, got {settled:?}"
        );

        // Rule 3 and 4: a disable reports `DISABLING` while it is applied and leaves the
        // environment with no configuration, after which every read says so again.
        disable(&emulator, row.app, row.environment)
            .await
            .ok(case);
        let read = get(&emulator, row.app, row.environment).await.ok(case).clone();
        assert_eq!(
            read["Status"].as_str(),
            Some(STATUS_DISABLING),
            "case {case:?}: expected {STATUS_DISABLING} straight after the disable, got {read:?}"
        );
        let message = read_until_gone(&emulator, case, row.app, row.environment).await;
        assert_eq!(
            message,
            not_enabled_message(row.app, row.environment),
            "case {case:?}: expected the not-enabled sentence once the disable settled, got \
             {message:?}"
        );
        let body = list(&emulator, row.app, None, None).await.ok(case).clone();
        assert!(
            listed(case, &body).is_empty(),
            "case {case:?}: a disabled configuration is reported by no listing, got {body:?}"
        );
        // Rule 1: and the environment can have access control enabled on it again.
        enable(&emulator, row.app, row.environment, &json!({}))
            .await
            .ok(case);
    }
}

/// Rule 1 and 3: an enable addressing an environment that already has a configuration
/// conflicts with it, while a retry carrying the same `ClientToken` is that one request
/// arriving twice and changes nothing.
#[tokio::test]
async fn a_second_enable_conflicts_and_a_retried_one_does_not() {
    let emulator = Emulator::new();
    const APP: &str = "ac-idempotency";
    create_app(&emulator, APP).await;

    let request = json!({
        "Scope": SCOPE_ALL_DEPLOYMENTS,
        "Rule": {"AnyAuthenticatedUser": {}},
        "ClientToken": "the-one-request",
    });
    enable(&emulator, APP, PRODUCTION_ENVIRONMENT, &request)
        .await
        .ok("the first enable");
    let stored = get(&emulator, APP, PRODUCTION_ENVIRONMENT)
        .await
        .ok("the stored configuration")
        .clone();

    // The same request again is the same request: it answers the status the configuration
    // already carries and leaves it exactly as it is.
    enable(&emulator, APP, PRODUCTION_ENVIRONMENT, &request)
        .await
        .ok("the retried enable");
    let after_retry = get(&emulator, APP, PRODUCTION_ENVIRONMENT)
        .await
        .ok("the configuration after the retry")
        .clone();
    assert_eq!(
        after_retry["EnabledAt"].as_f64(),
        stored["EnabledAt"].as_f64(),
        "a retry must not move the instant access control was enabled, got {after_retry:?}"
    );
    assert_eq!(
        after_retry.get("Scope"),
        stored.get("Scope"),
        "a retry must leave the stored scope alone, got {after_retry:?}"
    );

    // Rows differ along what the second enable states: another token, and no token at all.
    for (case, body) in [
        (
            "an enable carrying another token",
            json!({"ClientToken": "another-request"}),
        ),
        ("an enable carrying no token", json!({})),
    ] {
        let message = enable(&emulator, APP, PRODUCTION_ENVIRONMENT, &body)
            .await
            .refused(case, 409, "ConflictException");
        assert!(
            message.contains(PRODUCTION_ENVIRONMENT) && message.contains(APP),
            "case {case:?}: expected the conflict to name what is already enabled, got \
             {message:?}"
        );
    }

    // An update retried under its own token is the same request too.
    let update_request = json!({
        "Scope": SCOPE_NON_ACTIVE_DEPLOYMENTS,
        "ClientToken": "the-one-update",
    });
    update(&emulator, APP, PRODUCTION_ENVIRONMENT, &update_request)
        .await
        .ok("the first update");
    let updated = get(&emulator, APP, PRODUCTION_ENVIRONMENT)
        .await
        .ok("the updated configuration")
        .clone();
    update(&emulator, APP, PRODUCTION_ENVIRONMENT, &update_request)
        .await
        .ok("the retried update");
    let after_retry = get(&emulator, APP, PRODUCTION_ENVIRONMENT)
        .await
        .ok("the configuration after the retried update")
        .clone();
    assert_eq!(
        after_retry["UpdatedAt"].as_f64(),
        updated["UpdatedAt"].as_f64(),
        "a retried update must not move the instant the configuration was written, got \
         {after_retry:?}"
    );
}

/// Rule 1, at the wording of the refusal: a route addressing an environment name the app it
/// names does not hold reports the ENVIRONMENT class, the name the request carried, quoted,
/// that it was not found, and the app it was looked for in — the two names its only variable
/// parts, whichever route addressed it. That sentence is distinct from the one for an app
/// nothing created and from the one for an environment that holds no configuration, which is
/// what lets a caller reading only the message tell the three apart: all three are the same
/// 404 `ResourceNotFoundException`.
///
/// The rows differ along what the rule generalises over: which of the four per-environment
/// routes addressed the name (the read, the enable, the update and the `@idempotent`
/// disable), and the name it carried (one character, digits and hyphens, an underscore, and
/// `EnvironmentName`'s published maximum length of 40 —
/// `smithy_query(query="shape", shape="EnvironmentName")`). The app under test HOLDS a
/// configuration on one of its environments, so the not-enabled sentence is in play
/// throughout.
#[tokio::test]
async fn an_absent_environment_is_refused_as_not_found_in_the_app() {
    let emulator = Emulator::new();
    const APP: &str = "ac-absent-environment";
    const ABSENT_APP: &str = "ac-absent-app";
    create_app(&emulator, APP).await;
    enable(&emulator, APP, PRODUCTION_ENVIRONMENT, &json!({}))
        .await
        .ok("the one configuration the app does hold");

    let longest = "e".repeat(40);
    let names: [&str; 5] = ["absent", "e", "env-2024-staging", "Mixed_Case_Env", &longest];

    for name in names {
        let expected = environment_not_found_message(APP, name);
        for (operation, reply) in [
            ("GetAccessControl", get(&emulator, APP, name).await),
            (
                "EnableAccessControl",
                enable(&emulator, APP, name, &json!({})).await,
            ),
            (
                "UpdateAccessControl",
                update(&emulator, APP, name, &json!({})).await,
            ),
            ("DisableAccessControl", disable(&emulator, APP, name).await),
        ] {
            let case = format!("{operation} on {APP}/{name}");
            let message = reply.refused(&case, 404, "ResourceNotFoundException");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The other two 404s of the same routes, which the sentence above must not be confused
    // with: an app that resolves to nothing, and an environment that does resolve but holds
    // no configuration.
    let case = "DisableAccessControl on an app nothing created";
    let message = disable(&emulator, ABSENT_APP, PRODUCTION_ENVIRONMENT)
        .await
        .refused(case, 404, "ResourceNotFoundException");
    assert_eq!(
        message,
        app_not_found_message(ABSENT_APP),
        "case {case:?}: expected the unknown-app sentence, got {message:?}"
    );

    let case = "GetAccessControl on an environment that holds no configuration";
    let message = get(&emulator, APP, PREVIEW_ENVIRONMENT)
        .await
        .refused(case, 404, "ResourceNotFoundException");
    assert_eq!(
        message,
        not_enabled_message(APP, PREVIEW_ENVIRONMENT),
        "case {case:?}: expected the not-enabled sentence, got {message:?}"
    );
}
