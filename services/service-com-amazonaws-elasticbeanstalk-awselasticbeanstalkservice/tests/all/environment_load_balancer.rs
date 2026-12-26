// SPDX-License-Identifier: CC0-1.0

//! The ELASTIC LOAD BALANCING v2 resources an environment is served by, asserted
//! where they live: in the store of the service that OWNS load balancers,
//! listeners, rules and target groups.
//!
//! RULE: an environment whose `aws:elasticbeanstalk:environment` /
//! `LoadBalancerType` names one of Elastic Load Balancing v2's families is served
//! by a load balancer that service holds — reported by the ARN it minted, with
//! one listener per listener the environment's configuration states, each
//! forwarding BY DEFAULT to the target group of the environment's default
//! process. An environment that SHARES a balancer (`LoadBalancerIsShared`)
//! creates none of its own and instead adds, to each listener of the balancer
//! `aws:elbv2:loadbalancer` / `SharedLoadBalancer` names, one rule matching the
//! name it publishes — and when it is terminated it takes only its OWN rules
//! away. An environment behind the CLASSIC balancer gets no Elastic Load
//! Balancing v2 resource at all.
//!
//! Elastic Load Balancing v2 and Amazon EC2 are mounted beside Elastic Beanstalk
//! on the one shared engine, which is what the assembled emulator does, and every
//! assertion below is read out of THEIR store rather than out of Elastic
//! Beanstalk's: a resource this service reports but the owning service does not
//! hold fails these tests.
//!
//! The harness is the one `lifecycle.rs` owns.

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use crate::harness::{wait_for_status, Emulator, POLL_INTERVAL, STATUS_DEADLINE, SOLUTION_STACK};

/// The application every environment below is launched under.
const APPLICATION: &str = "ingress-app";

/// The namespace the environment-wide options live in.
const ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";

/// One option setting, as the three form members `CreateEnvironment` takes it in.
type Setting = (String, String, String);

/// One option setting written as a row of a table.
fn setting(namespace: &str, option_name: &str, value: &str) -> Setting {
    (
        namespace.to_string(),
        option_name.to_string(),
        value.to_string(),
    )
}

