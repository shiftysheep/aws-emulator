// SPDX-License-Identifier: CC0-1.0

//! The AWS-owned PUBLIC-ADDRESS host this emulator answers beside the EC2 API —
//! `checkip.amazonaws.com`, the address a client reads its own address off before it authorises
//! that address as a `/32` ingress source — driven through the same `MultiServiceRouter` the
//! emulator serves with.
//!
//! The rules under test:
//!
//! 1. A `GET /` on that host answers HTTP 200 and a body that is exactly one canonical IPv4
//!    dotted quad followed by a single newline, under a plain-text media type. A `HEAD` of the
//!    same address answers the same response without its body. A client that resolves no such
//!    name reaches the same read at the root of this emulator's own endpoint, and a client
//!    behind a front end at the host that hop states for it.
//! 2. The address is READ, not invented: a request a front end relayed is answered with the
//!    address that hop stated the client dialled it from, and a request that reached this
//!    process directly with the address of the interface the emulator answers on. A stated
//!    value that is not an address is not read.
//! 3. Reading the address is a READ: two reads answer the same, and nothing else about the
//!    account changes.
//! 4. The address the host answers is usable as the `/32` ingress source the documented
//!    procedure builds: authorising it succeeds, the group reads that rule back, and the same
//!    rule a second time is refused as the duplicate it is.
//! 5. The claim is drawn as narrowly as the host publishes: no other host answers an address,
//!    and neither does another path, a write method, or a request that names a service out of
//!    band.
//!
//! Each table row is a distinct input along what the rules generalise over — the spelling of the
//! host (its case, and whether it carries a port), the method, the form of the address a front
//! end states, and which request is NOT an address read — so no row is the specification.

use std::net::Ipv4Addr;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code};
use super::wire::{Param, param};

/// The host AWS publishes the caller's own address at, read from the service rather than
/// written here so the suite and the handler cannot name two hosts.
const HOST: &str = ec2::service::public_address_host::PUBLIC_ADDRESS_HOST;

/// The header a front end states the address of the client that reached it in.
const FORWARDED_FOR: &str = ec2::service::public_address_host::FORWARDED_FOR_HEADER;

/// The Region the security-group calls of rule 4 are signed for.
const REGION: &str = "us-east-1";

/// One request to a host this emulator answers on, as its status, its `content-type` and its
/// body. `forwarded_for` is the hop header a relayed request carries, if any.
async fn fetch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    forwarded_for: Option<&str>,
) -> (u16, Option<String>, String) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    if let Some(stated) = forwarded_for {
        builder = builder.header(FORWARDED_FOR, stated);
    }
    let request = builder
        .body(bytes::Bytes::new())
        .expect("a well-formed address read");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (
        status,
        content_type,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The address a body carries, asserted to be exactly one canonical IPv4 dotted quad followed
/// by one newline and nothing else.
fn address_of(case: &str, body: &str) -> Ipv4Addr {
    let stripped = body
        .strip_suffix('\n')
        .unwrap_or_else(|| panic!("case {case:?}: the body ends with one newline, got {body:?}"));
    assert!(
        !stripped.contains('\n'),
        "case {case:?}: the body carries exactly one line, got {body:?}"
    );
    let parsed: Ipv4Addr = stripped
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: {stripped:?} is not an IPv4 address"));
    assert_eq!(
        parsed.to_string(),
        stripped,
        "case {case:?}: the address is written in its canonical form"
    );
    parsed
}

/// RULE 1, the other way a client reaches the host: a front end that terminated the client's
/// connection states the host it dialled, and the read is answered on that statement — it is the
/// only one of the host that survives the hop.
#[tokio::test]
async fn the_host_a_front_end_states_is_the_address_read_too() {
    let (router, _engine) = super::ec2_query::emulator();

    let request = http::Request::builder()
        .method("GET")
        .uri("https://front-end.example.test/")
        .header("host", "front-end.example.test")
        .header(
            service_common::data_plane_addressing::FORWARDED_HOST_HEADER,
            HOST,
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed relayed address read");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "a relayed read of the address host is answered, got {}",
        response.status()
    );
    address_of(
        "the host a front end stated",
        &String::from_utf8_lossy(response.body()),
    );
}

/// RULE 1: the host answers one address and a newline, however the host was spelled, and a
/// `HEAD` answers the same response without its body.
#[tokio::test]
async fn the_public_address_host_answers_one_address_and_a_newline() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, host) in [
        ("the host itself", HOST.to_string()),
        ("the host with the https port", format!("{HOST}:443")),
        ("the host in mixed case", HOST.to_ascii_uppercase()),
        // A client configured with this emulator's one endpoint resolves no such name and
        // reaches that endpoint's root, which is the whole of the read it can address.
        ("this emulator's own address", "127.0.0.1:9297".to_string()),
        ("this emulator's own address by name", "localhost".to_string()),
    ] {
        let (status, content_type, body) = fetch(&router, "GET", &host, "/", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the address host, got {status} with body \
             {body:?}"
        );
        assert_eq!(
            content_type.as_deref(),
            Some("text/plain"),
            "case {case:?}: expected a plain-text body, got {content_type:?}"
        );
        let address = address_of(case, &body);

        let (head_status, _, head_body) = fetch(&router, "HEAD", &host, "/", None).await;
        assert_eq!(
            head_status, 200,
            "case {case:?}: expected HTTP 200 from a HEAD of the address, got {head_status}"
        );
        assert!(
            head_body.is_empty(),
            "case {case:?}: a HEAD carries no body, got {head_body:?}"
        );
        assert!(
            !address.is_unspecified(),
            "case {case:?}: the address answered names an interface, got {address}"
        );
    }
}

