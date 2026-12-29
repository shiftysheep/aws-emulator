// SPDX-License-Identifier: CC0-1.0

//! Whether the SERVER CERTIFICATE a Classic listener names is one the account holds.
//!
//! RULE: **`SSLCertificateId` is the ARN of an SSL certificate, and such a certificate lives
//! either in Certificate Manager or as a server certificate uploaded to Identity and Access
//! Management ("does not refer to a valid SSL certificate in AWS Identity and Access
//! Management (IAM) or AWS Certificate Manager (ACM)",
//! `CertificateNotFoundException`'s own documentation) — so a listener can present only one
//! the owning service HOLDS: an ARN naming a server certificate that service holds nothing
//! under is refused HTTP 400 `CertificateNotFound` with "Server Certificate not found for the
//! key: " and the value the request carried, and nothing of the request is stored. The owning
//! service is what answers: where it says nothing at all, nothing is refused.**
//!
//! The service that holds the account's server certificates is mounted BESIDE this one on one
//! engine, the arrangement this crate's suites already use for the other facts another service
//! owns, and the rows span what the rule generalises over: the operation that names the
//! certificate (the create of the load balancer and the create of a listener on one that
//! exists), the TLS-terminating protocol, the form of the ARN (a bare name and one behind a
//! path, which is how that service writes a certificate it holds under a path), and whether
//! the owning service is there to answer at all.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, error_message_bytes, members, param, parse, Wire};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The modelled refusal a certificate the account holds none of earns — the `awsQueryError`
/// code of `CertificateNotFoundException` — and the status it is answered with.
const CERTIFICATE_NOT_FOUND: &str = "CertificateNotFound";
const REFUSAL_STATUS: u16 = 400;

/// This service alone, or this service with the one that HOLDS the account's server
/// certificates beside it on ONE shared engine.
///
/// The second arrangement is what the production router mounts, and the first is the position
/// an emulator with no such service in it is in: the certificate's owner is then not there to
/// answer, and a refusal grounded in its answer cannot be made.
fn emulator(with_owner: bool) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false).register_service(
        service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    if with_owner {
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
    }
    router
}

/// The ARN a server certificate of this account is named by: that service writes the resource
/// as `server-certificate/<path><name>`, where the path is optional.
fn server_certificate_arn(path: &str, name: &str) -> String {
    format!(
        "arn:aws:iam::{}:server-certificate{path}/{name}",
        emulator_server::emulator_account_id()
    )
}

/// One row: the protocol of the secure listener, and the certificate it names.
struct Row {
    case: &'static str,
    protocol: &'static str,
    instance_protocol: &'static str,
    certificate: String,
}

/// The rows, spanning the TLS-terminating protocol and the form of the ARN.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an HTTPS listener naming a server certificate nothing uploaded",
            protocol: "HTTPS",
            instance_protocol: "HTTP",
            certificate: server_certificate_arn("", "never-uploaded"),
        },
        Row {
            case: "an SSL listener naming a server certificate nothing uploaded",
            protocol: "SSL",
            instance_protocol: "TCP",
            certificate: server_certificate_arn("", "absent-tls"),
        },
        Row {
            case: "an HTTPS listener naming one under a path nothing uploaded",
            protocol: "HTTPS",
            instance_protocol: "HTTP",
            certificate: server_certificate_arn("/cloudfront/live", "never-uploaded"),
        },
    ]
}

/// The `Listeners.member.1` fields of one row's listener, on `port`.
fn listener_params(row: &Row, port: i32) -> Vec<(String, String)> {
    vec![
        param("Listeners.member.1.Protocol", row.protocol),
        param("Listeners.member.1.LoadBalancerPort", &port.to_string()),
        param("Listeners.member.1.InstanceProtocol", row.instance_protocol),
        param("Listeners.member.1.InstancePort", "8080"),
        param("Listeners.member.1.SSLCertificateId", &row.certificate),
    ]
}

/// Create a load balancer named `name` carrying one plain HTTP listener, which is what a
/// listener-adding row adds to.
async fn create_plain(router: &MultiServiceRouter, name: &str) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "80"),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the load balancer {name} must be created, got {}",
        created.body
    );
}

/// The `LoadBalancerPort`s `DescribeLoadBalancers` reports for `name`, or `None` when this
/// Region holds no load balancer of that name.
async fn described_ports(router: &MultiServiceRouter, name: &str) -> Option<Vec<i32>> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    if described.status != 200 {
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
            .filter_map(|wrapper| super::wire::kid(wrapper, "Listener"))
            .filter_map(|listener| super::wire::kid_text(listener, "LoadBalancerPort"))
            .filter_map(|port| port.parse::<i32>().ok())
            .collect(),
    )
}

/// What the refusal of `answer` must carry: the status, the modelled code and the sentence
/// this service words it with over the value the request carried.
fn assert_not_found(case: &str, answer: &Wire, certificate: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (REFUSAL_STATUS, CERTIFICATE_NOT_FOUND),
        "case {case:?}: expected {REFUSAL_STATUS} {CERTIFICATE_NOT_FOUND}, got {} with {}",
        answer.status,
        answer.body
    );
    assert_eq!(
        error_message_bytes(answer),
        format!("Server Certificate not found for the key: {certificate}"),
        "case {case:?}: the refusal must name the value the request carried, got {}",
        answer.body
    );
}

/// RULE: a secure listener naming a server certificate the owning service holds nothing under
/// is refused wherever a listener is created, and nothing of the request is stored.
#[tokio::test]
async fn a_listener_presents_only_a_server_certificate_the_account_holds() {
    let router = emulator(true);
    for (index, row) in rows().iter().enumerate() {
        // (a) the create of the load balancer itself: nothing of it may be left behind.
        let created_name = format!("iam-cert-create-{index}");
        let mut params = vec![
            param("LoadBalancerName", &created_name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ];
        params.extend(listener_params(row, 443));
        let created = call(&router, REGION, "CreateLoadBalancer", &params).await;
        assert_not_found(row.case, &created, &row.certificate);
        assert_eq!(
            described_ports(&router, &created_name).await,
            None,
            "case {:?}: a refused create must leave no load balancer behind",
            row.case
        );

        // (b) the create of a listener on a load balancer that exists: its listeners stay as
        // they were.
        let added_name = format!("iam-cert-add-{index}");
        create_plain(&router, &added_name).await;
        let mut params = vec![param("LoadBalancerName", &added_name)];
        params.extend(listener_params(row, 443));
        let added = call(&router, REGION, "CreateLoadBalancerListeners", &params).await;
        assert_not_found(row.case, &added, &row.certificate);
        assert_eq!(
            described_ports(&router, &added_name).await,
            Some(vec![80]),
            "case {:?}: a refused listener create must add no listener",
            row.case
        );
    }
}

/// RULE: with no service there to answer whether the account holds the certificate, nothing is
/// established and so nothing is refused — the same requests are served.
#[tokio::test]
async fn nothing_is_refused_where_the_certificates_owner_cannot_be_asked() {
    let router = emulator(false);
    for (index, row) in rows().iter().enumerate() {
        let name = format!("iam-cert-silent-{index}");
        let mut params = vec![
            param("LoadBalancerName", &name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ];
        params.extend(listener_params(row, 443));
        let created = call(&router, REGION, "CreateLoadBalancer", &params).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 with no owning service to ask, got {} with {}",
            row.case, created.status, created.body
        );
        assert_eq!(
            described_ports(&router, &name).await,
            Some(vec![443]),
            "case {:?}: the created load balancer must carry its secure listener",
            row.case
        );
    }
}
