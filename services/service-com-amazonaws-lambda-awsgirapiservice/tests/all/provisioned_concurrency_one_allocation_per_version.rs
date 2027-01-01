// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH qualifier of a function may carry a provisioned concurrency
//! allocation.
//!
//! "Adds a provisioned concurrency configuration to a function's alias or version", and what is
//! allocated is "the amount of provisioned concurrency to allocate for the version or alias" —
//! initialised execution environments of ONE version. So the capacity belongs to the version
//! the qualifier RESOLVES to, and two rules follow, each driven over a table here.
//!
//! RULE 1 — one version carries one allocation. An alias is "a pointer to a function version",
//! so an alias and the version it invokes name the same environments: a call that would
//! provision a version another qualifier already provisions is refused with the modelled
//! `ResourceConflictException` (HTTP 409) and stores nothing, in AWS's own sentence for the side
//! the call came from — a version an alias already provisions, and an alias onto an already
//! provisioned version. Two qualifiers naming two DIFFERENT versions are two allocations and
//! are both served.
//!
//! RULE 2 — a weighted alias carries none. An alias may "split invocation requests between two
//! versions", and such an alias names no single version's environments, so the call is refused
//! with the modelled `InvalidParameterValueException` (HTTP 400) and stores nothing.
//!
//! The rows differ along what the rules generalise over: which kind of qualifier is addressed
//! and which kind already holds the allocation, whether the two resolve to one version, the
//! order the two calls are made in, how much traffic a routing configuration shifts (each end of
//! the unit interval included) and to how many versions.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where `CreateFunction`, `PublishVersion` and `CreateAlias` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PutProvisionedConcurrencyConfig` and `GetProvisionedConcurrencyConfig` are bound.
const PROVISIONED_URI: &str = "/2019-09-30/functions";

/// The modelled error classes the two rules refuse a request with.
const RESOURCE_CONFLICT: &str = "ResourceConflictException";
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// AWS's whole sentence for each refusal, which carries nothing of the request.
const VERSION_POINTED_BY_ALIAS: &str = "Version is pointed by a Provisioned Concurrency alias";
const ALIAS_ON_PROVISIONED_VERSION: &str = "Alias can't be used for Provisioned Concurrency \
     configuration on an already Provisioned version";
const WEIGHTED_ALIAS: &str = "Alias with weights can not be used with Provisioned Concurrency";

/// How much capacity each call asks for: the member's own minimum (`PositiveInteger`,
/// `@range(min: 1)`), because no row here is about the amount.
const REQUESTED: i64 = 1;

/// Create one function with `versions` published versions and bring it to `Active`.
async fn create_function_with_versions(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    versions: u32,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
    for ordinal in 1..=versions {
        // "Lambda doesn't publish a version if the function's configuration and code haven't
        // changed since the last version", and what the rule compares is the FUNCTION's own
        // code and configuration — a description the publish request states is not a change to
        // it — so each version comes from a change followed by a publish.
        crate::function_lifecycle::make_update_due(engine);
        let described = json_call(
            router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &json!({ "Description": format!("snapshot {ordinal}") }),
        )
        .await;
        assert_eq!(
            described.status,
            200,
            "describing {name:?} for version {ordinal} must answer 200, got {} {}",
            described.status,
            String::from_utf8_lossy(&described.body)
        );
        crate::function_lifecycle::make_update_due(engine);
        let published = json_call(
            router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/versions"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            published.status,
            201,
            "PublishVersion {ordinal} of {name:?} must answer 201, got {} {}",
            published.status,
            String::from_utf8_lossy(&published.body)
        );
    }
    make_activation_due(engine);
}

/// `CreateAlias`: one alias of `function` invoking `version`, shifting `weights` of its
/// invocations to the versions they name.
async fn create_alias(
    router: &MultiServiceRouter,
    function: &str,
    alias: &str,
    version: &str,
    weights: &[(&str, f64)],
) {
    let mut body = json!({ "Name": alias, "FunctionVersion": version });
    if !weights.is_empty() {
        let shifted: serde_json::Map<String, Value> = weights
            .iter()
            .map(|(version, weight)| ((*version).to_string(), json!(weight)))
            .collect();
        body["RoutingConfig"] = json!({ "AdditionalVersionWeights": shifted });
    }
    let answer = json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/aliases"),
        &body,
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "CreateAlias {alias:?} -> {version:?} must answer 201, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// `PutProvisionedConcurrencyConfig` on one qualifier of `function`.
async fn put_config(
    router: &MultiServiceRouter,
    function: &str,
    qualifier: &str,
    requested: i64,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{PROVISIONED_URI}/{function}/provisioned-concurrency?Qualifier={qualifier}"),
        &json!({ "ProvisionedConcurrentExecutions": requested }),
    )
    .await
}

