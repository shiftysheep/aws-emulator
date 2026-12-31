// SPDX-License-Identifier: CC0-1.0

//! WHICH members of a monitor's `HealthEventsConfig` a read reports, end to end over the
//! wire through the same `MultiServiceRouter` the emulator binary mounts.
//!
//! RULE: a monitor's health-event configuration is reported member by member, exactly as
//! the call that stored it carried it — a member the stored configuration holds no value
//! for is ABSENT from the response, and one it holds is reported with that value, `0.0`
//! included; the `@default 0` the model declares on the two thresholds
//! (`smithy_query(query="shape",shape="HealthEventsConfig")`) is a value a client may omit,
//! not a value the service reports on its behalf.
//!
//! Why it matters: a threshold of zero percent is a configuration, and a different one
//! from "no threshold configured". A client that reads a monitor, edits one member and
//! writes the whole configuration back must not find it has pinned the members it never
//! touched, and a client that tests presence to decide whether thresholds are managed must
//! read what the monitor actually holds.
//!
//! The rows span what the rule generalises over: WHICH member the configuration carries
//! (each threshold on its own, both, neither, each local configuration, a threshold beside
//! a local one), the VALUE it carries (the published minimum, a value inside the range and
//! the largest one this service stores), and WHICH call stored it (`CreateMonitor` and
//! `UpdateMonitor`, which is the operation the recorded divergence came through).