/// Launch `environment` with `settings`, wait until it reports itself `Ready` —
/// the state in which it publishes the name a shared balancer's rule matches —
/// and answer what `DescribeEnvironmentResources` then reports as its load
/// balancers.
async fn launched(
    emulator: &Emulator,
    environment: &str,
    settings: &[Setting],
    case: &str,
) -> Vec<String> {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert!(
        created.status == 200 || created.error_code() == "InvalidParameterValue",
        "case {case:?}: expected the application to exist, got {} and body {}",
        created.status,
        created.body
    );
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), environment.to_string()),
        (
            "SolutionStackName".to_string(),
            SOLUTION_STACK.as_str().to_string(),
        ),
    ];
    for (index, (namespace, option_name, value)) in settings.iter().enumerate() {
        let member = index + 1;
        params.push((
            format!("OptionSettings.member.{member}.Namespace"),
            namespace.clone(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.OptionName"),
            option_name.clone(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.Value"),
            value.clone(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let answer = emulator.call("CreateEnvironment", &borrowed).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        answer.status, answer.body
    );
    wait_for_status(emulator, case, environment, "Ready").await;
    reported_load_balancers(emulator, environment).await
}

/// What `DescribeEnvironmentResources` reports as the load balancers of
/// `environment`.
async fn reported_load_balancers(emulator: &Emulator, environment: &str) -> Vec<String> {
    let answer = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "expected 200 from DescribeEnvironmentResources, got {} and body {}",
        answer.status, answer.body
    );
    answer
        .values_at("EnvironmentResources/LoadBalancers/member/Name")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The `CNAME` `DescribeEnvironments` reports for `environment` — the name a
/// shared balancer's rule for it matches on.
async fn reported_cname(emulator: &Emulator, environment: &str) -> String {
    let answer = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", environment)],
        )
        .await;
    answer
        .values_at("Environments/member/CNAME")
        .first()
        .map(|cname| (*cname).to_string())
        .unwrap_or_default()
}

/// Look again until `condition` holds of the Elastic Load Balancing store, or
/// until [`STATUS_DEADLINE`] has passed — the CONDITION the caller waits on,
/// never a fixed wait for the clock. Every look makes one further Elastic
/// Beanstalk call, which is what drives the reconcile that provisions an
/// environment's ingress.
async fn wait_until(
    emulator: &Emulator,
    environment: &str,
    case: &str,
    expectation: &str,
    condition: impl Fn(
        &elb::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    ) -> bool,
) {
    let started = std::time::Instant::now();
    loop {
        let held = {
            let state = elb::service_state(emulator.engine().as_ref())
                .expect("the Elastic Load Balancing store is reachable on this engine");
            let store = state.lock();
            condition(&store)
        };
        if held {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: {expectation}"
        );
        let _ = reported_cname(emulator, environment).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `rule` matches on the host `host` and forwards what it matches to a
/// target group.
fn rule_matches(rule: &elb::RuleRecord, host: &str) -> bool {
    rule.conditions.iter().any(|condition| {
        condition
            .values
            .as_ref()
            .is_some_and(|values| values.iter().any(|value| value == host))
    }) && rule
        .actions
        .iter()
        .any(|action| action.target_group_arn.is_some())
}

/// One row of the dedicated-balancer table: the case, the option settings the
/// launch carries, the `Type` Elastic Load Balancing then holds the balancer
/// under, and the listeners it answers on as `(port, protocol)`.
type DedicatedCase = (
    &'static str,
    Vec<Setting>,
    &'static str,
    Vec<(i32, &'static str)>,
);

/// RULE: an environment configured with an Elastic Load Balancing v2 family is
/// served by a load balancer that service holds, with one listener per listener
/// its configuration states, each forwarding by default to the target group of
/// its default process.
#[tokio::test]async fn a_v2_environment_is_served_by_a_load_balancer_elastic_load_balancing_holds() {
    // The rows span what the rule generalises over: the FAMILY named, and which
    // listeners the configuration states (the one every such environment answers
    // on, a second port beside it, and the default one switched off).
    let cases: Vec<DedicatedCase> = vec![
        (
            "an application load balancer",
            vec![setting(ENVIRONMENT, "LoadBalancerType", "application")],
            "application",
            vec![(80, "HTTP")],
        ),
        (
            "a network load balancer",
            vec![setting(ENVIRONMENT, "LoadBalancerType", "network")],
            "network",
            vec![(80, "TCP")],
        ),
        (
            "a second listener beside the default one",
            vec![
                setting(ENVIRONMENT, "LoadBalancerType", "application"),
                setting("aws:elbv2:listener:443", "Protocol", "HTTPS"),
            ],
            "application",
            vec![(80, "HTTP"), (443, "HTTPS")],
        ),
        (
            "the default listener switched off",
            vec![
                setting(ENVIRONMENT, "LoadBalancerType", "application"),
                setting("aws:elbv2:listener:default", "ListenerEnabled", "false"),
                setting("aws:elbv2:listener:8443", "Protocol", "HTTPS"),
            ],
            "application",
            vec![(8443, "HTTPS")],
        ),
    ];
    for (index, (case, settings, lb_type, listeners)) in cases.iter().enumerate() {
        let emulator = Emulator::with_load_balancing_services();
        let environment = format!("ingress-env-{index}");
        launched(&emulator, &environment, settings, case).await;
        wait_until(
            &emulator,
            &environment,
            case,
            "the environment was never given a load balancer",
            |store| !store.load_balancers.is_empty(),
        )
        .await;
        // And the instances behind it: the Auto Scaling group that launches them is
        // attached to the target group, so the targets are the group's own members.
        wait_until(
            &emulator,
            &environment,
            case,
            "the environment's instances were never registered with its target group",
            |store| {
                store
                    .target_groups
                    .values()
                    .any(|group| !group.targets.is_empty())
            },
        )
        .await;
        let reported = reported_load_balancers(&emulator, &environment).await;
        let arn = reported.first().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the environment to report a load balancer")
        });

        let state = elb::service_state(emulator.engine().as_ref())
            .expect("the Elastic Load Balancing store is reachable on this engine");
        let store = state.lock();
        // THE LOAD BALANCER: held by the service that owns one, under the very ARN
        // the environment reports.
        let held = store.load_balancers.get(&arn).cloned().unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected Elastic Load Balancing to hold the load balancer \
                 {arn:?}, it holds {:?}",
                store.load_balancers.keys().collect::<Vec<_>>()
            )
        });
        assert_eq!(
            held.lb_type, *lb_type,
            "case {case:?}: expected a {lb_type} load balancer, got {:?}",
            held.lb_type
        );

        // THE TARGET GROUP: one, the default process's.
        assert_eq!(
            store.target_groups.len(),
            1,
            "case {case:?}: expected exactly one target group, got {:?}",
            store.target_groups.keys().collect::<Vec<_>>()
        );
        let target_group_arn = store
            .target_groups
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the environment to be given a target group")
            });

        // THE LISTENERS: the ones the configuration states, each carrying ONE
        // default rule forwarding to that target group.
        let mut answered: Vec<(i32, String)> = held
            .listener_arns
            .iter()
            .filter_map(|listener_arn| store.listeners.get(listener_arn))
            .map(|listener| {
                (
                    listener.port.unwrap_or_default(),
                    listener.protocol.clone().unwrap_or_default(),
                )
            })
            .collect();
        answered.sort_by_key(|(port, _)| *port);
        let expected: Vec<(i32, String)> = listeners
            .iter()
            .map(|(port, protocol)| (*port, (*protocol).to_string()))
            .collect();
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the listeners {expected:?}, got {answered:?}"
        );
        for listener_arn in &held.listener_arns {
            let listener = store
                .listeners
                .get(listener_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the listener {listener_arn:?} is held"));
            assert!(
                listener.rules.is_empty(),
                "case {case:?}: expected a dedicated listener to carry only its DEFAULT rule, \
                 got {} further rules",
                listener.rules.len()
            );
            let forwarded: Vec<Option<String>> = listener
                .default_actions
                .iter()
                .map(|action| action.target_group_arn.clone())
                .collect();
            assert_eq!(
                forwarded,
                vec![Some(target_group_arn.clone())],
                "case {case:?}: expected the default rule of {listener_arn:?} to forward to \
                 {target_group_arn:?}, got {forwarded:?}"
            );
        }
    }
}

