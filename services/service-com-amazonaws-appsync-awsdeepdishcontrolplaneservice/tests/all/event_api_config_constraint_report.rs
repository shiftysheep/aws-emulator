// SPDX-License-Identifier: CC0-1.0

//! What an Event API WRITE answers for a value its configuration carries that the model
//! rules out, end to end over the restJson1 wire.
//!
//! The rule under test, one level above the two requests that filed the issue:
//!
//! > On the two operations that write an `Api` (`CreateApi`, `UpdateApi`, which validate the
//! > same `EventConfig`), a value inside `eventConfig` that the model rules out — outside an
//! > enumerated type's value set, or outside its member's declared `@range` — is refused with
//! > HTTP 400 under the VALIDATING LAYER's own `ValidationException` and that layer's
//! > constraint report: one clause per requirement the request broke, each naming the member
//! > PATH the walk reports — the list index and the collection step included for a value
//! > reached through a list of structures — and the requirement it broke, with nothing of the
//! > submitted value. An enumerated clause recites the permitted values in the order this
//! > service states them rather than the order the model declares them, and a range clause
//! > names the bound the value crossed. A value the model admits is served, and a refused
//! > write stores nothing.
//!
//! The rows differ along what the rule generalises over: the OPERATION (both writes), the
//! MEMBER (`logConfig.logLevel`, an authorization mode's `authType`, a Lambda authorizer's
//! `authorizerResultTtlInSeconds`), the CONSTRAINT CLASS broken (an enumerated value set,
//! each end of a declared range, and two clauses at once), the INDEX the offending element
//! sits at in its list, HOW FAR outside the bound or the set the value is, and the FORM the
//! rejected value takes (a value of another case, an empty one, one padded with a space).
//! Served rows sit at each published bound and on each declared value, so a refusal is about
//! the value rather than about the operation.
//!
//! Every bound and value set below is the model's, named on the constant that carries it; the
//! harness (`call`, `router`, `Answer`) is the error-contract suite's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_contract::{call, router, Answer};
use crate::graphql_api_lifecycle::REGION;

/// The account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The status every refusal below takes (`BadRequestException` and the validating layer's
/// own error are both `@httpError` 400).
const REFUSED: u16 = 400;

/// The error code the validating layer in front of this service names a constraint refusal
/// with, which is what the `/v2/apis…` surface answers these members under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `EventLogLevel`'s declared value set, in the order the MODEL declares it
/// (`smithy_query(query="shape", shape="EventLogLevel")`) — the order a clause must NOT
/// recite, and the values a served row walks.
const DECLARED_LOG_LEVELS: &[&str] = &["NONE", "ERROR", "ALL", "INFO", "DEBUG"];

/// The value set a clause recites for a log level outside it: the whole set in the order
/// this service states those values in.
const RECITED_LOG_LEVELS: &str = "[ALL, ERROR, INFO, DEBUG, NONE]";

/// The value set a clause recites for an authorization mode outside `AuthenticationType`:
/// the whole set (`smithy_query(query="shape", shape="AuthenticationType")`) in the order
/// this service states those values in.
const RECITED_AUTHENTICATION_TYPES: &str =
    "[AWS_LAMBDA, AMAZON_COGNITO_USER_POOLS, OPENID_CONNECT, AWS_IAM, API_KEY]";

/// `TTL`'s declared bounds — the window a Lambda authorizer's cached-result lifetime lies in
/// (`@range` 0..3600, "The maximum value is one hour (3600 seconds)",
/// `smithy_query(query="shape", shape="LambdaAuthorizerConfig,TTL")`).
const TTL_MIN: i64 = 0;
const TTL_MAX: i64 = 3_600;

/// The envelope a report of `clauses` carries: the count AWS inflects, and the clauses joined
/// by `; `.
fn report_over(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One clause of the report: the member path and the requirement, with no value at all.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement a clause states for a value outside an enumerated type's value set.
fn enum_requirement(recited: &str) -> String {
    format!("Member must satisfy enum value set: {recited}")
}

/// The requirement a clause states for a value below its member's declared minimum.
fn at_least_requirement(min: i64) -> String {
    format!("Member must have value greater than or equal to {min}")
}

/// The requirement a clause states for a value above its member's declared maximum.
fn at_most_requirement(max: i64) -> String {
    format!("Member must have value less than or equal to {max}")
}

/// The member path a Lambda authorizer's lifetime is reported at when its provider sits at
/// `index` of `authProviders`, counted the way the walk counts a list element — from one.
fn authorizer_ttl_path(index: usize) -> String {
    format!(
        "eventConfig.authProviders.{}.member.lambdaAuthorizerConfig.\
         authorizerResultTtlInSeconds",
        index + 1
    )
}

/// An `authProviders` entry for an `AWS_LAMBDA` provider whose authorizer caches its result
/// for `ttl` seconds, or carries no lifetime at all.
///
/// `LambdaAuthorizerConfig` requires `authorizerUri`
/// (`smithy_query(query="shape", shape="LambdaAuthorizerConfig")`), so every row carries it.
fn lambda_provider(ttl: Option<i64>) -> Value {
    let mut config = json!({
        "authorizerUri": format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:events_authorizer"),
    });
    if let Some(ttl) = ttl {
        config["authorizerResultTtlInSeconds"] = json!(ttl);
    }
    json!({"authType": "AWS_LAMBDA", "lambdaAuthorizerConfig": config})
}

/// The `authProviders` list holding `count` providers, the one at `at` being a Lambda
/// authorizer caching its result for `ttl` seconds and the rest API keys.
fn providers_with_lambda_at(count: usize, at: usize, ttl: Option<i64>) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                if index == at {
                    lambda_provider(ttl)
                } else {
                    json!({"authType": "API_KEY"})
                }
            })
            .collect(),
    )
}

