// SPDX-License-Identifier: CC0-1.0

//! Which listeners carry an `AlpnPolicy` at all, over the wire.
//!
//! The rule under test: **an ALPN policy is negotiated INSIDE the TLS handshake, so only a
//! listener that terminates one carries the member — `CreateListenerInput$AlpnPolicy` is
//! "[TLS listeners] The name of the Application-Layer Protocol Negotiation (ALPN) policy"
//! (`smithy_query(query="doc",shape="CreateListenerInput",member="AlpnPolicy")`). A
//! `CreateListener` or `ModifyListener` that names a policy for a listener whose protocol
//! terminates no TLS is refused `ValidationError` with the fixed text "ALPN policy cannot be
//! set for non secure listeners", and nothing is created or changed; a request naming no
//! policy is judged by none of this, whatever the protocol.**
//!
//! The rows span what the rule generalises over: every protocol `ProtocolEnum` names
//! (`smithy_query(query="shape",shape="ProtocolEnum")`), on the load balancer family whose
//! listeners carry it, plus a Gateway Load Balancer's listener, which names no protocol at
//! all. Every refusal row also reads the load balancer's listeners back, because a refused
//! create must leave none behind. WHICH policy name is asked for is the catalogue's own rule
//! (`src/state/alpn_policy_names.rs`) and not this suite's.
//!
//! The wire harness (`emulator`, `call`, `action`, `p`) comes from `provisioning_loop`, and
//! the message reader from `target_group_attributes_and_modification`; nothing here restates
//! them.

use crate::provisioning_loop::{action, call, emulator, members, p, Reply};
use crate::target_group_attributes_and_modification::unescaped;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code Elastic Load Balancing answers a value it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The refusal a policy on a listener that terminates no TLS earns, as Elastic Load
/// Balancing words it.
const INSECURE_LISTENER_REFUSAL: &str = "ALPN policy cannot be set for non secure listeners";

/// One published policy name, which is what every row below asks for.
const POLICY: &str = "HTTP2Preferred";

/// A certificate ARN a TLS-terminating listener's default certificate resolves to, so a row
/// that needs one reaches the clause under test rather than the certificate refusal pinned in
/// `all/listener_tls_certificates.rs`.
const CERTIFICATE: &str = "arn:aws:acm:us-west-2:000000000000:certificate/alpn-protocol";

/// One row: the case name, the load balancer's `Type`, the listener's `Protocol` (empty for a
/// family whose listeners carry none), its `Port` (empty likewise), and whether such a
/// listener carries an ALPN policy.
struct Row {
    case: &'static str,
    lb_type: &'static str,
    protocol: &'static str,
    port: &'static str,
    secure: bool,
}

/// The whole protocol value list, each on the family whose listeners carry it, and the
/// listener that carries no protocol at all.
const ROWS: &[Row] = &[
    Row {
        case: "an application load balancer's HTTPS listener",
        lb_type: "application",
        protocol: "HTTPS",
        port: "443",
        secure: true,
    },
    Row {
        case: "a network load balancer's TLS listener",
        lb_type: "network",
        protocol: "TLS",
        port: "443",
        secure: true,
    },
    Row {
        case: "an application load balancer's HTTP listener",
        lb_type: "application",
        protocol: "HTTP",
        port: "80",
        secure: false,
    },
    Row {
        case: "a network load balancer's TCP listener",
        lb_type: "network",
        protocol: "TCP",
        port: "80",
        secure: false,
    },
    Row {
        case: "a network load balancer's UDP listener",
        lb_type: "network",
        protocol: "UDP",
        port: "53",
        secure: false,
    },
    Row {
        case: "a network load balancer's TCP_UDP listener",
        lb_type: "network",
        protocol: "TCP_UDP",
        port: "5353",
        secure: false,
    },
    Row {
        case: "a network load balancer's QUIC listener",
        lb_type: "network",
        protocol: "QUIC",
        port: "784",
        secure: false,
    },
    Row {
        case: "a network load balancer's TCP_QUIC listener",
        lb_type: "network",
        protocol: "TCP_QUIC",
        port: "785",
        secure: false,
    },
    Row {
        case: "a gateway load balancer's listener, which names no protocol",
        lb_type: "gateway",
        protocol: "",
        port: "",
        secure: false,
    },
];

impl Row {
    /// The `Protocol` and `Port` of the target group this row's listener forwards to: a load
    /// balancer and the target groups it forwards to carry the same KIND of traffic
    /// (`TargetGroup$Protocol`), so the group follows the FAMILY rather than the listener's
    /// own protocol.
    fn target_group_traffic(&self) -> (&'static str, &'static str) {
        match self.lb_type {
            "application" => ("HTTP", "80"),
            "gateway" => ("GENEVE", "6081"),
            _ => ("TCP", "443"),
        }
    }
}

/// Create the load balancer and the target group `row` needs, and answer their ARNs.
async fn provisioned(router: &MultiServiceRouter, row: &Row, name: &str) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", row.lb_type));
    // Every protocol under test is one an IPv4 load balancer serves ("You can’t specify the
    // UDP, TCP_UDP, QUIC, or TCP_QUIC protocol if dual-stack mode is enabled"), and a Gateway
    // Load Balancer carries IPv4 addresses alone.
    form.push(p("IpAddressType", "ipv4"));
    form.push(p("Subnets.member.1", "subnet-aaaa0001"));
    form.push(p("Subnets.member.2", "subnet-aaaa0002"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the load balancer to be created, got {} body {}",
        row.case, reply.status, reply.body
    );
    let load_balancer = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));

    let (protocol, port) = row.target_group_traffic();
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("{name}-tg")));
    form.push(p("Protocol", protocol));
    form.push(p("Port", port));
    form.push(p("VpcId", "vpc-aaaa0001"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the target group to be created, got {} body {}",
        row.case, reply.status, reply.body
    );
    let target_group = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body));
    (load_balancer, target_group)
}