/// RULE: an environment outside those families is served by no Elastic Load
/// Balancing v2 resource — the classic balancer belonging to the other API, and a
/// single-instance environment sitting behind none at all.
#[tokio::test]
async fn an_environment_outside_the_v2_families_gets_no_v2_resource() {
    let cases: Vec<(&str, Vec<Setting>, bool)> = vec![
        (
            "the classic balancer, which the configuration defaults to",
            Vec::new(),
            true,
        ),
        (
            "the classic balancer, named",
            vec![setting(ENVIRONMENT, "LoadBalancerType", "classic")],
            true,
        ),
        (
            "a single-instance environment",
            vec![setting(ENVIRONMENT, "EnvironmentType", "SingleInstance")],
            false,
        ),
    ];
    for (index, (case, settings, reports_a_balancer)) in cases.iter().enumerate() {
        let emulator = Emulator::with_load_balancing_services();
        let environment = format!("classic-env-{index}");
        let reported = launched(&emulator, &environment, settings, case).await;
        assert_eq!(
            !reported.is_empty(),
            *reports_a_balancer,
            "case {case:?}: expected the environment to report {} load balancer, got {reported:?}",
            if *reports_a_balancer { "a" } else { "no" }
        );
        for name in &reported {
            assert!(
                !name.starts_with("arn:"),
                "case {case:?}: expected the stack's own name for a balancer outside Elastic \
                 Load Balancing v2, got {name:?}"
            );
        }
        let state = elb::service_state(emulator.engine().as_ref())
            .expect("the Elastic Load Balancing store is reachable on this engine");
        let store = state.lock();
        assert!(
            store.load_balancers.is_empty() && store.target_groups.is_empty(),
            "case {case:?}: expected Elastic Load Balancing v2 to hold nothing, it holds {:?} \
             and {:?}",
            store.load_balancers.keys().collect::<Vec<_>>(),
            store.target_groups.keys().collect::<Vec<_>>()
        );
    }
}

