// SPDX-License-Identifier: CC0-1.0

//! A Route 53 ALIAS record set pointed at a CLASSIC load balancer, and the addresses the zone
//! answers it with.
//!
//! The rule under test: **an `A`-type alias record set whose `AliasTarget` names what a Classic
//! load balancer published as its `DNSName`, under that load balancer's own
//! `CanonicalHostedZoneNameID`, is answered with that load balancer's own NODE addresses — the
//! addresses of the service-managed elastic network interfaces EC2 reports for it, in the family
//! its `Scheme` gives them — and never with an address of the emulator serving the alias. With
//! `EvaluateTargetHealth` false it answers them whatever condition the load balancer is in; with
//! it true the alias inherits that condition, so a load balancer behind which nothing is in
//! service is withheld.**
//!
//! `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer" and
//! `AliasTarget$DNSName` is "the DNS domain name for another resource with which you want to
//! route traffic to … the DNS name that is associated with the load balancer", while
//! `RecordDataEntry` documents the answer for an alias to an Amazon Web Services resource as "an
//! IP address or a domain name for the … resource". `CreateLoadBalancer$Scheme` says which
//! addresses those are — "an Internet-facing load balancer with a DNS name that resolves to
//! public IP addresses" against one "with a DNS name that resolves to private IP addresses" — and
//! `AliasTarget$EvaluateTargetHealth` is what makes the health of the referenced resource the
//! alias's own ("when `EvaluateTargetHealth` is `true`, an alias resource record set inherits the
//! health of the referenced Amazon Web Services resource, such as an ELB load balancer").
//!
//! Three crates have to agree for the rule to hold — EC2 owns the network and reports the node
//! interfaces, Elastic Load Balancing publishes the name and holds the load balancer's condition,
//! Route 53 answers the alias — so the suite lives here rather than in any one of them.
//!
//! The rows differ along what the rule generalises over: the `Scheme` (`internal`, whose nodes
//! carry private addresses, and `internet-facing`, whose nodes carry a public address) and how
//! many subnets the load balancer is attached to, which is how many nodes it has. Every expected
//! value is read from what EC2 reports for the load balancer rather than written out here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

// The XML element readers and the form encoder this test crate writes ONCE
// (`tests/all/query_wire.rs`).
use crate::query_wire::{element, elements, form_encode, opt_element, xml_escape};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The API versions the ec2Query and awsQuery requests carry. The Classic surface shares its
/// endpoint with the Application/Network one, which routes on this field.
const EC2_API_VERSION: &str = "2016-11-15";
const ELB_CLASSIC_VERSION: &str = "2012-06-01";

/// The network this suite runs its load balancers in.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDRS: [(&str, &str); 2] = [
    ("10.91.1.0/24", "us-east-1a"),
    ("10.91.2.0/24", "us-east-1b"),
];

/// The zone the alias record sets of this suite are written in.
const ZONE: &str = "classic-alias.example.com";

/// How long a step waits for the change batch's own propagation, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang, and a
/// loaded machine is slower without the rule being any different.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The `ChangeInfo$Status` a change batch reaches once every Route 53 name server has it.
const INSYNC: &str = "INSYNC";

/// The response code a simulated query for a name the zone answers carries.
const NOERROR: &str = "NOERROR";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One member of a form body.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One form-encoded (query-protocol) call of `service`, as its status and its XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One EC2 action that must succeed.
async fn ec2(router: &MultiServiceRouter, action: &str, members: &[(String, String)]) -> String {
    let (status, body) = query(router, "ec2", EC2_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must answer 200, got {status} with body {body}"
    );
    body
}

/// One Classic Elastic Load Balancing action that must succeed.
async fn elb(router: &MultiServiceRouter, action: &str, members: &[(String, String)]) -> String {
    let (status, body) = query(
        router,
        "elasticloadbalancing",
        ELB_CLASSIC_VERSION,
        action,
        members,
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: Elastic Load Balancing {action} must answer 200, got {status} with body {body}"
    );
    body
}