/// `GetProvisionedConcurrencyConfig` on one qualifier of `function`.
async fn get_config(router: &MultiServiceRouter, function: &str, qualifier: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{PROVISIONED_URI}/{function}/provisioned-concurrency?Qualifier={qualifier}"),
        &Value::Null,
    )
    .await
}

/// The refusal sentence an answer carries, under either spelling this model's error shapes give
/// the member.
fn message(answer: &Answer) -> Option<String> {
    let body = answer.json();
    ["message", "Message"]
        .into_iter()
        .find_map(|member| body.get(member).and_then(Value::as_str))
        .map(str::to_string)
}

/// Move every stored allocation's warm-up instant into the past, so a read materialises the
/// `IN_PROGRESS` -> `READY` move the clock owes. This is what waiting would do, without waiting.
fn make_allocation_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for config in function.provisioned_concurrency_configs.values_mut() {
            config.ready_due = Some(past);
        }
    }
}

/// One row of the overlap table: the two qualifiers, in the order they are provisioned, and the
/// refusal the second call owes.
struct Overlap {
    case: &'static str,
    /// The aliases the function holds, each as `(name, the version it invokes)`.
    aliases: &'static [(&'static str, &'static str)],
    /// The qualifier provisioned FIRST, which the second call conflicts with.
    held: &'static str,
    /// The qualifier the second call addresses.
    addressed: &'static str,
    /// The sentence the second call is refused with, or `None` when it is served.
    refused: Option<&'static str>,
}

/// The overlap table: each side of the one rule, each kind of qualifier, and the pairs that
/// resolve to two versions and are both served.
fn overlaps() -> Vec<Overlap> {
    vec![
        Overlap {
            case: "a version whose alias already provisions it",
            aliases: &[("live", "1")],
            held: "live",
            addressed: "1",
            refused: Some(VERSION_POINTED_BY_ALIAS),
        },
        Overlap {
            case: "an alias to a version that already provisions it",
            aliases: &[("live", "1")],
            held: "1",
            addressed: "live",
            refused: Some(ALIAS_ON_PROVISIONED_VERSION),
        },
        Overlap {
            case: "a second alias to the version another alias provisions",
            aliases: &[("live", "1"), ("beta", "1")],
            held: "live",
            addressed: "beta",
            refused: Some(ALIAS_ON_PROVISIONED_VERSION),
        },
        Overlap {
            case: "an alias to another version entirely",
            aliases: &[("live", "1"), ("old", "2")],
            held: "live",
            addressed: "old",
            refused: None,
        },
        Overlap {
            case: "a version no alias of this function points at",
            aliases: &[("live", "1")],
            held: "live",
            addressed: "2",
            refused: None,
        },
        Overlap {
            case: "a version beside an alias naming another version",
            aliases: &[("old", "2")],
            held: "old",
            addressed: "1",
            refused: None,
        },
    ]
}