/// RULE: an environment that SHARES a load balancer adds one rule per listener of
/// it, matching the name the environment publishes and forwarding to its own
/// target group — and its termination takes away only ITS rules, leaving every
/// other environment behind the same balancer served.
#[tokio::test]
async fn a_shared_load_balancer_carries_one_rule_per_environment_behind_it() {
    let case = "two environments sharing one load balancer";
    let emulator = Emulator::with_load_balancing_services();
    // The SHARED balancer is a real one: the balancer of an environment given one
    // of its own, which is what an operator points other environments at.
    let host_environment = "shared-host-env";
    launched(
        &emulator,
        host_environment,
        &[setting(ENVIRONMENT, "LoadBalancerType", "application")],
        case,
    )
    .await;
    wait_until(
        &emulator,
        host_environment,
        case,
        "the host environment was never given a load balancer",
        |store| !store.load_balancers.is_empty(),
    )
    .await;
    let shared_arn = reported_load_balancers(&emulator, host_environment)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host to report a balancer"));
    let listener_arn = {
        let state = elb::service_state(emulator.engine().as_ref())
            .expect("the Elastic Load Balancing store is reachable on this engine");
        let store = state.lock();
        store
            .load_balancers
            .get(&shared_arn)
            .and_then(|held| held.listener_arns.first().cloned())
            .unwrap_or_else(|| panic!("case {case:?}: expected the shared balancer to listen"))
    };

    // Two environments behind it, each adding its own rule.
    let mut hosts: Vec<(String, String)> = Vec::new();
    for name in ["shared-one-env", "shared-two-env"] {
        launched(
            &emulator,
            name,
            &[
                setting(ENVIRONMENT, "LoadBalancerType", "application"),
                setting(ENVIRONMENT, "LoadBalancerIsShared", "true"),
                setting("aws:elbv2:loadbalancer", "SharedLoadBalancer", &shared_arn),
            ],
            case,
        )
        .await;
        hosts.push((name.to_string(), reported_cname(&emulator, name).await));
    }
    for (name, host) in &hosts {
        assert!(
            !host.is_empty(),
            "case {case:?}: expected {name:?} to publish a name to match on"
        );
        let wanted = host.clone();
        let listener = listener_arn.clone();
        wait_until(
            &emulator,
            name,
            case,
            "the environment added no rule to the shared listener",
            move |store| {
                store
                    .listeners
                    .get(&listener)
                    .is_some_and(|held| held.rules.iter().any(|rule| rule_matches(rule, &wanted)))
            },
        )
        .await;
    }

    // The shared balancer now carries one rule per environment behind it.
    {
        let state = elb::service_state(emulator.engine().as_ref())
            .expect("the Elastic Load Balancing store is reachable on this engine");
        let store = state.lock();
        let listener = store
            .listeners
            .get(&listener_arn)
            .unwrap_or_else(|| panic!("case {case:?}: the shared listener is held"));
        assert_eq!(
            listener.rules.len(),
            hosts.len(),
            "case {case:?}: expected one rule per environment behind the balancer, got {}",
            listener.rules.len()
        );
    }

    // TERMINATION takes away only the terminated environment's own rule.
    let (gone, gone_host) = hosts[0].clone();
    let (stays, stays_host) = hosts[1].clone();
    let terminated = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", gone.as_str())])
        .await;
    assert_eq!(
        terminated.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        terminated.status, terminated.body
    );
    wait_for_status(&emulator, case, &gone, "Terminated").await;
    {
        let listener = listener_arn.clone();
        let wanted = gone_host.clone();
        wait_until(
            &emulator,
            &stays,
            case,
            "the terminated environment's rule was never taken off the shared listener",
            move |store| {
                store
                    .listeners
                    .get(&listener)
                    .is_some_and(|held| !held.rules.iter().any(|rule| rule_matches(rule, &wanted)))
            },
        )
        .await;
    }
    let state = elb::service_state(emulator.engine().as_ref())
        .expect("the Elastic Load Balancing store is reachable on this engine");
    let store = state.lock();
    let listener = store
        .listeners
        .get(&listener_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the shared listener is held"));
    assert!(
        listener
            .rules
            .iter()
            .any(|rule| rule_matches(rule, &stays_host)),
        "case {case:?}: expected {stays:?} to still be served by its own rule on the shared \
         listener, got {} rules",
        listener.rules.len()
    );
    assert!(
        store.load_balancers.contains_key(&shared_arn),
        "case {case:?}: expected the shared load balancer to outlive the environment behind it"
    );
}
