// SPDX-License-Identifier: CC0-1.0

//! The certificate a listener that TERMINATES TLS has to be created with.
//!
//! RULE: **a Classic listener whose frontend `Protocol` terminates TLS presents a server
//! certificate to every client that connects to it, and `SSLCertificateId` is the only member
//! that names one — so wherever such a listener is created, a request that names no
//! certificate is refused HTTP 400 `ValidationError` with the fixed sentence "Secure Listeners
//! need to specify a SSLCertificateId", and NOTHING of the request is stored.**
//!
//! The rows span what the rule generalises over: the TLS-terminating protocol (`HTTPS` and
//! `SSL`, the two `Listener$Protocol` documents that negotiate a connection), the form a
//! request names no certificate in (the member left out and a member carrying nothing but
//! blanks), the ports the listener is on, whether `InstanceProtocol` is stated or defaulted,
//! and — as the rows the rule does NOT cover — the same secure listener WITH a certificate and
//! the two protocols that terminate no TLS without one, both of which are accepted.
//!
//! Each row is driven through BOTH operations that create a Classic listener — the create of
//! the load balancer itself and the create of a listener on one that exists — because the rule
//! is about the listener rather than about one operation, and after each refusal the store is
//! read back: the load balancer the refused create named exists not at all, and the load
//! balancer the refused listener-create named carries exactly the listeners it had.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    call, error_message_bytes, kid, kid_text, members, param, parse, Element, Wire,
};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The certificate a listener that terminates TLS presents, which this crate's own suites use
/// for such a listener.
const CERTIFICATE: &str = "arn:aws:iam::000000000000:server-certificate/elb-cert";

/// The code Elastic Load Balancing answers a request whose VALUES it cannot accept with, and
/// the status it answers it with.
const VALIDATION_ERROR: &str = "ValidationError";
const REFUSAL_STATUS: u16 = 400;

/// The sentence a secure listener naming no certificate is refused with — fixed text in full.
const SECURE_LISTENER_SENTENCE: &str = "Secure Listeners need to specify a SSLCertificateId";

/// The error code a describe of a load balancer this region holds none of answers with, and the
/// sentence it words it over: what proves a refused create stored nothing at all.
const LOAD_BALANCER_NOT_FOUND: &str = "LoadBalancerNotFound";

/// The listener the load balancer every listener-create row adds to is created with: a plain
/// HTTP listener on a port none of the rows claims.
const BASE_PORT: i32 = 7000;

/// One listener a row asks for, and whether creating it is accepted.
struct Row {
    case: &'static str,
    protocol: &'static str,
    /// `None` leaves the member out, which takes the documented default (the frontend
    /// protocol).
    instance_protocol: Option<&'static str>,
    load_balancer_port: i32,
    instance_port: i32,
    /// What the request names as `SSLCertificateId`: `None` leaves the member out.
    certificate: Option<&'static str>,
    accepted: bool,
}

/// The rows, spanning the protocol, the form a request names no certificate in, the ports and
/// the two protocols the rule does not reach.
const ROWS: &[Row] = &[
    Row {
        case: "an HTTPS listener naming no certificate",
        protocol: "HTTPS",
        instance_protocol: Some("HTTP"),
        load_balancer_port: 443,
        instance_port: 80,
        certificate: None,
        accepted: false,
    },
    Row {
        case: "an SSL listener naming no certificate",
        protocol: "SSL",
        instance_protocol: Some("TCP"),
        load_balancer_port: 8443,
        instance_port: 8080,
        certificate: None,
        accepted: false,
    },
    Row {
        case: "an HTTPS listener whose certificate member carries only blanks",
        protocol: "HTTPS",
        instance_protocol: Some("HTTPS"),
        load_balancer_port: 8444,
        instance_port: 8443,
        certificate: Some("   "),
        accepted: false,
    },
    Row {
        case: "an SSL listener with a defaulted InstanceProtocol and no certificate",
        protocol: "SSL",
        instance_protocol: None,
        load_balancer_port: 9443,
        instance_port: 9080,
        certificate: None,
        accepted: false,
    },
    Row {
        case: "an HTTPS listener presenting a certificate",
        protocol: "HTTPS",
        instance_protocol: Some("HTTP"),
        load_balancer_port: 1443,
        instance_port: 80,
        certificate: Some(CERTIFICATE),
        accepted: true,
    },
    Row {
        case: "an SSL listener presenting a certificate",
        protocol: "SSL",
        instance_protocol: Some("TCP"),
        load_balancer_port: 2443,
        instance_port: 8080,
        certificate: Some(CERTIFICATE),
        accepted: true,
    },
    Row {
        case: "an HTTP listener, which terminates no TLS",
        protocol: "HTTP",
        instance_protocol: Some("HTTP"),
        load_balancer_port: 80,
        instance_port: 80,
        certificate: None,
        accepted: true,
    },
    Row {
        case: "a TCP listener with a defaulted InstanceProtocol, which terminates no TLS",
        protocol: "TCP",
        instance_protocol: None,
        load_balancer_port: 9000,
        instance_port: 9000,
        certificate: None,
        accepted: true,
    },
];

