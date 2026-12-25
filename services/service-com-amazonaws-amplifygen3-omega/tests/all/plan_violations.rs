// SPDX-License-Identifier: CC0-1.0

//! `ListPlanViolations` end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through the router the sibling
//! suite `git_repository_file_read` assembles, whose harness this suite shares — and seeds
//! the account through the real `CreateApp` and `CreateEnvironment` calls, so what the
//! listing reports is read off resources a caller actually created.
//!
//! The rules under test:
//!
//! 1. the listing reports, for the plan tier the request names, one violation per reason the
//!    account's stored resources do not fit that tier, and an empty list when they fit it —
//!    so a resource configured within a tier's allowances raises nothing against it and the
//!    same resource raises a violation against a tier that allows less;
//! 2. a ceiling the ACCOUNT holds in a Region is reported with its per-Region breakdown, a
//!    ceiling an APP holds with its per-app breakdown, and a feature the tier does not
//!    support with the resources using it;
//! 3. violations are paged like every other listing of this service: at most `MaxResults` at
//!    a time, in one total order, with a continuation token only while a violation is left
//!    past the page just served, and a token the listing did not issue is refused;
//! 4. the listing REPORTS: asking twice answers the same thing, and what it answers changes
//!    only when the account's resources change.
//!
//! The rows differ along what the rules generalise over: which class of resource is over its
//! ceiling, how far over it the account is, which feature an environment uses, the tier
//! asked about, and the page size walked.

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply, REGION};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// `PlanTier`'s two values (`smithy_query shape=PlanTier`).
const BASIC: &str = "BASIC";
const PRO: &str = "PRO";

/// `ViolationCode`'s values, in the order the model declares them
/// (`smithy_query shape=ViolationCode`).
const APP_LIMIT: &str = "APP_LIMIT";
const ENVIRONMENT_LIMIT: &str = "ENVIRONMENT_LIMIT";
const BACKEND_LIMIT: &str = "BACKEND_LIMIT";
const DATABASE_MAX_CAPACITY_LIMIT: &str = "DATABASE_MAX_CAPACITY_LIMIT";
const DATABASE_BACKUP_RETENTION_LIMIT: &str = "DATABASE_BACKUP_RETENTION_LIMIT";
const GRADUAL_DEPLOY: &str = "GRADUAL_DEPLOY";
const VPC_BINDING: &str = "VPC_BINDING";

/// A network connector ARN a caller could name, as `NetworkConnectorArn`'s own pattern
/// writes one (`smithy_query shape=EnvironmentNetworkConfigRequest`).
const CONNECTOR_ARN: &str = "arn:aws:amplifygen3:us-east-1:000000000000:network-connector/vpc-a";

/// The IAM role an environment runs under. Any value within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str, suffix: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}-{suffix}")
}

/// The smallest `CreateApp` request for `app_name`: the two members the model makes
/// `@required`, naming one environment per `AppEnvironmentType` value.
fn minimal_app(app_name: &str) -> Value {
    json!({
        "AppName": app_name,
        "DefaultEnvironmentsConfiguration": [
            {
                "EnvironmentType": "PRODUCTION",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "prod")},
            },
            {
                "EnvironmentType": "PREVIEW",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "prev")},
            },
        ],
    })
}

/// [`minimal_app`] for an app that also has a backend.
fn app_with_backend(app_name: &str) -> Value {
    let mut request = minimal_app(app_name);
    request["Backend"] = json!({});
    request
}

/// The smallest `CreateEnvironment` request for `environment_name` of `app_name`.
fn minimal_environment(app_name: &str, environment_name: &str) -> Value {
    json!({
        "EnvironmentName": environment_name,
        "EnvironmentRoleArn": role_arn(app_name, environment_name),
    })
}

/// `CreateApp`: `POST /apps`.
async fn create_app(emulator: &Emulator, case: &str, request: &Value) {
    emulator.send_with("POST", "/apps", Some(request)).await.ok(case);
}

/// `CreateEnvironment`: `POST /apps/{AppName}/environments`.
async fn create_environment(emulator: &Emulator, case: &str, app_name: &str, request: &Value) {
    emulator
        .send_with(
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(request),
        )
        .await
        .ok(case);
}