use serde_json::{json, Value};
use service_com_amazonaws_internetmonitor_internetmonitor20210603::state::{
    INVALID_REQUEST_BODY_MESSAGE, PERCENTAGE_MAX, PERCENTAGE_MIN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::monitor_lifecycle::{
    call, create_monitor, emulator, error_code, error_message, label, member,
};

/// One configuration a monitor can be left holding.
struct ConfigCase {
    case: &'static str,
    /// The `HealthEventsConfig` the storing call carries, or `None` for a call that names
    /// no configuration at all.
    config: Option<Value>,
}

/// A local health-events configuration, the block a request supplies or omits as a whole
/// (`smithy_query(query="shape",shape="LocalHealthEventsConfig")`).
fn local(status: &str, health_score_threshold: f64, min_traffic_impact: f64) -> Value {
    json!({
        "Status": status,
        "HealthScoreThreshold": health_score_threshold,
        "MinTrafficImpact": min_traffic_impact,
    })
}

/// Every configuration the rows are checked on. The values are the published minimum
/// ([`PERCENTAGE_MIN`]), values inside the range, and the largest one this service stores
/// (just below [`PERCENTAGE_MAX`]).
fn config_cases() -> Vec<ConfigCase> {
    vec![
        ConfigCase {
            case: "no configuration at all",
            config: None,
        },
        ConfigCase {
            case: "only the availability threshold",
            config: Some(json!({ "AvailabilityScoreThreshold": 95.0 })),
        },
        ConfigCase {
            case: "only the performance threshold",
            config: Some(json!({ "PerformanceScoreThreshold": 92.25 })),
        },
        ConfigCase {
            case: "both thresholds",
            config: Some(json!({
                "AvailabilityScoreThreshold": 99.75,
                "PerformanceScoreThreshold": 0.25,
            })),
        },
        ConfigCase {
            case: "a threshold configured at the published minimum",
            config: Some(json!({ "AvailabilityScoreThreshold": PERCENTAGE_MIN })),
        },
        ConfigCase {
            case: "the other threshold configured at the published minimum",
            config: Some(json!({ "PerformanceScoreThreshold": PERCENTAGE_MIN })),
        },
        ConfigCase {
            case: "only a local availability configuration",
            config: Some(json!({
                "AvailabilityLocalHealthEventsConfig": local("ENABLED", 90.0, 0.5),
            })),
        },
        ConfigCase {
            case: "only a local performance configuration",
            config: Some(json!({
                "PerformanceLocalHealthEventsConfig": local("DISABLED", 50.0, 0.0),
            })),
        },
        ConfigCase {
            case: "both local configurations and neither threshold",
            config: Some(json!({
                "AvailabilityLocalHealthEventsConfig": local("ENABLED", 90.0, 0.5),
                "PerformanceLocalHealthEventsConfig": local("ENABLED", 50.0, 0.25),
            })),
        },
        ConfigCase {
            case: "one threshold beside a local configuration",
            config: Some(json!({
                "PerformanceScoreThreshold": 10.5,
                "AvailabilityLocalHealthEventsConfig": local("ENABLED", 90.0, 0.5),
            })),
        },
        ConfigCase {
            case: "an empty configuration",
            config: Some(json!({})),
        },
    ]
}

/// `GET /v20210603/Monitors/{name}`, asserting the read succeeded.
async fn get_monitor(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, got) = call(
        router,
        "GET",
        &format!("/v20210603/Monitors/{}", label(name)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMonitor expected 200, got {status} with {got}"
    );
    got
}

/// RULE, with the configuration stored by `CreateMonitor`: the reported configuration is
/// the one the create carried, member for member.
#[tokio::test]
async fn get_monitor_reports_the_configuration_create_monitor_stored_member_for_member() {
    let router = emulator();

    for (index, expected) in config_cases().into_iter().enumerate() {
        let name = format!("created-config-{index}");
        let mut body = json!({ "MonitorName": name });
        if let Some(config) = expected.config.as_ref() {
            body["HealthEventsConfig"] = config.clone();
        }
        create_monitor(&router, body).await;

        let got = get_monitor(&router, expected.case, &name).await;
        assert_eq!(
            member(&got, "HealthEventsConfig"),
            expected.config.as_ref(),
            "case {:?}: expected HealthEventsConfig {:?}, got {got}",
            expected.case,
            expected.config
        );
    }
}

/// RULE, with the configuration stored by `UpdateMonitor` — the operation the recorded
/// divergence came through: a monitor created without any configuration and then updated
/// reports the configuration the UPDATE carried, member for member.
#[tokio::test]
async fn get_monitor_reports_the_configuration_update_monitor_stored_member_for_member() {
    let router = emulator();

    for (index, expected) in config_cases().into_iter().enumerate() {
        let name = format!("updated-config-{index}");
        create_monitor(&router, json!({ "MonitorName": name })).await;

        // A monitor nothing has configured carries no configuration at all.
        let before = get_monitor(&router, expected.case, &name).await;
        assert_eq!(
            member(&before, "HealthEventsConfig"),
            None,
            "case {:?}: a monitor created without a configuration must report none, got {before}",
            expected.case
        );

        let Some(config) = expected.config.as_ref() else {
            continue;
        };
        let (status, updated) = call(
            &router,
            "PATCH",
            &format!("/v20210603/Monitors/{}", label(&name)),
            Some(json!({ "HealthEventsConfig": config })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: UpdateMonitor expected 200, got {status} with {updated}",
            expected.case
        );

        let got = get_monitor(&router, expected.case, &name).await;
        assert_eq!(
            member(&got, "HealthEventsConfig"),
            Some(config),
            "case {:?}: expected HealthEventsConfig {config:?}, got {got}",
            expected.case
        );
    }
}

/// RULE applied to the read-modify-write a client makes of it: writing back exactly what a
/// read reported leaves the monitor holding exactly that, so the cycle converges instead of
/// pinning the members the client never named.
#[tokio::test]
async fn writing_back_what_a_read_reported_changes_nothing() {
    let router = emulator();

    for (index, expected) in config_cases().into_iter().enumerate() {
        let Some(config) = expected.config.clone() else {
            continue;
        };
        let name = format!("round-trip-config-{index}");
        create_monitor(
            &router,
            json!({ "MonitorName": name, "HealthEventsConfig": config }),
        )
        .await;

        let first = get_monitor(&router, expected.case, &name).await;
        let reported = member(&first, "HealthEventsConfig")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let (status, updated) = call(
            &router,
            "PATCH",
            &format!("/v20210603/Monitors/{}", label(&name)),
            Some(json!({ "HealthEventsConfig": reported.clone() })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: writing back the reported configuration expected 200, got {status} with \
             {updated}",
            expected.case
        );

        let second = get_monitor(&router, expected.case, &name).await;
        assert_eq!(
            member(&second, "HealthEventsConfig"),
            member(&first, "HealthEventsConfig"),
            "case {:?}: writing back {reported:?} must change nothing, got {second}",
            expected.case
        );
    }
}

/// RULE: the published range of a threshold still bounds the values a request may carry —
/// the member-by-member reporting above changes which members are WRITTEN, not which values
/// are accepted. A value outside `Percentage`'s `@range` is refused by the boundary walk,
/// and nothing is stored for it.
#[tokio::test]
async fn a_threshold_outside_the_published_range_is_still_refused() {
    let router = emulator();

    // Just past each published bound, on each threshold, through both calls that carry a
    // configuration.
    let values = [PERCENTAGE_MIN - 0.5, PERCENTAGE_MAX + 0.5];
    let members = ["AvailabilityScoreThreshold", "PerformanceScoreThreshold"];

    for (index, threshold) in members.into_iter().enumerate() {
        for value in values {
            let case = format!("{threshold}={value}");

            let name = format!("out-of-range-{index}-{}", value < PERCENTAGE_MIN);
            let (status, refused) = call(
                &router,
                "POST",
                "/v20210603/Monitors",
                Some(json!({
                    "MonitorName": name,
                    "HealthEventsConfig": { threshold: value },
                })),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: CreateMonitor expected 400, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "BadRequestException",
                "case {case:?}: expected the boundary refusal, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                INVALID_REQUEST_BODY_MESSAGE,
                "case {case:?}: expected the boundary sentence, got {refused}"
            );

            // The refused create stored nothing, so the name is still free: the same value
            // is now refused on an update of a monitor that does exist, which leaves its
            // configuration as it was.
            create_monitor(&router, json!({ "MonitorName": name })).await;
            let (status, refused) = call(
                &router,
                "PATCH",
                &format!("/v20210603/Monitors/{}", label(&name)),
                Some(json!({ "HealthEventsConfig": { threshold: value } })),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: UpdateMonitor expected 400, got {status} with {refused}"
            );
            let got = get_monitor(&router, &case, &name).await;
            assert_eq!(
                member(&got, "HealthEventsConfig"),
                None,
                "case {case:?}: a refused update must leave the monitor unconfigured, got {got}"
            );
        }
    }
}