/// One Route 53 call over its restXml wire, as its status and its XML body.
async fn route53(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("route53.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", authorization("route53"))
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The network the load balancers run in: a VPC and one subnet per Availability Zone.
async fn seed_network(router: &MultiServiceRouter) -> Vec<String> {
    let vpc = element(
        &ec2(router, "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNET_CIDRS {
        subnets.push(element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    p("VpcId", &vpc),
                    p("CidrBlock", cidr),
                    p("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    subnets
}

/// Create the hosted zone `zone` and answer its bare id.
async fn hosted_zone(router: &MultiServiceRouter, zone: &str, reference: &str) -> String {
    let (status, created) = route53(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &format!(
            "<CreateHostedZoneRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Name>{zone}</Name>\
             <CallerReference>{reference}</CallerReference></CreateHostedZoneRequest>"
        ),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected 201 from CreateHostedZone, got {status} with {created}"
    );
    element(&created, "Id")
        .trim_start_matches("/hostedzone/")
        .to_string()
}

/// The ADDRESSES EC2 reports for the node interfaces of the load balancer `name` — the records
/// `DescribeNetworkInterfaces` answers with, selected by the description Elastic Load Balancing
/// gives an interface it created for one of its load balancers — in the family `public` selects.
async fn node_addresses(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    public: bool,
) -> Vec<String> {
    let reported = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[
            p("Filter.1.Name", "description"),
            p("Filter.1.Value.1", &format!("ELB {name}")),
        ],
    )
    .await;
    let tag = match public {
        true => "publicIp",
        false => "privateIpAddress",
    };
    let mut addresses: Vec<String> = Vec::new();
    for address in elements(&reported, tag) {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    assert!(
        !addresses.is_empty(),
        "case {case:?}: expected EC2 to report node interfaces for {name}, got {reported}"
    );
    addresses.sort();
    addresses
}

/// `UPSERT` the `A` alias record set that points `name` at `target` under `target_zone_id`,
/// evaluating the target's health when `evaluate` says so, and wait for the change to be applied
/// everywhere.
async fn upsert_alias(
    router: &MultiServiceRouter,
    case: &str,
    zone_id: &str,
    name: &str,
    target: &str,
    target_zone_id: &str,
    evaluate: bool,
) {
    let (status, changed) = route53(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &format!(
            "<ChangeResourceRecordSetsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><ChangeBatch><Changes>\
             <Change><Action>UPSERT</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
             <AliasTarget><HostedZoneId>{}</HostedZoneId><DNSName>{}</DNSName>\
             <EvaluateTargetHealth>{evaluate}</EvaluateTargetHealth></AliasTarget>\
             </ResourceRecordSet></Change></Changes></ChangeBatch>\
             </ChangeResourceRecordSetsRequest>",
            xml_escape(name),
            xml_escape(target_zone_id),
            xml_escape(target)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ChangeResourceRecordSets, got {status} with {changed}"
    );
    let change_id = element(&changed, "Id")
        .trim_start_matches("/change/")
        .to_string();
    let mut reported = element(&changed, "Status");
    let deadline = Instant::now() + BUDGET;
    while reported != INSYNC {
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change to reach {INSYNC}, got {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
        let (status, read) =
            route53(router, "GET", &format!("/2013-04-01/change/{change_id}"), "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetChange, got {status} with {read}"
        );
        reported = element(&read, "Status");
    }
}

/// What the zone answers for `name`: the response code and the record data of an `A` query, as
/// one of its own name servers reads it.
async fn answered(
    router: &MultiServiceRouter,
    case: &str,
    zone_id: &str,
    name: &str,
) -> (String, Vec<String>) {
    let (status, answer) = route53(
        router,
        "GET",
        &format!(
            "/2013-04-01/testdnsanswer?hostedzoneid={zone_id}&recordname={}&recordtype=A",
            form_encode(name)
        ),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from TestDNSAnswer, got {status} with {answer}"
    );
    let mut data = elements(&answer, "RecordDataEntry");
    data.sort();
    (
        opt_element(&answer, "ResponseCode").unwrap_or_default(),
        data,
    )
}

/// One row: the load balancer to create, its `Scheme`, how many of the estate's subnets it is
/// attached to, and whether its nodes carry PUBLIC addresses — which is what its scheme decides.
struct Row {
    case: &'static str,
    name: &'static str,
    label: &'static str,
    scheme: &'static str,
    subnets: usize,
    public_addresses: bool,
}

/// The rows, spanning the scheme and the number of nodes.
const ROWS: &[Row] = &[
    Row {
        case: "an internal load balancer across two subnets",
        name: "classic-alias-internal",
        label: "internal-two",
        scheme: "internal",
        subnets: 2,
        public_addresses: false,
    },
    Row {
        case: "an internal load balancer in one subnet",
        name: "classic-alias-internal-one",
        label: "internal-one",
        scheme: "internal",
        subnets: 1,
        public_addresses: false,
    },
    Row {
        case: "an internet-facing load balancer across two subnets",
        name: "classic-alias-facing",
        label: "facing-two",
        scheme: "internet-facing",
        subnets: 2,
        public_addresses: true,
    },
];

#[tokio::test]
async fn an_alias_to_a_classic_load_balancer_answers_its_node_addresses() {
    let router = emulator();
    let subnets = seed_network(&router).await;
    let zone_id = hosted_zone(&router, ZONE, "classic-alias-nodes").await;

    for row in ROWS {
        let case = row.case;
        let mut create = vec![
            p("LoadBalancerName", row.name),
            p("Scheme", row.scheme),
            p("Listeners.member.1.Protocol", "TCP"),
            p("Listeners.member.1.LoadBalancerPort", "80"),
            p("Listeners.member.1.InstanceProtocol", "TCP"),
            p("Listeners.member.1.InstancePort", "22"),
        ];
        for (slot, subnet) in subnets.iter().take(row.subnets).enumerate() {
            create.push(p(&format!("Subnets.member.{}", slot + 1), subnet));
        }
        elb(&router, "CreateLoadBalancer", &create).await;

        // What the load balancer PUBLISHED, read back the way a client reads it: the value an
        // alias target carries and the zone id it has to be declared under.
        let described = elb(
            &router,
            "DescribeLoadBalancers",
            &[p("LoadBalancerNames.member.1", row.name)],
        )
        .await;
        let published = element(&described, "DNSName");
        let canonical_zone = element(&described, "CanonicalHostedZoneNameID");

        // And what the load balancer's own NODES are, as EC2 reports them for it: the addresses
        // the alias has to be answered with, read from the other service rather than written out.
        let nodes = node_addresses(&router, case, row.name, row.public_addresses).await;
        assert_eq!(
            nodes.len(),
            row.subnets,
            "case {case:?}: expected one node interface per attached subnet, got {nodes:?}"
        );

        // The alias that evaluates NOTHING: it answers the load balancer's node addresses
        // whatever condition the load balancer is in — and nothing is registered behind it.
        let ignored = format!("ignored-{}.{ZONE}", row.label);
        upsert_alias(
            &router,
            case,
            &zone_id,
            &ignored,
            &published,
            &canonical_zone,
            false,
        )
        .await;
        let (code, data) = answered(&router, case, &zone_id, &ignored).await;
        assert_eq!(
            code, NOERROR,
            "case {case:?}: expected the zone to answer {ignored}, got {code} with {data:?}"
        );
        assert_eq!(
            data, nodes,
            "case {case:?}: expected the alias to answer the load balancer's node addresses \
             {nodes:?}, got {data:?}"
        );
        for address in &data {
            assert!(
                !address.starts_with("127."),
                "case {case:?}: expected a node address of the load balancer, got the loopback \
                 address {address}"
            );
        }

        // The other half of the rule, which is what tells the alias above from one that reads the
        // target's condition: an alias that EVALUATES the target's health inherits it, and no
        // instance is registered with this load balancer, so it is withheld.
        let evaluated = format!("evaluated-{}.{ZONE}", row.label);
        upsert_alias(
            &router,
            case,
            &zone_id,
            &evaluated,
            &published,
            &canonical_zone,
            true,
        )
        .await;
        let (code, withheld) = answered(&router, case, &zone_id, &evaluated).await;
        assert_eq!(
            code, NOERROR,
            "case {case:?}: expected the zone to answer for {evaluated}, got {code} with \
             {withheld:?}"
        );
        assert!(
            withheld.is_empty(),
            "case {case:?}: expected an alias inheriting the health of a load balancer with \
             nothing in service to be withheld, got {withheld:?}"
        );
    }
}
