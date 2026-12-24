// SPDX-License-Identifier: CC0-1.0

//! WHICH `AlpnPolicy` a listener may be written with, driven over the wire exactly as a
//! client drives it: `CreateListener`, `ModifyListener` and `DescribeListeners`.
//!
//! One rule is asserted here, over a SET of lists rather than over the one call a recording
//! happens to carry: **a write that names `AlpnPolicy` names AT MOST ONE policy, out of the
//! names the member publishes — a longer list is refused HTTP 400 `ValidationError` stating
//! the bound and the count the request sent, a name outside the catalogue is refused HTTP 400
//! `ALPNPolicyNotFound` stating that name, and in either case the listener is left exactly as
//! it was**: the create mints none, and the modification leaves the policy the listener
//! already holds.
//!
//! Grounded in the model: `AlpnPolicy` targets a list shape the model constrains by nothing
//! (`smithy_query(query="shape",shape="AlpnPolicyName")`), while the member's own
//! documentation carries both clauses — "You can specify one policy name. The following are
//! the possible values: HTTP1Only HTTP2Only HTTP2Optional HTTP2Preferred None"
//! (`smithy_query(query="doc",shape="CreateListenerInput",member="AlpnPolicy")`, and the same
//! sentence on `ModifyListenerInput$AlpnPolicy`) — so the clauses are the handlers' to
//! enforce. The code of the second refusal is the modelled
//! `ALPNPolicyNotSupportedException`'s own awsQuery code
//! (`smithy_query(query="shape",shape="ALPNPolicyNotSupportedException")`).
//!
//! The rows differ along what the rule generalises over: how MANY names the list carries
//! (none, one, two in either order, three), WHICH names they are (every published one, a name
//! near a published one, a name of another protocol generation, a differently cased spelling,
//! a wire protocol identifier rather than a policy, and the empty value), and WHICH write
//! carries them (the create and the modification, which the rule holds of alike).
//!
//! What a listener then REPORTS for the member is `all/listener_alpn_policy_member.rs`, and
//! what each published name offers a client during the handshake is
//! `all/alb_negotiated_application_protocol.rs`; the harness is `all/provisioning_loop.rs`'s,
//! reused rather than written twice.

use crate::alb_negotiated_application_protocol::{
    create_network_load_balancer, create_tcp_target_group,
};
use crate::forward_action_config_and_mutual_authentication::describe_listener;
use crate::provisioning_loop::{action, call, emulator, first_text, members, p, Reply};
use crate::target_group_attributes_and_modification::unescaped;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::{
    alpn_policy_count_message, alpn_policy_not_found_message, ALPN_POLICIES_PER_LISTENER,
    ALPN_POLICY_NAMES,
};
use smithy_server_runtime::MultiServiceRouter;

/// A certificate ARN a TLS listener's default certificate resolves to, so every row reaches
/// the ALPN clauses rather than the certificate refusal pinned in
/// `all/listener_tls_certificates.rs`.
const CERTIFICATE: &str = "arn:aws:acm:us-west-2:000000000000:certificate/alpn-validation";

/// The code this service answers a value rule its model states in prose with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The awsQuery code of `ALPNPolicyNotSupportedException`
/// (`smithy_query(query="shape",shape="ALPNPolicyNotSupportedException")`).
const ALPN_POLICY_NOT_FOUND: &str = "ALPNPolicyNotFound";

/// The policy the listener a modification is refused on already holds, so "unchanged" is
/// something a read can state.
const HELD_POLICY: &str = "HTTP1Only";