/// The `Listeners.member.<index>` fields one row's listener is written as.
fn listener_params(row: &Row, index: usize) -> Vec<(String, String)> {
    let member = format!("Listeners.member.{index}");
    let mut params = vec![
        param(&format!("{member}.Protocol"), row.protocol),
        param(
            &format!("{member}.LoadBalancerPort"),
            &row.load_balancer_port.to_string(),
        ),
        param(
            &format!("{member}.InstancePort"),
            &row.instance_port.to_string(),
        ),
    ];
    if let Some(instance_protocol) = row.instance_protocol {
        params.push(param(
            &format!("{member}.InstanceProtocol"),
            instance_protocol,
        ));
    }
    if let Some(certificate) = row.certificate {
        params.push(param(&format!("{member}.SSLCertificateId"), certificate));
    }
    params
}

/// The `LoadBalancerPort`s `DescribeLoadBalancers` reports for `name`, or `None` when this
/// region holds no load balancer of that name — which is the refusal a describe answers then.
async fn described_ports(router: &MultiServiceRouter, name: &str) -> Option<Vec<i32>> {
    let described: Wire = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    if described.status != 200 {
        assert_eq!(
            (described.status, described.error_code().as_str()),
            (REFUSAL_STATUS, LOAD_BALANCER_NOT_FOUND),
            "a describe of {name:?} must either report it or answer {LOAD_BALANCER_NOT_FOUND}, \
             got {} with {}",
            described.status,
            described.body
        );
        assert_eq!(
            error_message_bytes(&described),
            format!("There is no ACTIVE Load Balancer named '{name}'"),
            "the describe of {name:?} must state the sentence this service words that refusal \
             with, got {}",
            described.body
        );
        return None;
    }
    let document = parse(&described.body);
    let result = described.result(&document);
    let descriptions = members(result, "LoadBalancerDescriptions");
    let description = descriptions
        .first()
        .unwrap_or_else(|| panic!("no description of {name} in {}", described.body));
    Some(
        members(description, "ListenerDescriptions")
            .into_iter()
            .filter_map(|wrapper| kid(wrapper, "Listener"))
            .filter_map(|listener: &Element| kid_text(listener, "LoadBalancerPort"))
            .filter_map(|port| port.parse::<i32>().ok())
            .collect(),
    )
}

/// What a refusal of `answer` must carry: the status, the code and the fixed sentence.
fn assert_refused(case: &str, answer: &Wire) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (REFUSAL_STATUS, VALIDATION_ERROR),
        "case {case:?}: expected {REFUSAL_STATUS} {VALIDATION_ERROR}, got {} with {}",
        answer.status,
        answer.body
    );
    assert_eq!(
        error_message_bytes(answer),
        SECURE_LISTENER_SENTENCE,
        "case {case:?}: expected the sentence {SECURE_LISTENER_SENTENCE:?}, got {}",
        answer.body
    );
}

/// RULE: `CreateLoadBalancer` refuses a secure listener that names no certificate, and creates
/// nothing at all.
#[tokio::test]
async fn a_created_load_balancers_secure_listener_names_its_certificate() {
    let router = super::wire::emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("secure-create-{index}");
        let mut params = vec![
            param("LoadBalancerName", &name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ];
        params.extend(listener_params(row, 1));
        let created = call(&router, REGION, "CreateLoadBalancer", &params).await;
        if row.accepted {
            assert_eq!(
                created.status, 200,
                "case {:?}: expected 200, got {} with {}",
                row.case, created.status, created.body
            );
            assert_eq!(
                described_ports(&router, &name).await,
                Some(vec![row.load_balancer_port]),
                "case {:?}: the created load balancer must carry the listener it was created \
                 with",
                row.case
            );
            continue;
        }
        assert_refused(row.case, &created);
        // Nothing of a refused create is left behind: the name resolves to no load balancer
        // at all.
        assert_eq!(
            described_ports(&router, &name).await,
            None,
            "case {:?}: a refused create must leave no load balancer behind",
            row.case
        );
    }
}

/// RULE: `CreateLoadBalancerListeners` applies the same rule to a listener added to a load
/// balancer that already exists, and adds nothing when it refuses.
#[tokio::test]
async fn an_added_secure_listener_names_its_certificate() {
    let router = super::wire::emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("secure-add-{index}");
        let created = call(
            &router,
            REGION,
            "CreateLoadBalancer",
            &[
                param("LoadBalancerName", &name),
                param("AvailabilityZones.member.1", &format!("{REGION}a")),
                param("Listeners.member.1.Protocol", "HTTP"),
                param(
                    "Listeners.member.1.LoadBalancerPort",
                    &BASE_PORT.to_string(),
                ),
                param("Listeners.member.1.InstancePort", &BASE_PORT.to_string()),
            ],
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the load balancer the listener is added to must be created, got {}",
            row.case, created.body
        );

        let mut params = vec![param("LoadBalancerName", &name)];
        params.extend(listener_params(row, 1));
        let added = call(&router, REGION, "CreateLoadBalancerListeners", &params).await;
        let expected = match row.accepted {
            true => vec![BASE_PORT, row.load_balancer_port],
            false => vec![BASE_PORT],
        };
        if row.accepted {
            assert_eq!(
                added.status, 200,
                "case {:?}: expected 200, got {} with {}",
                row.case, added.status, added.body
            );
        } else {
            assert_refused(row.case, &added);
        }
        let mut held = described_ports(&router, &name)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the load balancer must still exist", row.case));
        held.sort_unstable();
        let mut expected = expected;
        expected.sort_unstable();
        assert_eq!(
            held, expected,
            "case {:?}: expected the listeners {expected:?}, got {held:?}",
            row.case
        );
    }
}