/// `ListPlanViolations`: `GET /violations`, with `maxResults` and `nextToken` when they are
/// given.
async fn list_plan_violations(
    emulator: &Emulator,
    target_plan: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Reply {
    let mut query: Vec<String> = vec![format!("targetPlan={}", percent_encoded(target_plan))];
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={}", percent_encoded(next_token)));
    }
    emulator
        .send("GET", &format!("/violations?{}", query.join("&")))
        .await
}

/// The `Code` of every violation one page reported, in the order it reported them.
fn codes(page: &Value) -> Vec<String> {
    page["Violations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|violation| violation["Code"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Walk the whole listing at `max_results`, answering the violations in the order they were
/// reported.
async fn walk(
    emulator: &Emulator,
    case: &str,
    target_plan: &str,
    max_results: Option<i32>,
) -> Vec<Value> {
    // The model declares ten codes, so a listing can never serve more pages than that at one
    // violation a page: one more look than there can be pages makes a listing that never
    // ends a failure rather than a hang.
    const MOST_PAGES: usize = 11;
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for page_number in 0..MOST_PAGES {
        let reply = list_plan_violations(emulator, target_plan, max_results, token.as_deref()).await;
        let page = reply.ok(case).clone();
        let violations = page["Violations"].as_array().cloned().unwrap_or_default();
        if let Some(max_results) = max_results {
            assert!(
                violations.len() <= max_results as usize,
                "case {case:?}: page {page_number} holds more than the {max_results} asked \
                 for, got {}",
                violations.len()
            );
        }
        walked.extend(violations.iter().cloned());
        match page.get("NextToken").and_then(Value::as_str) {
            None => return walked,
            Some(next) => {
                assert!(
                    !violations.is_empty(),
                    "case {case:?}: page {page_number} handed back a token for an empty page"
                );
                token = Some(next.to_string());
            }
        }
    }
    panic!("case {case:?}: the listing never reached a last page, got {walked:?}");
}

/// One account to grow and the violations it raises against each tier.
struct Scenario {
    /// What the row is about.
    case: &'static str,
    /// The `CreateApp` requests that build the account.
    apps: Vec<Value>,
    /// The `CreateEnvironment` requests that build it, each naming the app it is added to.
    environments: Vec<(String, Value)>,
    /// The codes the account raises against the entry tier.
    basic: Vec<&'static str>,
    /// The codes it raises against the upper tier.
    pro: Vec<&'static str>,
}

/// Grow an account as `scenario` says, and answer the emulator holding it.
async fn grown(scenario: &Scenario) -> Emulator {
    let emulator = Emulator::new();
    for request in &scenario.apps {
        create_app(&emulator, scenario.case, request).await;
    }
    for (app_name, request) in &scenario.environments {
        create_environment(&emulator, scenario.case, app_name, request).await;
    }
    emulator
}

/// Rules 1 and 2: each class of resource is held against the tier's own allowance, so the
/// codes a listing reports follow from what the account holds and from which tier it is
/// asked about.
#[tokio::test]
async fn every_violation_follows_from_the_resources_the_account_holds() {
    // An environment configured with each thing a tier can disallow, and accounts over each
    // per-Region and per-app ceiling.
    let gradual = {
        let mut request = minimal_environment("rollout", "canary");
        request["GradualRolloutConfig"] = json!({"PresetConfig": {"Preset": "CANARY_10_PERCENT_5_MINUTES"}});
        request
    };
    let all_at_once = {
        let mut request = minimal_environment("rollout-plain", "whole");
        request["GradualRolloutConfig"] = json!({"PresetConfig": {"Preset": "ALL_AT_ONCE"}});
        request
    };
    let vpc = {
        let mut request = minimal_environment("networked", "connected");
        request["NetworkConfig"] = json!({"BuildNetworkConnectorArn": CONNECTOR_ARN});
        request
    };
    let small_database = {
        let mut request = minimal_environment("database", "modest");
        request["Backend"] = json!({"Database": {"MaxBackendCapacityUnits": 2, "BackupRetentionDays": 7}});
        request
    };
    let large_database = {
        let mut request = minimal_environment("database", "large");
        request["Backend"] = json!({"Database": {"MaxBackendCapacityUnits": 64, "BackupRetentionDays": 35}});
        request
    };

    let scenarios: Vec<Scenario> = vec![
        Scenario {
            case: "an account holding nothing",
            apps: Vec::new(),
            environments: Vec::new(),
            basic: Vec::new(),
            pro: Vec::new(),
        },
        Scenario {
            case: "an account holding as many apps as the entry tier allows",
            apps: (0..5).map(|index| minimal_app(&format!("app-{index}"))).collect(),
            environments: Vec::new(),
            basic: Vec::new(),
            pro: Vec::new(),
        },
        Scenario {
            case: "one app past the entry tier's app ceiling",
            apps: (0..6).map(|index| minimal_app(&format!("app-{index}"))).collect(),
            environments: Vec::new(),
            basic: vec![APP_LIMIT],
            pro: Vec::new(),
        },
        Scenario {
            case: "an app one environment past the entry tier's ceiling",
            apps: vec![minimal_app("wide")],
            environments: vec![
                ("wide".to_string(), minimal_environment("wide", "staging")),
                ("wide".to_string(), minimal_environment("wide", "qa")),
            ],
            basic: vec![ENVIRONMENT_LIMIT],
            pro: Vec::new(),
        },
        Scenario {
            case: "an app past both tiers' environment ceilings",
            apps: vec![minimal_app("widest")],
            environments: (0..9)
                .map(|index| {
                    (
                        "widest".to_string(),
                        minimal_environment("widest", &format!("env-{index}")),
                    )
                })
                .collect(),
            basic: vec![ENVIRONMENT_LIMIT],
            pro: vec![ENVIRONMENT_LIMIT],
        },
        Scenario {
            case: "two apps with a backend",
            apps: vec![app_with_backend("first"), app_with_backend("second")],
            environments: Vec::new(),
            basic: vec![BACKEND_LIMIT],
            pro: Vec::new(),
        },
        Scenario {
            case: "an environment rolling deployments out gradually",
            apps: vec![minimal_app("rollout")],
            environments: vec![("rollout".to_string(), gradual)],
            basic: vec![GRADUAL_DEPLOY],
            pro: Vec::new(),
        },
        Scenario {
            case: "an environment serving every deployment at once",
            apps: vec![minimal_app("rollout-plain")],
            environments: vec![("rollout-plain".to_string(), all_at_once)],
            basic: Vec::new(),
            pro: Vec::new(),
        },
        Scenario {
            case: "an environment reaching a VPC through a connector",
            apps: vec![minimal_app("networked")],
            environments: vec![("networked".to_string(), vpc)],
            basic: vec![VPC_BINDING],
            pro: Vec::new(),
        },
        Scenario {
            case: "a database within the entry tier's ceilings",
            apps: vec![app_with_backend("database")],
            environments: vec![("database".to_string(), small_database)],
            basic: Vec::new(),
            pro: Vec::new(),
        },
        Scenario {
            case: "a database past both tiers' ceilings",
            apps: vec![app_with_backend("database")],
            environments: vec![("database".to_string(), large_database)],
            basic: vec![
                DATABASE_MAX_CAPACITY_LIMIT,
                DATABASE_BACKUP_RETENTION_LIMIT,
            ],
            pro: vec![
                DATABASE_MAX_CAPACITY_LIMIT,
                DATABASE_BACKUP_RETENTION_LIMIT,
            ],
        },
    ];

    for scenario in &scenarios {
        let emulator = grown(scenario).await;
        for (target_plan, expected) in [(BASIC, &scenario.basic), (PRO, &scenario.pro)] {
            let case = format!("{} against {target_plan}", scenario.case);
            let reply = list_plan_violations(&emulator, target_plan, None, None).await;
            let page = reply.ok(&case).clone();
            let reported = codes(&page);
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|code| (*code).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected exactly the reasons this account does not fit the \
                 tier, got {reported:?} ({page:?})"
            );
            assert!(
                page.get("NextToken").is_none(),
                "case {case:?}: expected no continuation token on a whole listing, got {:?}",
                page.get("NextToken")
            );
            for violation in page["Violations"].as_array().into_iter().flatten() {
                let message = violation["Message"].as_str().unwrap_or_default();
                assert!(
                    message.contains(target_plan) && !message.is_empty(),
                    "case {case:?}: expected the violation to state the plan it is about, got \
                     {message:?}"
                );
            }
        }
    }
}

/// Rule 2: a ceiling the account holds in a Region names the Region, what it holds there and
/// what the target plan allows; a ceiling an app holds names the app's ARN and Region; and a
/// feature names the resource using it.
#[tokio::test]
async fn each_violation_carries_the_breakdown_its_ceiling_belongs_to() {
    let emulator = Emulator::new();
    // Six apps, so the account is over the entry tier's per-Region app ceiling, and one of
    // them over the per-app environment ceiling with an environment reaching a VPC.
    for index in 0..6 {
        create_app(&emulator, "the account", &minimal_app(&format!("app-{index}"))).await;
    }
    for environment_name in ["staging", "qa"] {
        create_environment(
            &emulator,
            "the wide app",
            "app-0",
            &minimal_environment("app-0", environment_name),
        )
        .await;
    }
    let mut connected = minimal_environment("app-1", "connected");
    connected["NetworkConfig"] = json!({"ComputeNetworkConnectorArn": CONNECTOR_ARN});
    create_environment(&emulator, "the connected app", "app-1", &connected).await;

    let page = list_plan_violations(&emulator, BASIC, None, None)
        .await
        .ok("the breakdowns")
        .clone();
    let violations = page["Violations"].as_array().cloned().unwrap_or_default();
    let violation = |code: &str| -> Value {
        violations
            .iter()
            .find(|violation| violation["Code"].as_str() == Some(code))
            .cloned()
            .unwrap_or_else(|| panic!("expected a {code} violation, got {:?}", codes(&page)))
    };

    // The per-Region breakdown: the Region the apps were created in, what it holds and the
    // ceiling it is held to.
    let app_limit = violation(APP_LIMIT);
    assert_eq!(
        app_limit["RegionLimits"],
        json!([{"Region": REGION, "Current": 6, "TargetLimit": 5}]),
        "case \"apps per Region\": expected the Region's own counts, got {app_limit:?}"
    );
    for member in ["AppLimits", "Resources"] {
        assert!(
            app_limit.get(member).is_none(),
            "case \"apps per Region\": expected no {member} on a per-Region ceiling, got \
             {app_limit:?}"
        );
    }

    // The per-app breakdown: the app's own ARN, the Region it was created in, what it holds
    // and the ceiling it is held to.
    let environment_limit = violation(ENVIRONMENT_LIMIT);
    assert_eq!(
        environment_limit["AppLimits"],
        json!([{
            "Arn": format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/app-0"),
            "Region": REGION,
            "Current": 4,
            "TargetLimit": 3,
        }]),
        "case \"environments per app\": expected the app's own counts, got \
         {environment_limit:?}"
    );
    assert!(
        environment_limit.get("RegionLimits").is_none(),
        "case \"environments per app\": expected no RegionLimits on a per-app ceiling, got \
         {environment_limit:?}"
    );

    // The feature: the environment using it, by the ARN it is addressed by.
    let vpc_binding = violation(VPC_BINDING);
    assert_eq!(
        vpc_binding["Resources"],
        json!([{
            "Arn": format!(
                "arn:aws:amplifygen3:{REGION}:{ACCOUNT}:app/app-1/environment/connected"
            ),
        }]),
        "case \"a network connector\": expected the environment using it, got {vpc_binding:?}"
    );
}

/// Rule 3: the listing pages over every violation exactly once, in one total order, whatever
/// the page size.
#[tokio::test]
async fn the_listing_pages_over_every_violation_exactly_once() {
    let emulator = Emulator::new();
    // An account over several ceilings at once: six apps, two of them with a backend, one
    // with more environments than the entry tier allows, one of those reaching a VPC and
    // rolling out gradually with a database past both ceilings.
    for index in 0..6 {
        let app_name = format!("app-{index}");
        let request = if index < 2 {
            app_with_backend(&app_name)
        } else {
            minimal_app(&app_name)
        };
        create_app(&emulator, "the account", &request).await;
    }
    let mut loaded = minimal_environment("app-0", "loaded");
    loaded["GradualRolloutConfig"] = json!({"PresetConfig": {"Preset": "LINEAR_10_PERCENT_EVERY_1_MINUTE"}});
    loaded["NetworkConfig"] = json!({"BuildNetworkConnectorArn": CONNECTOR_ARN});
    loaded["Backend"] = json!({"Database": {"MaxBackendCapacityUnits": 128, "BackupRetentionDays": 35}});
    create_environment(&emulator, "the loaded environment", "app-0", &loaded).await;
    create_environment(
        &emulator,
        "one more environment",
        "app-0",
        &minimal_environment("app-0", "qa"),
    )
    .await;

    // The order the codes are declared in, which is the order they are reported in.
    let expected = vec![
        APP_LIMIT,
        ENVIRONMENT_LIMIT,
        BACKEND_LIMIT,
        DATABASE_MAX_CAPACITY_LIMIT,
        DATABASE_BACKUP_RETENTION_LIMIT,
        GRADUAL_DEPLOY,
        VPC_BINDING,
    ];
    // Page sizes spanning the span of pagings: one at a time, two unequal pages, a page
    // larger than the listing, the largest `MaxResults` admits, and no `MaxResults` at all.
    for max_results in [Some(1), Some(2), Some(3), Some(20), Some(50), None] {
        let case = format!("maxResults {max_results:?}");
        let walked = walk(&emulator, &case, BASIC, max_results).await;
        let reported: Vec<&str> = walked
            .iter()
            .map(|violation| violation["Code"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected every violation once in the model's code order, got \
             {reported:?}"
        );
    }

    // Nothing is over the upper tier's ceilings except the database, so the same account
    // answers a different listing for it.
    let against_pro = walk(&emulator, "the upper tier", PRO, Some(1)).await;
    let reported: Vec<&str> = against_pro
        .iter()
        .map(|violation| violation["Code"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        reported,
        vec![DATABASE_MAX_CAPACITY_LIMIT, DATABASE_BACKUP_RETENTION_LIMIT],
        "case \"the upper tier\": expected only what that tier does not allow, got {reported:?}"
    );
}

/// Rule 3: a `NextToken` this listing did not issue names no position in it, so it is
/// refused rather than silently restarting the walk.
#[tokio::test]
async fn the_listing_refuses_a_next_token_it_did_not_issue() {
    let emulator = Emulator::new();
    for index in 0..6 {
        let app_name = format!("app-{index}");
        create_app(&emulator, "the account", &app_with_backend(&app_name)).await;
    }

    // A real token, so the suite knows what an accepted one looks like.
    let issued = list_plan_violations(&emulator, BASIC, Some(1), None)
        .await
        .ok("the first page")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();
    list_plan_violations(&emulator, BASIC, Some(1), Some(&issued))
        .await
        .ok("the page the issued token resumes");

    // A token the SAME store issued for the OTHER tier's listing: a different listing, so
    // the position it names is not a position in this one. The account is put past the
    // upper tier's allowances too, so that listing has a page to stop early on.
    for index in 0..9 {
        create_environment(
            &emulator,
            "the wide app",
            "app-0",
            &minimal_environment("app-0", &format!("env-{index}")),
        )
        .await;
    }
    let mut large_database = minimal_environment("app-0", "large");
    large_database["Backend"] =
        json!({"Database": {"MaxBackendCapacityUnits": 128, "BackupRetentionDays": 35}});
    create_environment(&emulator, "the large database", "app-0", &large_database).await;
    let other_tier = list_plan_violations(&emulator, PRO, Some(1), None)
        .await
        .ok("the first page of the other tier")["NextToken"]
        .as_str()
        .expect("a token for a page that stopped early")
        .to_string();

    let tampered = {
        let mut characters: Vec<char> = issued.chars().collect();
        let last = characters.len() - 1;
        characters[last] = if characters[last] == 'A' { 'B' } else { 'A' };
        characters.into_iter().collect::<String>()
    };
    for (case, token) in [
        ("a plain violation code", APP_LIMIT.to_string()),
        (
            "a base64 cursor with no authenticator",
            aws_smithy_types::base64::encode(APP_LIMIT),
        ),
        ("an issued token with one character changed", tampered),
        ("a token issued for the other tier's listing", other_tier),
    ] {
        let reply = list_plan_violations(&emulator, BASIC, Some(1), Some(&token)).await;
        reply.refused(case, 400, "ValidationException");
        assert!(
            !reply.message().is_empty(),
            "case {case:?}: expected a refusal message, got {:?}",
            reply.body
        );
    }
}

/// Rule 4: the listing reports — two calls at the same state answer the same thing, and what
/// it answers follows the account's resources as they change.
#[tokio::test]
async fn the_listing_reports_and_follows_the_accounts_resources() {
    let emulator = Emulator::new();
    for index in 0..5 {
        create_app(&emulator, "the account", &minimal_app(&format!("app-{index}"))).await;
    }

    // Within every allowance: nothing to report, however often it is asked.
    for look in 0..3 {
        let case = format!("look {look} at an account that fits");
        let page = list_plan_violations(&emulator, BASIC, None, None)
            .await
            .ok(&case)
            .clone();
        assert_eq!(
            codes(&page),
            Vec::<String>::new(),
            "case {case:?}: expected no violation, got {page:?}"
        );
    }

    // One more app puts the account over the Region's ceiling, and the listing says so.
    create_app(&emulator, "one app too many", &minimal_app("app-5")).await;
    let over = list_plan_violations(&emulator, BASIC, None, None)
        .await
        .ok("the account one app over")
        .clone();
    assert_eq!(
        codes(&over),
        vec![APP_LIMIT.to_string()],
        "case \"the account one app over\": expected the app ceiling, got {over:?}"
    );
    // Asked again at the same state, it answers exactly the same: the first look consumed
    // nothing and moved nothing.
    let again = list_plan_violations(&emulator, BASIC, None, None)
        .await
        .ok("the same account again")
        .clone();
    assert_eq!(
        again, over,
        "case \"the same account again\": expected the same answer, got {again:?}"
    );

    // Deleting the app that put it over brings the account back inside the ceiling.
    emulator
        .send("DELETE", "/apps/app-5")
        .await
        .ok("deleting the app");
    let within = list_plan_violations(&emulator, BASIC, None, None)
        .await
        .ok("the account back within the ceiling")
        .clone();
    assert_eq!(
        codes(&within),
        Vec::<String>::new(),
        "case \"the account back within the ceiling\": expected no violation, got {within:?}"
    );

    // And the apps themselves are untouched by any of those listings.
    let listed = emulator
        .send("GET", "/apps")
        .await
        .ok("the apps after the listings")["Apps"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        5,
        "case \"the apps after the listings\": expected the five apps still there, got \
         {listed:?}"
    );
}

/// Rule 1, at the boundary: the tier asked about is `@required` and belongs to `PlanTier`,
/// so a request that names none or names something else is a bad request and never a report
/// that the operation is unimplemented.
#[tokio::test]
async fn the_target_plan_is_required_and_belongs_to_the_models_tiers() {
    let emulator = Emulator::new();
    create_app(&emulator, "the account", &minimal_app("app-0")).await;

    for (case, target) in [
        ("no targetPlan at all", "/violations".to_string()),
        ("an empty targetPlan", "/violations?targetPlan=".to_string()),
        ("a tier this model does not declare", "/violations?targetPlan=FREE".to_string()),
        (
            "the entry tier in another case",
            "/violations?targetPlan=basic".to_string(),
        ),
    ] {
        let reply = emulator.send("GET", &target).await;
        let message = reply.refused(case, 400, "ValidationException");
        assert!(
            message.contains("targetPlan"),
            "case {case:?}: expected the refusal to name the member, got {message:?}"
        );
    }
}