/// An `eventConfig` over `providers` whose three mode lists all name `API_KEY` — which every
/// row sets up — and whose `logConfig` captures at `log_level` when one is asked for.
///
/// `EventLogConfig` requires both of its members
/// (`smithy_query(query="shape", shape="EventLogConfig")`), so the role ARN rides along
/// whenever the level does.
fn event_config(providers: Value, log_level: Option<&str>) -> Value {
    let mut config = json!({
        "authProviders": providers,
        "connectionAuthModes": [{"authType": "API_KEY"}],
        "defaultPublishAuthModes": [{"authType": "API_KEY"}],
        "defaultSubscribeAuthModes": [{"authType": "API_KEY"}],
    });
    if let Some(level) = log_level {
        config["logConfig"] = json!({
            "logLevel": level,
            "cloudWatchLogsRoleArn":
                format!("arn:aws:iam::{ACCOUNT}:role/service-role/appsync-events"),
        });
    }
    config
}

/// A configuration whose providers are a single API key: the one every served row starts
/// from.
fn api_key_config(log_level: Option<&str>) -> Value {
    event_config(json!([{"authType": "API_KEY"}]), log_level)
}

/// One Event API, as its `apiId`: what the `UpdateApi` rows address.
async fn event_api(router: &MultiServiceRouter, name: &str) -> String {
    let created = call(
        router,
        "POST",
        "/v2/apis",
        Some(json!({"name": name, "eventConfig": api_key_config(None)})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"seed the Event API\": expected 200, got {created:?}"
    );
    created.body["api"]["apiId"]
        .as_str()
        .expect("the created API carries an id")
        .to_string()
}

/// Send `config` to both writes of an `Api`, as (the operation's name, what it answered).
async fn written(
    router: &MultiServiceRouter,
    api_id: &str,
    name: &str,
    config: &Value,
) -> Vec<(&'static str, Answer)> {
    let body = json!({"name": name, "eventConfig": config});
    let created = call(router, "POST", "/v2/apis", Some(body.clone())).await;
    let updated = call(router, "POST", &format!("/v2/apis/{api_id}"), Some(body)).await;
    vec![("CreateApi", created), ("UpdateApi", updated)]
}

/// Every `apiId` the account holds, read back through `ListApis`.
async fn listed_names(router: &MultiServiceRouter) -> Vec<String> {
    let listed = call(router, "GET", "/v2/apis", None).await;
    listed.body["apis"]
        .as_array()
        .map(|apis| {
            apis.iter()
                .filter_map(|api| api["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The refused rows: (the case, the configuration, the whole report it is refused with).
fn refused_rows() -> Vec<(String, Value, String)> {
    let mut rows = Vec::new();

    // A log level outside the enumerated set, in several forms a caller gets one wrong in.
    for level in ["VERBOSE", "all", "", "NONE ", "DEBUG,INFO"] {
        rows.push((
            format!("a logLevel of {level:?}"),
            api_key_config(Some(level)),
            report_over(&[clause(
                "eventConfig.logConfig.logLevel",
                &enum_requirement(RECITED_LOG_LEVELS),
            )]),
        ));
    }

    // A cached-result lifetime outside the declared window, at each end of it and at each
    // position the provider carrying it can sit in the list.
    for (count, at) in [(1_usize, 0_usize), (2, 1), (3, 2), (3, 0)] {
        for ttl in [TTL_MIN - 1, -3_600] {
            rows.push((
                format!("an authorizer lifetime of {ttl} at provider {at} of {count}"),
                event_config(providers_with_lambda_at(count, at, Some(ttl)), None),
                report_over(&[clause(
                    &authorizer_ttl_path(at),
                    &at_least_requirement(TTL_MIN),
                )]),
            ));
        }
        for ttl in [TTL_MAX + 1, 86_400] {
            rows.push((
                format!("an authorizer lifetime of {ttl} at provider {at} of {count}"),
                event_config(providers_with_lambda_at(count, at, Some(ttl)), None),
                report_over(&[clause(
                    &authorizer_ttl_path(at),
                    &at_most_requirement(TTL_MAX),
                )]),
            ));
        }
    }

    // An authorization mode outside the enumerated set, reached through a list of its own:
    // the same voice at another member, another list and another enum.
    let mut outside_the_modes = api_key_config(None);
    outside_the_modes["connectionAuthModes"] =
        json!([{"authType": "API_KEY"}, {"authType": "NOT_AN_AUTH_TYPE"}]);
    rows.push((
        "a connection auth mode outside the enumerated set".to_string(),
        outside_the_modes,
        report_over(&[clause(
            "eventConfig.connectionAuthModes.2.member.authType",
            &enum_requirement(RECITED_AUTHENTICATION_TYPES),
        )]),
    ));

    rows
}

/// RULE: a value inside an Event API's configuration that the model rules out is the
/// validating layer's own constraint report, under that layer's error code — on both writes
/// of an `Api`.
#[tokio::test]
async fn a_configuration_value_the_model_rules_out_states_the_layers_report() {
    let router = router();
    let api_id = event_api(&router, "Events_config_report").await;

    for (case, config, expected) in refused_rows() {
        for (operation, answer) in written(&router, &api_id, "Events_refused", &config).await {
            let case = format!("{operation} with {case}");
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    answer.message.as_str()
                ),
                (REFUSED, VALIDATION_EXCEPTION, expected.as_str()),
                "case {case:?}: expected {REFUSED} {VALIDATION_EXCEPTION} {expected:?}, got \
                 {answer:?}"
            );
        }
    }

    // Not one refused create stored an API, and the seeded one still carries the
    // configuration it was created with.
    assert_eq!(
        listed_names(&router).await,
        vec!["Events_config_report".to_string()],
        "case \"the store after the refusals\": expected only the seeded API"
    );
    let read = call(&router, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        read.body["api"]["eventConfig"],
        api_key_config(None),
        "case \"the seeded API after the refused updates\": expected the stored \
         configuration untouched, got {read:?}"
    );
}

/// RULE: the report carries ONE CLAUSE PER REQUIREMENT the request broke, under the count
/// the envelope inflects — a configuration breaking a range and an enumerated set at once is
/// stated with both.
#[tokio::test]
async fn a_configuration_breaking_two_requirements_states_both_clauses() {
    let router = router();
    let api_id = event_api(&router, "Events_two_clauses").await;

    let config = event_config(
        providers_with_lambda_at(2, 1, Some(TTL_MAX + 1)),
        Some("VERBOSE"),
    );
    let expected = report_over(&[
        clause(&authorizer_ttl_path(1), &at_most_requirement(TTL_MAX)),
        clause(
            "eventConfig.logConfig.logLevel",
            &enum_requirement(RECITED_LOG_LEVELS),
        ),
    ]);

    for (operation, answer) in written(&router, &api_id, "Events_two_clauses_write", &config).await
    {
        assert_eq!(
            (
                answer.status,
                answer.error_type.as_str(),
                answer.message.as_str()
            ),
            (REFUSED, VALIDATION_EXCEPTION, expected.as_str()),
            "case {operation:?} with a lifetime past its window and a logLevel outside its \
             set: expected {expected:?}, got {answer:?}"
        );
    }
}

/// RULE's other half: every value the model ADMITS is served and stored — each declared log
/// level, and a cached-result lifetime at each published bound, inside the window and absent
/// altogether — so the rows above are refused for the value rather than for the member.
#[tokio::test]
async fn every_value_the_model_admits_is_served() {
    let router = router();

    for level in DECLARED_LOG_LEVELS {
        let name = format!("Events_level_{level}");
        let created = call(
            &router,
            "POST",
            "/v2/apis",
            Some(json!({"name": name, "eventConfig": api_key_config(Some(level))})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case \"a logLevel of {level}\": expected the declared value served, got \
             {created:?}"
        );
        assert_eq!(
            created.body["api"]["eventConfig"]["logConfig"]["logLevel"].as_str(),
            Some(*level),
            "case \"a logLevel of {level}\": expected the level back, got {created:?}"
        );
    }

    for (case, ttl) in [
        ("the published minimum", Some(TTL_MIN)),
        ("the published maximum", Some(TTL_MAX)),
        ("half an hour, inside the window", Some(1_800)),
        ("no lifetime at all", None),
    ] {
        let name = format!("Events_ttl_{}", ttl.unwrap_or(-1));
        let config = event_config(providers_with_lambda_at(2, 1, ttl), None);
        let created = call(
            &router,
            "POST",
            "/v2/apis",
            Some(json!({"name": name, "eventConfig": config})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case \"a lifetime at {case}\": expected the value inside the window served, got \
             {created:?}"
        );
        let api_id = created.body["api"]["apiId"]
            .as_str()
            .expect("the created API carries an id")
            .to_string();
        let read = call(&router, "GET", &format!("/v2/apis/{api_id}"), None).await;
        let stored = &read.body["api"]["eventConfig"]["authProviders"][1]
            ["lambdaAuthorizerConfig"]["authorizerResultTtlInSeconds"];
        if let Some(ttl) = ttl {
            assert_eq!(
                stored,
                &json!(ttl),
                "case \"a lifetime at {case}\": expected the stored lifetime back, got {read:?}"
            );
        }
        assert_eq!(
            read.body["api"]["eventConfig"]["authProviders"][1]["authType"].as_str(),
            Some("AWS_LAMBDA"),
            "case \"a lifetime at {case}\": expected the provider stored, got {read:?}"
        );
    }
}