/// RULE 2: the address is the one the front-end hop STATED the client dialled it from, and a
/// stated value that is not an address is not read — the request falls back to the address of
/// the interface this emulator answers on.
///
/// The rows differ along the form of the stated value: one address, a list whose first element
/// is the client's, a value padded with the spaces a hop writes after its separator, a value
/// that is not an address at all, an IPv6 address (which this host does not report), and a
/// value far longer than any address.
#[tokio::test]
async fn a_relayed_request_reports_the_address_the_front_end_stated() {
    let (router, _engine) = super::ec2_query::emulator();

    let (_, _, direct) = fetch(&router, "GET", HOST, "/", None).await;
    let unrelayed = address_of("no hop at all", &direct);

    let long_value = "9".repeat(300);
    for (case, stated, expected) in [
        ("one address", "203.0.113.7".to_string(), Some("203.0.113.7")),
        (
            "a list whose first element is the client's",
            "198.51.100.23, 70.1.2.3, 10.0.0.9".to_string(),
            Some("198.51.100.23"),
        ),
        (
            "a padded element",
            "  192.0.2.44 , 10.0.0.9".to_string(),
            Some("192.0.2.44"),
        ),
        ("a value that is no address", "not-an-address".to_string(), None),
        ("an IPv6 address", "2001:db8::1".to_string(), None),
        ("a value 300 characters long", long_value, None),
    ] {
        let (status, _, body) = fetch(&router, "GET", HOST, "/", Some(&stated)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let address = address_of(case, &body);
        let expected: Ipv4Addr = expected.map_or(unrelayed, |wanted| {
            wanted.parse().expect("the row states an address")
        });
        assert_eq!(
            address, expected,
            "case {case:?}: expected the address {expected}, got {address}"
        );
    }
}

/// RULE 3: reading the address is a READ — two reads answer the same body, and the account's
/// security groups are untouched by it.
#[tokio::test]
async fn reading_the_address_changes_nothing_a_later_caller_sees() {
    let (router, _engine) = super::ec2_query::emulator();

    let before = group_ids(&router).await;
    let (_, _, first) = fetch(&router, "GET", HOST, "/", None).await;
    let (_, _, second) = fetch(&router, "GET", HOST, "/", None).await;
    assert_eq!(
        first, second,
        "two reads of the address answer the same body, got {first:?} then {second:?}"
    );
    assert_eq!(
        group_ids(&router).await,
        before,
        "reading the address leaves the account's security groups as they were"
    );
}

/// The ids of every security group of the account, in order.
async fn group_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = super::ec2_query::call(router, REGION, "DescribeSecurityGroups", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeSecurityGroups answers the account's groups, got {status} with body {body}"
    );
    let mut ids = super::ec2_query::elements(&body, "groupId");
    ids.sort();
    ids
}