#[tokio::test]
async fn one_version_carries_one_provisioned_concurrency_allocation() {
    for (index, row) in overlaps().iter().enumerate() {
        // One function per row, so what the row provisions first is the only allocation the
        // rule has to weigh the second call against.
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("overlap-{index}");
        create_function_with_versions(&router, &engine, &function, 2).await;
        for (alias, version) in row.aliases {
            create_alias(&router, &function, alias, version, &[]).await;
        }

        let first = put_config(&router, &function, row.held, REQUESTED).await;
        assert_eq!(
            first.status,
            202,
            "case {:?}: the first allocation must be accepted, got {} {}",
            row.case,
            first.status,
            String::from_utf8_lossy(&first.body)
        );

        let second = put_config(&router, &function, row.addressed, REQUESTED + 1).await;
        match row.refused {
            Some(sentence) => {
                assert_eq!(
                    (second.status, second.error_code(), message(&second)),
                    (
                        409,
                        RESOURCE_CONFLICT.to_string(),
                        Some(sentence.to_string())
                    ),
                    "case {:?}: expected 409 {RESOURCE_CONFLICT} {sentence:?}, got {} {}",
                    row.case,
                    second.status,
                    String::from_utf8_lossy(&second.body)
                );
                // The refusal stored nothing: the qualifier it addressed holds no
                // configuration of its own, and the one already in place is untouched.
                let stored = get_config(&router, &function, row.addressed).await;
                assert_eq!(
                    stored.status,
                    404,
                    "case {:?}: a refused call leaves the qualifier unconfigured, got {} {}",
                    row.case,
                    stored.status,
                    String::from_utf8_lossy(&stored.body)
                );
                make_allocation_due(&engine);
                let held = get_config(&router, &function, row.held).await;
                assert_eq!(
                    held.json()["RequestedProvisionedConcurrentExecutions"],
                    json!(REQUESTED),
                    "case {:?}: the allocation already in place must be untouched, got {}",
                    row.case,
                    String::from_utf8_lossy(&held.body)
                );
            }
            None => {
                assert_eq!(
                    second.status,
                    202,
                    "case {:?}: two qualifiers naming two versions are two allocations, got {} {}",
                    row.case,
                    second.status,
                    String::from_utf8_lossy(&second.body)
                );
                make_allocation_due(&engine);
                for (qualifier, requested) in
                    [(row.held, REQUESTED), (row.addressed, REQUESTED + 1)]
                {
                    let read = get_config(&router, &function, qualifier).await;
                    assert_eq!(
                        read.json()["RequestedProvisionedConcurrentExecutions"],
                        json!(requested),
                        "case {:?}: {qualifier:?} must hold its own allocation, got {}",
                        row.case,
                        String::from_utf8_lossy(&read.body)
                    );
                }
            }
        }

        // Setting the same qualifier again REPLACES what it holds rather than conflicting with
        // itself: the allocation this call takes the place of is its own.
        let replaced = put_config(&router, &function, row.held, REQUESTED + 2).await;
        assert_eq!(
            replaced.status,
            202,
            "case {:?}: a qualifier may replace its own allocation, got {} {}",
            row.case,
            replaced.status,
            String::from_utf8_lossy(&replaced.body)
        );
    }
}

/// One row of the weighted-alias table: the case, the alias, the version it invokes, the
/// traffic its routing configuration shifts, and whether an allocation on it is refused.
type WeightedRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, f64)],
    bool,
);

#[tokio::test]
async fn a_weighted_alias_carries_no_provisioned_concurrency() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "weighted-alias-provisioning";
    create_function_with_versions(&router, &engine, function, 3).await;

    // (case, the alias, the version it invokes, the traffic it shifts, whether it is refused)
    let rows: &[WeightedRow] = &[
        ("half its traffic shifted", "half", "1", &[("2", 0.5)], true),
        (
            "a hundredth of its traffic shifted",
            "canary",
            "1",
            &[("2", 0.01)],
            true,
        ),
        ("all of its traffic shifted", "whole", "1", &[("2", 1.0)], true),
        (
            "a routing configuration shifting nothing",
            "zero",
            "1",
            &[("2", 0.0)],
            true,
        ),
        (
            "traffic shifted to a second version",
            "split",
            "1",
            &[("3", 0.25)],
            true,
        ),
        ("no routing configuration at all", "plain", "3", &[], false),
    ];

    for (case, alias, version, weights, refused) in rows {
        create_alias(&router, function, alias, version, weights).await;
        let answer = put_config(&router, function, alias, REQUESTED).await;
        if *refused {
            assert_eq!(
                (answer.status, answer.error_code(), message(&answer)),
                (
                    400,
                    INVALID_PARAMETER.to_string(),
                    Some(WEIGHTED_ALIAS.to_string())
                ),
                "case {case:?}: expected 400 {INVALID_PARAMETER} {WEIGHTED_ALIAS:?}, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            let stored = get_config(&router, function, alias).await;
            assert_eq!(
                stored.status,
                404,
                "case {case:?}: a refused call stores nothing, got {} {}",
                stored.status,
                String::from_utf8_lossy(&stored.body)
            );
        } else {
            assert_eq!(
                answer.status,
                202,
                "case {case:?}: an alias that shifts no traffic may carry an allocation, got {} \
                 {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }
}