/// What a write naming one `AlpnPolicy` list must answer.
#[derive(Debug, PartialEq, Eq)]
enum Expected {
    /// The list is stored, and a read reports exactly these names.
    Accepted,
    /// HTTP 400 under `code`, with this exact message, and nothing written.
    Refused { code: &'static str, message: String },
}

/// One row: the `AlpnPolicy` list a write carries and what it must answer.
struct Row {
    case: String,
    policies: Vec<String>,
    expected: Expected,
}

/// The refusal `reply` carries: its status, its code and its message, with the serializer's
/// escaping undone, so one assertion names all three.
fn refusal(reply: &Reply) -> (u16, String, String) {
    (
        reply.status,
        reply.error_code(),
        unescaped(&reply.text("Message").unwrap_or_default()),
    )
}

/// The table every assertion below is made over.
fn table() -> Vec<Row> {
    let mut rows = Vec::new();
    // Every name the member publishes, read from the ONE catalogue of them rather than
    // restated here: each is accepted on its own.
    for policy in ALPN_POLICY_NAMES {
        rows.push(Row {
            case: format!("the published name {policy}"),
            policies: vec![policy.to_string()],
            expected: Expected::Accepted,
        });
    }
    // Names outside the catalogue: one near a published name, one of another protocol
    // generation, one differing only in case, a wire protocol identifier rather than a policy
    // name, and the empty value.
    for policy in ["HTTP2Required", "HTTP3Only", "http2only", "h2", ""] {
        rows.push(Row {
            case: format!("the unpublished name {policy:?}"),
            policies: vec![policy.to_string()],
            expected: Expected::Refused {
                code: ALPN_POLICY_NOT_FOUND,
                message: alpn_policy_not_found_message(policy),
            },
        });
    }
    // Lists past the one policy a listener names: two published names in either order, the
    // same name twice, a published one beside an unpublished one — which is refused on the
    // COUNT, since that clause does not depend on which names the list carries — and three.
    let past_the_bound: &[&[&str]] = &[
        &["HTTP1Only", "HTTP2Only"],
        &["HTTP2Only", "HTTP1Only"],
        &["HTTP2Only", "HTTP2Only"],
        &["HTTP2Required", "HTTP2Optional"],
        &["HTTP1Only", "HTTP2Only", "HTTP2Preferred"],
    ];
    for policies in past_the_bound {
        rows.push(Row {
            case: format!("the list {policies:?}"),
            policies: policies.iter().map(|name| name.to_string()).collect(),
            expected: Expected::Refused {
                code: VALIDATION_ERROR,
                message: alpn_policy_count_message(ALPN_POLICIES_PER_LISTENER, policies.len()),
            },
        });
    }
    rows
}

/// The form fields naming one `AlpnPolicy` list, as a client writes them.
fn alpn_fields(policies: &[String]) -> Vec<(String, String)> {
    policies
        .iter()
        .enumerate()
        .map(|(index, policy)| p(&format!("AlpnPolicy.member.{}", index + 1), policy))
        .collect()
}

/// Create a TLS listener on `port` carrying `policies`.
async fn create_listener(
    router: &MultiServiceRouter,
    load_balancer: &str,
    target_group: &str,
    port: i32,
    policies: &[String],
) -> Reply {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer));
    form.push(p("Protocol", "TLS"));
    form.push(p("Port", &port.to_string()));
    form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    form.extend(alpn_fields(policies));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", target_group));
    call(router, &form).await
}

/// Whether the load balancer holds a listener on `port` — what a refused create must leave
/// untrue.
async fn holds_a_listener_on(router: &MultiServiceRouter, load_balancer: &str, port: i32) -> bool {
    let mut form = action("DescribeListeners");
    form.push(p("LoadBalancerArn", load_balancer));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "reading the load balancer's listeners: expected 200, got {} {}",
        reply.status, reply.body
    );
    members(&reply.body, "Listeners")
        .iter()
        .any(|listener| first_text(listener, "Port").as_deref() == Some(&port.to_string()))
}

/// The ALPN policy names one listener holds now, read back through `DescribeListeners`.
async fn held_policies(router: &MultiServiceRouter, listener_arn: &str) -> Vec<String> {
    let reply = describe_listener(router, listener_arn).await;
    assert_eq!(
        reply.status, 200,
        "reading the listener back: expected 200, got {} {}",
        reply.status, reply.body
    );
    let listener = members(&reply.body, "Listeners")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("the read must report the listener, got {}", reply.body));
    members(&listener, "AlpnPolicy")
}