/// RULE 4: the address the host answers is the `/32` ingress source the documented procedure
/// builds — authorising it succeeds, the group reads that rule back with that very block, and
/// the same rule a second time is refused as the duplicate it is.
#[tokio::test]
async fn the_address_authorises_as_a_32_ingress_source_and_a_repeat_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    let (_, _, body) = fetch(&router, "GET", HOST, "/", Some("203.0.113.7")).await;
    let address = address_of("the address a /32 is built from", &body);
    let block = format!("{address}/32");

    let created = super::ec2_query::call(
        &router,
        REGION,
        "CreateSecurityGroup",
        &[
            param("GroupName", "the-group-the-address-is-authorised-on"),
            param("GroupDescription", "authorises the address of this caller"),
        ],
    )
    .await;
    assert_eq!(
        created.0, 200,
        "CreateSecurityGroup answers the new group, got {} with body {}",
        created.0, created.1
    );
    let group_id = element(&created.1, "groupId").expect("the create answers a groupId");

    let rule: Vec<Param> = vec![
        param("GroupId", &group_id),
        param("IpPermissions.1.IpProtocol", "tcp"),
        param("IpPermissions.1.FromPort", "22"),
        param("IpPermissions.1.ToPort", "22"),
        param("IpPermissions.1.IpRanges.1.CidrIp", &block),
    ];
    let (status, authorized) =
        super::ec2_query::call(&router, REGION, "AuthorizeSecurityGroupIngress", &rule).await;
    assert_eq!(
        status, 200,
        "the address authorises as a /32 source, got {status} with body {authorized}"
    );

    // The group reads that rule back, with the very block the address host answered.
    let (read_status, read_back) = super::ec2_query::call(
        &router,
        REGION,
        "DescribeSecurityGroupRules",
        &[
            param("Filter.1.Name", "group-id"),
            param("Filter.1.Value.1", &group_id),
        ],
    )
    .await;
    assert_eq!(
        read_status, 200,
        "DescribeSecurityGroupRules answers the group's rules, got {read_status} / {read_back}"
    );
    assert!(
        super::ec2_query::elements(&read_back, "cidrIpv4").contains(&block),
        "the stored rule carries the block {block:?}, got {read_back}"
    );

    // And the same rule a second time is the duplicate it is.
    let (repeat_status, repeated) =
        super::ec2_query::call(&router, REGION, "AuthorizeSecurityGroupIngress", &rule).await;
    assert_eq!(
        repeat_status, 400,
        "a repeat of the same rule is refused, got {repeat_status} with body {repeated}"
    );
    assert_eq!(
        error_code(&repeated),
        ec2::state::INVALID_PERMISSION_DUPLICATE,
        "a repeat is refused as a duplicate, got {repeated}"
    );
}

/// RULE 5: nothing but that read answers an address — another AWS endpoint host (this
/// service's own regional endpoint included), another path, a write method, and a request that
/// names a service OUT OF BAND are each answered by the front door instead.
#[tokio::test]
async fn nothing_else_answers_an_address() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, method, host, path) in [
        (
            "the service's own regional endpoint",
            "GET",
            format!("ec2.{REGION}.amazonaws.com"),
            "/".to_string(),
        ),
        (
            "another AWS-owned host",
            "GET",
            "ip-ranges.amazonaws.com".to_string(),
            "/".to_string(),
        ),
        (
            "another path on the address host",
            "GET",
            HOST.to_string(),
            "/latest/meta-data".to_string(),
        ),
        (
            "another path on this emulator's own address",
            "GET",
            "127.0.0.1:9297".to_string(),
            "/latest/meta-data".to_string(),
        ),
        (
            "a write method on the address host",
            "POST",
            HOST.to_string(),
            "/".to_string(),
        ),
        (
            "a write method on this emulator's own address",
            "POST",
            "127.0.0.1:9297".to_string(),
            "/".to_string(),
        ),
    ] {
        let (status, _, body) = fetch(&router, method, &host, &path, None).await;
        assert!(
            status != 200
                || body
                    .strip_suffix('\n')
                    .is_none_or(|line| line.parse::<Ipv4Addr>().is_err()),
            "case {case:?}: expected no address body, got {status} with {body:?}"
        );
    }

    // A root read that NAMES A SERVICE out of band is that service's request, whatever address
    // it was sent to: a SigV4 credential scope and an `X-Amz-Target` each name one.
    for (case, header, value) in [
        (
            "a SigV4 credential scope",
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/ec2/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef",
        ),
        ("an X-Amz-Target", "x-amz-target", "AmazonEC2.DescribeVpcs"),
    ] {
        let request = http::Request::builder()
            .method("GET")
            .uri("https://127.0.0.1:9297/")
            .header("host", "127.0.0.1:9297")
            .header(header, value)
            .body(bytes::Bytes::new())
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        assert!(
            status != 200
                || body
                    .strip_suffix('\n')
                    .is_none_or(|line| line.parse::<Ipv4Addr>().is_err()),
            "case {case:?}: expected no address body, got {status} with {body:?}"
        );
    }
}

