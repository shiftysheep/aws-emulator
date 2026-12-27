// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a request naming a policy that does not exist is refused with, over every
//! operation of this service that resolves a policy by name.
//!
//! RULE: `PolicyNotFoundException` — "One or more of the specified policies do not exist" —
//! is stated as Elastic Load Balancing words it: the fixed text "There is no policy with
//! name " and, where the request named a load balancer, " for load balancer ", with the
//! names taken from the request and NO terminating full stop. A policy is a policy OF a load
//! balancer, so a request that named one has its refusal stated over both names and a
//! request that named none — the sample catalogue this service predefines — over the policy
//! alone.
//!
//! The rows span what the rule generalises over: the OPERATION that resolves the name
//! (`DescribeLoadBalancerPolicies`, which reads a policy, and the two that ENABLE one, on a
//! listener and on an instance port), the form of the policy name (hyphenated, mixed case,
//! one carrying digits, and a single-character one — every form `PolicyName` accepts, which
//! is "alphanumeric characters and dashes"), and whether the request named a load balancer
//! at all.
//!
//! A deleted policy is the case the rule is read on — a name that WAS a policy of this load
//! balancer and is one no longer — beside a name nothing ever created.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, error_message, param, Wire};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The load balancer every row's policy belongs to.
const LOAD_BALANCER: &str = "policy-sentence-lb";

/// The listener the enabling row addresses, and the instance port behind it.
const LISTENER_PORT: i32 = 80;
const INSTANCE_PORT: i32 = 8080;

/// Create the load balancer every row names, with one HTTP listener.
async fn create_load_balancer(router: &MultiServiceRouter) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Listeners.member.1.Protocol", "HTTP"),
            param(
                "Listeners.member.1.LoadBalancerPort",
                &LISTENER_PORT.to_string(),
            ),
            param(
                "Listeners.member.1.InstancePort",
                &INSTANCE_PORT.to_string(),
            ),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// Create one policy of the catalogue's own type and then DELETE it, so the name the rows
/// below name is one this load balancer held and holds no longer.
async fn create_and_delete_policy(router: &MultiServiceRouter, policy_name: &str) {
    let created = call(
        router,
        REGION,
        "CreateLBCookieStickinessPolicy",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("PolicyName", policy_name),
            param("CookieExpirationPeriod", "60"),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {policy_name:?}: CreateLBCookieStickinessPolicy must answer 200, got {}",
        created.body
    );
    let deleted = call(
        router,
        REGION,
        "DeleteLoadBalancerPolicy",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("PolicyName", policy_name),
        ],
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {policy_name:?}: DeleteLoadBalancerPolicy must answer 200, got {}",
        deleted.body
    );
}

/// Ask one operation about `policy_name`, as that operation names a policy.
async fn refused(router: &MultiServiceRouter, operation: &str, policy_name: &str) -> Wire {
    let params = match operation {
        "DescribeLoadBalancerPolicies" => vec![
            param("LoadBalancerName", LOAD_BALANCER),
            param("PolicyNames.member.1", policy_name),
        ],
        "SetLoadBalancerPoliciesOfListener" => vec![
            param("LoadBalancerName", LOAD_BALANCER),
            param("LoadBalancerPort", &LISTENER_PORT.to_string()),
            param("PolicyNames.member.1", policy_name),
        ],
        "SetLoadBalancerPoliciesForBackendServer" => vec![
            param("LoadBalancerName", LOAD_BALANCER),
            param("InstancePort", &INSTANCE_PORT.to_string()),
            param("PolicyNames.member.1", policy_name),
        ],
        other => panic!("case {other:?}: no such operation in this suite"),
    };
    call(router, REGION, operation, &params).await
}

/// The operations that resolve a policy by name, each of which states the refusal.
const OPERATIONS: &[&str] = &[
    "DescribeLoadBalancerPolicies",
    "SetLoadBalancerPoliciesOfListener",
    "SetLoadBalancerPoliciesForBackendServer",
];

/// RULE: every operation that resolves a policy name the load balancer does not hold is
/// refused `PolicyNotFound` with the sentence Elastic Load Balancing words, naming the
/// policy and the load balancer and ending with no full stop.
#[tokio::test]
async fn a_policy_that_does_not_exist_is_refused_in_one_sentence() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;

    // The policy names the rows name: each is created and deleted first where it could be
    // created at all, so the name is one this load balancer HELD, and the last is a name
    // nothing ever created.
    let deleted_names: &[(&str, &str)] = &[
        ("a hyphenated name", "sim2real-gone-policy"),
        ("a name in mixed case", "Gone-Policy"),
        ("a name carrying digits", "policy7"),
        ("a single-character name", "p"),
    ];
    for (case, policy_name) in deleted_names {
        create_and_delete_policy(&router, policy_name).await;
        for operation in OPERATIONS {
            let answer = refused(&router, operation, policy_name).await;
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (400, "PolicyNotFound"),
                "case {case:?} on {operation}: expected 400 PolicyNotFound, got {} with {}",
                answer.status,
                answer.body
            );
            assert_eq!(
                error_message(&answer),
                format!("There is no policy with name {policy_name} for load balancer {LOAD_BALANCER}"),
                "case {case:?} on {operation}: expected the service's own sentence, got {}",
                answer.body
            );
        }
    }

    // A name nothing ever created is the same refusal, stated the same way.
    for operation in OPERATIONS {
        let answer = refused(&router, operation, "never-created").await;
        assert_eq!(
            error_message(&answer),
            format!("There is no policy with name never-created for load balancer {LOAD_BALANCER}"),
            "case a name nothing created on {operation}: expected the service's own sentence, \
             got {}",
            answer.body
        );
    }

    // And a request that named NO load balancer asks about the sample catalogue, so its
    // refusal is stated over the policy alone — still with no terminating full stop.
    for (case, policy_name) in [
        ("a name no sample policy carries", "ELBSample-NotAPolicy"),
        ("a name this load balancer held", "sim2real-gone-policy"),
    ] {
        let answer = call(
            &router,
            REGION,
            "DescribeLoadBalancerPolicies",
            &[param("PolicyNames.member.1", policy_name)],
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, "PolicyNotFound"),
            "case {case:?}: expected 400 PolicyNotFound, got {} with {}",
            answer.status,
            answer.body
        );
        assert_eq!(
            error_message(&answer),
            format!("There is no policy with name {policy_name}"),
            "case {case:?}: a request naming no load balancer states the policy alone, got {}",
            answer.body
        );
    }
}