/// Ask for a listener of `row`, naming an ALPN policy when `policy` is set, and answer the
/// reply whatever it is.
async fn create_listener(
    router: &MultiServiceRouter,
    row: &Row,
    load_balancer_arn: &str,
    target_group_arn: &str,
    policy: Option<&str>,
) -> Reply {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer_arn));
    if !row.protocol.is_empty() {
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", row.port));
    }
    if row.secure {
        form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    }
    if let Some(policy) = policy {
        form.push(p("AlpnPolicy.member.1", policy));
    }
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", target_group_arn));
    call(router, &form).await
}

/// How many listeners `load_balancer_arn` holds, read back the way a client reads them.
async fn listener_count(router: &MultiServiceRouter, load_balancer_arn: &str) -> usize {
    let mut form = action("DescribeListeners");
    form.push(p("LoadBalancerArn", load_balancer_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "expected the listeners of {load_balancer_arn} to be described, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "Listeners").len()
}

/// RULE: `CreateListener` takes an ALPN policy only for a listener that terminates TLS, and
/// refuses it for every other with the fixed text — leaving no listener behind.
#[tokio::test]
async fn a_create_takes_an_alpn_policy_only_on_a_secure_listener() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("alpn-create-{index}");
        let (load_balancer, target_group) = provisioned(&router, row, &name).await;
        let reply =
            create_listener(&router, row, &load_balancer, &target_group, Some(POLICY)).await;
        if row.secure {
            assert_eq!(
                (reply.status, members(&reply.body, "AlpnPolicy").as_slice()),
                (200, [POLICY.to_string()].as_slice()),
                "case {:?}: expected the policy to be accepted and reported, got {} body {}",
                row.case,
                reply.status,
                reply.body
            );
            continue;
        }
        let message = unescaped(&reply.text("Message").unwrap_or_default());
        assert_eq!(
            (reply.status, reply.error_code().as_str(), message.as_str()),
            (400, VALIDATION_ERROR, INSECURE_LISTENER_REFUSAL),
            "case {:?}: expected the fixed refusal, got {} body {}",
            row.case,
            reply.status,
            reply.body
        );
        assert_eq!(
            listener_count(&router, &load_balancer).await,
            0,
            "case {:?}: a refused create must leave no listener behind",
            row.case
        );
    }
}

/// RULE: the same listener is created without the member, whatever its protocol — a request
/// that names a policy is what the clause is about.
#[tokio::test]
async fn a_create_naming_no_policy_is_accepted_on_every_listener() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("alpn-absent-{index}");
        let (load_balancer, target_group) = provisioned(&router, row, &name).await;
        let reply = create_listener(&router, row, &load_balancer, &target_group, None).await;
        assert_eq!(
            (reply.status, reply.text("AlpnPolicy")),
            (200, None),
            "case {:?}: expected the listener to be created holding no policy, got {} body {}",
            row.case,
            reply.status,
            reply.body
        );
    }
}

/// RULE: `ModifyListener` is held to the same clause, against the protocol the call LEAVES the
/// listener on — a policy set while the listener is moved onto a secure protocol is accepted,
/// and one set on a listener that stays insecure is refused, leaving the listener the policy
/// it already holds.
#[tokio::test]
async fn a_modification_is_judged_by_the_protocol_it_leaves_the_listener_on() {
    let (router, _engine) = emulator();
    // The TCP row: a Network Load Balancer, which is the family whose listeners can be moved
    // between a protocol that terminates TLS and one that does not.
    let tcp = &ROWS[3];
    let (load_balancer, target_group) = provisioned(&router, tcp, "alpn-modify").await;
    let created = create_listener(&router, tcp, &load_balancer, &target_group, None).await;
    assert_eq!(
        created.status, 200,
        "expected the TCP listener to be created, got {} body {}",
        created.status, created.body
    );
    let listener = created
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("no ListenerArn in {}", created.body));

    // A policy alone, on the listener that stays TCP: refused, and it keeps none.
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", &listener));
    form.push(p("AlpnPolicy.member.1", POLICY));
    let refused = call(&router, &form).await;
    let message = unescaped(&refused.text("Message").unwrap_or_default());
    assert_eq!(
        (
            refused.status,
            refused.error_code().as_str(),
            message.as_str()
        ),
        (400, VALIDATION_ERROR, INSECURE_LISTENER_REFUSAL),
        "case a policy on a listener that stays TCP: expected the fixed refusal, got {} body {}",
        refused.status,
        refused.body
    );
    let mut read = action("DescribeListeners");
    read.push(p("ListenerArns.member.1", &listener));
    let described = call(&router, &read).await;
    assert_eq!(
        described.text("AlpnPolicy"),
        None,
        "case after the refusal: expected the listener to hold no policy, got {}",
        described.body
    );

    // The same policy with the protocol moved to TLS in the SAME call: accepted, because the
    // listener this call leaves behind terminates TLS.
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", &listener));
    form.push(p("Protocol", "TLS"));
    form.push(p("Port", "443"));
    form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    form.push(p("AlpnPolicy.member.1", POLICY));
    let accepted = call(&router, &form).await;
    assert_eq!(
        (accepted.status, members(&accepted.body, "AlpnPolicy").as_slice()),
        (200, [POLICY.to_string()].as_slice()),
        "case a policy set while moving onto TLS: expected it to be accepted, got {} body {}",
        accepted.status,
        accepted.body
    );
}