/// RULE 5, the address this read may NOT be made at: one this emulator PUBLISHED for another
/// service's resource data plane. Such an address is on this very machine, so every other
/// reading admits it, and nobody can read a service off a `host:port` — so the register the
/// publishing service recorded it in is what says whose request it is, and a read of that
/// address is left to the plane answering there. An address this service published itself, and
/// one nothing published, are address reads as before.
///
/// The rows span what the reading generalises over: the service that published the address,
/// the address forms a core listener is published at (an IPv4 literal, a bracketed IPv6 one, a
/// loopback name), the case a client writes one in, the two read methods, another port of a
/// published host, and an address withdrawn when its plane closed.
#[tokio::test]
async fn an_address_another_service_published_is_not_an_address_read() {
    let (router, engine) = super::ec2_query::emulator();
    let planes = service_common::published_data_planes::PublishedPlanes::of(&*engine)
        .expect("the engine vends the published-plane records");
    // An HTTP api's own invoke endpoint, a database's own listener and a function URL: three
    // planes of three other services, each published at the address its listener landed on.
    planes.publish("127.0.0.1:38101", "apigateway");
    planes.publish("[::1]:38102", "rds");
    planes.publish("plane.localhost:38103", "lambda");
    // And one of this service's own, which is not another service's.
    planes.publish("127.0.0.1:38104", "ec2");

    // (case, the authority the read is made at, the method, whether it is an address read)
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "an api's own published invoke endpoint",
            "127.0.0.1:38101",
            "GET",
            false,
        ),
        (
            "the same address, read with HEAD",
            "127.0.0.1:38101",
            "HEAD",
            false,
        ),
        (
            "a bracketed IPv6 plane of another service",
            "[::1]:38102",
            "GET",
            false,
        ),
        (
            "a published plane named in another case",
            "PLANE.LOCALHOST:38103",
            "GET",
            false,
        ),
        (
            "an address this service published itself",
            "127.0.0.1:38104",
            "GET",
            true,
        ),
        (
            "another port of a published host",
            "127.0.0.1:38105",
            "GET",
            true,
        ),
        (
            "an address nothing published",
            "127.0.0.1:9297",
            "GET",
            true,
        ),
    ];
    for (case, authority, method, is_address_read) in rows {
        let (status, _, body) = fetch(&router, method, authority, "/", None).await;
        // A `HEAD` carries no body, so what says the read was answered there is the status
        // alone; a `GET` answers the address itself.
        let answered_an_address = status == 200
            && (*method == "HEAD"
                || body
                    .strip_suffix('\n')
                    .is_some_and(|line| line.parse::<Ipv4Addr>().is_ok()));
        assert_eq!(
            answered_an_address, *is_address_read,
            "case {case:?}: expected the address read to be answered: {is_address_read}, got \
             {status} with {body:?}"
        );
    }

    // Withdrawn with its listener, the address is an address read again: the register says
    // nothing about an address whose plane has closed.
    planes.withdraw("127.0.0.1:38101");
    let (status, _, body) = fetch(&router, "GET", "127.0.0.1:38101", "/", None).await;
    assert_eq!(
        status, 200,
        "case \"an address whose published plane closed\": expected the address read, got \
         {status} with {body:?}"
    );
    address_of("an address whose published plane closed", &body);
}