/// A create carrying an `AlpnPolicy` the service cannot store mints no listener, and one
/// carrying a published name stores exactly it.
#[tokio::test]
async fn create_listener_holds_the_alpn_policy_to_the_published_catalogue() {
    let (router, _engine) = emulator();
    let (network, _published) = create_network_load_balancer(&router, "alpn-create-nlb").await;
    let group = create_tcp_target_group(&router, "alpn-create-tg").await;

    for (index, row) in table().iter().enumerate() {
        // A port nothing else on this load balancer listens on, so each row is judged on its
        // own listener rather than on the duplicate the service refuses.
        let port = 31_000 + index as i32;
        let reply = create_listener(&router, &network, &group, port, &row.policies).await;
        match &row.expected {
            Expected::Accepted => {
                assert_eq!(
                    reply.status, 200,
                    "case {}: expected the create to be accepted, got {} {}",
                    row.case, reply.status, reply.body
                );
                let arn = reply.text("ListenerArn").unwrap_or_else(|| {
                    panic!("case {}: no ListenerArn in {}", row.case, reply.body)
                });
                let held = held_policies(&router, &arn).await;
                assert_eq!(
                    held, row.policies,
                    "case {}: expected the listener to hold {:?}, got {held:?}",
                    row.case, row.policies
                );
            }
            Expected::Refused { code, message } => {
                let answered = refusal(&reply);
                assert_eq!(
                    answered,
                    (400, code.to_string(), message.clone()),
                    "case {}: expected the create to be refused 400 {code} {message:?}, got \
                     {answered:?} in {}",
                    row.case,
                    reply.body
                );
                assert!(
                    !holds_a_listener_on(&router, &network, port).await,
                    "case {}: a refused create must leave no listener on port {port}",
                    row.case
                );
            }
        }
    }
}

/// A modification carrying an `AlpnPolicy` the service cannot store leaves the listener the
/// policy it already holds, and one carrying a published name replaces it.
#[tokio::test]
async fn modify_listener_holds_the_alpn_policy_to_the_published_catalogue() {
    let (router, _engine) = emulator();
    let (network, _published) = create_network_load_balancer(&router, "alpn-modify-nlb").await;
    let group = create_tcp_target_group(&router, "alpn-modify-tg").await;

    for (index, row) in table().iter().enumerate() {
        // One listener per row, each created with the SAME policy, so what the row changes is
        // the list the modification carries and nothing else.
        let port = 32_000 + index as i32;
        let created = create_listener(
            &router,
            &network,
            &group,
            port,
            &[HELD_POLICY.to_string()],
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {}: setting up the listener to modify: expected 200, got {} {}",
            row.case, created.status, created.body
        );
        let arn = created
            .text("ListenerArn")
            .unwrap_or_else(|| panic!("case {}: no ListenerArn in {}", row.case, created.body));

        let mut form = action("ModifyListener");
        form.push(p("ListenerArn", &arn));
        form.extend(alpn_fields(&row.policies));
        let reply = call(&router, &form).await;
        match &row.expected {
            Expected::Accepted => {
                assert_eq!(
                    reply.status, 200,
                    "case {}: expected the modification to be accepted, got {} {}",
                    row.case, reply.status, reply.body
                );
                let held = held_policies(&router, &arn).await;
                assert_eq!(
                    held, row.policies,
                    "case {}: expected the listener to hold {:?} after the modification, got \
                     {held:?}",
                    row.case, row.policies
                );
            }
            Expected::Refused { code, message } => {
                let answered = refusal(&reply);
                assert_eq!(
                    answered,
                    (400, code.to_string(), message.clone()),
                    "case {}: expected the modification to be refused 400 {code} {message:?}, \
                     got {answered:?} in {}",
                    row.case,
                    reply.body
                );
                let held = held_policies(&router, &arn).await;
                assert_eq!(
                    held,
                    vec![HELD_POLICY.to_string()],
                    "case {}: a refused modification must leave the listener holding \
                     [{HELD_POLICY}], got {held:?}",
                    row.case
                );
            }
        }
    }
}
