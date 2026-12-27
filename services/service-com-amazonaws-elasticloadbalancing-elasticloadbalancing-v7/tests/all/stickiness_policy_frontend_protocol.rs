// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE refusing a session-stickiness policy on a listener whose frontend protocol
//! cannot carry one.
//!
//! RULE: a session stickiness policy follows a cookie the client carries, which only an HTTP
//! or HTTPS listener reads, so enabling one on a listener of any other frontend protocol is
//! refused `InvalidConfigurationRequest` with the sentence Elastic Load Balancing words over
//! the POLICY and the protocols such a policy may be associated with: the fixed text " can be
//! associated only with a listener with one of " and " as frontend protocol", with the policy
//! the request named ahead of it and the allowed frontend protocols inside it. The refusal
//! names neither the load balancer nor the port, because neither is what the caller has to
//! change.
//!
//! The rows span what the rule generalises over: the KIND of session stickiness policy
//! (application-controlled and duration-based, the two operations that create one), the
//! frontend protocol of the listener it is enabled on (both protocols that carry no cookie,
//! and both that do — where the same policy is ACCEPTED), the port the listener is on, and
//! the form of the policy's name.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, error_message_bytes, param};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The load balancer every row enables a policy on.
const LOAD_BALANCER: &str = "stickiness-protocol-lb";

/// One listener of the load balancer below: its frontend protocol and the port it is on.
struct Listener {
    protocol: &'static str,
    port: i32,
}

/// The listeners the load balancer carries: the two frontend protocols that read a cookie
/// and the two that do not, each on a port of its own.
const LISTENERS: &[Listener] = &[
    Listener {
        protocol: "HTTP",
        port: 80,
    },
    Listener {
        protocol: "HTTPS",
        port: 443,
    },
    Listener {
        protocol: "TCP",
        port: 8443,
    },
    Listener {
        protocol: "SSL",
        port: 9443,
    },
];

/// The certificate the HTTPS and SSL listeners present, which this crate's own suites use for
/// a listener that terminates TLS.
const CERTIFICATE: &str = "arn:aws:iam::000000000000:server-certificate/elb-cert";

/// Create the load balancer with every listener of [`LISTENERS`].
async fn create_load_balancer(router: &MultiServiceRouter) {
    let mut params = vec![
        param("LoadBalancerName", LOAD_BALANCER),
        param("AvailabilityZones.member.1", &format!("{REGION}a")),
    ];
    for (index, listener) in LISTENERS.iter().enumerate() {
        let member = index + 1;
        params.push(param(
            &format!("Listeners.member.{member}.Protocol"),
            listener.protocol,
        ));
        params.push(param(
            &format!("Listeners.member.{member}.LoadBalancerPort"),
            &listener.port.to_string(),
        ));
        params.push(param(
            &format!("Listeners.member.{member}.InstancePort"),
            "8080",
        ));
        if matches!(listener.protocol, "HTTPS" | "SSL") {
            params.push(param(
                &format!("Listeners.member.{member}.SSLCertificateId"),
                CERTIFICATE,
            ));
        }
    }
    let created = call(router, REGION, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// Enable exactly `policy_name` on the listener at `port`.
async fn enable(
    router: &MultiServiceRouter,
    port: i32,
    policy_name: &str,
) -> super::wire::Wire {
    call(
        router,
        REGION,
        "SetLoadBalancerPoliciesOfListener",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("LoadBalancerPort", &port.to_string()),
            param("PolicyNames.member.1", policy_name),
        ],
    )
    .await
}

/// RULE: a session stickiness policy is refused on a listener that reads no cookie, in the
/// sentence the service words over the policy and the protocols it may be associated with —
/// and the same policy is accepted on a listener that does read one.
#[tokio::test]
async fn a_session_stickiness_policy_names_the_protocols_it_may_be_associated_with() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;

    // (what the row exercises, the operation that creates the policy, its own name, the
    //  member that operation needs beside the name)
    let policies: &[(&str, &str, &str, (&str, &str))] = &[
        (
            "an application-controlled stickiness policy",
            "CreateAppCookieStickinessPolicy",
            "sim2real-app-policy",
            ("CookieName", "ordersession"),
        ),
        (
            "a duration-based stickiness policy",
            "CreateLBCookieStickinessPolicy",
            "LB-Cookie-Policy-2",
            ("CookieExpirationPeriod", "300"),
        ),
    ];

    for (case, operation, policy_name, (member, value)) in policies {
        let created = call(
            &router,
            REGION,
            operation,
            &[
                param("LoadBalancerName", LOAD_BALANCER),
                param("PolicyName", policy_name),
                param(member, value),
            ],
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: {operation} must answer 200, got {}",
            created.body
        );

        for listener in LISTENERS {
            let answer = enable(&router, listener.port, policy_name).await;
            // Only a listener whose frontend protocol reads the client's cookie may carry it.
            let carries_sessions = matches!(listener.protocol, "HTTP" | "HTTPS");
            if carries_sessions {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?} on a {} listener: the policy must be accepted, got {} with {}",
                    listener.protocol, answer.status, answer.body
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (409, "InvalidConfigurationRequest"),
                "case {case:?} on a {} listener: expected 409 InvalidConfigurationRequest, \
                 got {} with {}",
                listener.protocol,
                answer.status,
                answer.body
            );
            assert_eq!(
                error_message_bytes(&answer),
                format!(
                    "{policy_name} can be associated only with a listener with one of HTTP, \
                     HTTPS as frontend protocol"
                ),
                "case {case:?} on a {} listener: expected the service's own sentence, got {}",
                listener.protocol,
                answer.body
            );
        }
    }
}
