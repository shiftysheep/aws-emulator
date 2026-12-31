// SPDX-License-Identifier: CC0-1.0

//! What a client does with the value a Classic load balancer publishes as its `DNSName`: it
//! USES IT AS IT STANDS — resolves it, carries it verbatim as the request's `Host` and
//! concatenates it into a URL — so the value has to BE a name that client can use.
//!
//! RULE: `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", reported
//! again on every `LoadBalancerDescription`; what it carries is the ONE address the client that
//! was handed it can reach the load balancer at — for every load balancer this emulator opens a
//! socket for, that socket's own `host:port` — and the NAME Elastic Load Balancing's own form
//! gives the load balancer is kept BESIDE it. That name is what `CanonicalHostedZoneName`
//! reports for a load balancer whose scheme gives it an alias target, and it is the value that
//! ENCODES the load balancer's scheme. `Scheme` is documented as the choice between "an
//! Internet-facing
//! load balancer with a DNS name that resolves to public IP addresses" and one "with a DNS name
//! that resolves to private IP addresses", and the fixed `internal-` text ahead of the load
//! balancer's own name is what a reader of that name reads the choice off: an `internal` load
//! balancer's name carries it and an internet-facing one's does not. The variable parts are the
//! load balancer's own name, the id generated for it and the region.
//!
//! This suite asserts the rule the way a client experiences it: the published value is used
//! verbatim — nothing is parsed out of it and nothing is appended to it — as the authority of a
//! URL and as the `Host` of an unsigned request, both at this emulator's own endpoint and on a
//! connection opened to the load balancer's own socket, and the load balancer that published it
//! answers.
//!
//! The rows span what the rule generalises over: the `Scheme` (absent, `internet-facing`,
//! `internal`, and an `internet-facing` load balancer whose own NAME begins with the
//! `internal-` text, so the prefix is shown to come from the scheme rather than from the name),
//! the region (including one no published endpoint table covers), the load balancer's own name
//! (short, hyphenated, mixed case and the longest a create accepts), and the listener the
//! connection reaches (an HTTP listener on the default port, one on another port, and a TCP
//! listener) — none of which changes the KIND of value published.
//!
//! What a request that reaches a load balancer is then answered WITH — the registered
//! `InService` backend's own status and bytes — is `published_address_serves_the_backend.rs`;
//! here nothing is registered, so every row is answered by the load balancer itself.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_address_reaches, assert_published_name, call, dial_http, dialled_authority,
    emulator_with_ec2_served_at, front_door_status, kid_text, members, param, parse,
    published_name,
};

/// The status a load balancer with no registered instance it may send the request to answers,
/// from the Classic Load Balancer's own `HTTP 503: Service unavailable` — what every row below
/// reads as "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// The address this emulator's own API is served at for the rows below, which is the position a
/// running emulator is in: a client resolves the published name to the interface this emulator
/// answers on.
const ENDPOINT: &str = "https://127.0.0.1:9297";

/// The label every Elastic Load Balancing name carries ahead of its zone, from the shape of the
/// names the service's own zone gives a load balancer (`<name>-<id>.<region>.elb.<zone>`).
const ELB_LABEL: &str = "elb";

/// The fixed text the name of an `internal` load balancer begins with.
const INTERNAL_PREFIX: &str = "internal-";

/// How many digits the generated id in a published name carries, from the shape of the names
/// Elastic Load Balancing's own zone gives a load balancer.
const ID_DIGITS: usize = 10;

/// One row: a load balancer to create, and the listener a client's connection reaches.
struct Row {
    /// What this row exercises, as every assertion below names it.
    what: &'static str,
    region: &'static str,
    /// `LoadBalancerName`.
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
    /// The listener's `Protocol` and `LoadBalancerPort`.
    protocol: &'static str,
    load_balancer_port: i32,
}

/// The rows (see the module docs for what they span).
const ROWS: &[Row] = &[
    Row {
        what: "the default scheme with an HTTP listener on port 80",
        region: "us-west-2",
        name: "clb",
        scheme: None,
        protocol: "HTTP",
        load_balancer_port: 80,
    },
    Row {
        what: "an internet-facing load balancer with a hyphenated name",
        region: "us-west-2",
        name: "sim2real-behav-clb",
        scheme: Some("internet-facing"),
        protocol: "HTTP",
        load_balancer_port: 80,
    },
    Row {
        what: "an internal load balancer whose client is inside this emulator",
        region: "eu-west-1",
        name: "Mixed-Case-CLB",
        scheme: Some("internal"),
        protocol: "HTTP",
        load_balancer_port: 8080,
    },
    Row {
        what: "a TCP listener in a region no published endpoint table covers",
        region: "us-gov-west-1",
        name: "a-load-balancer-name-of-32-chars",
        scheme: Some("internet-facing"),
        protocol: "TCP",
        load_balancer_port: 9000,
    },
    Row {
        what: "an internal load balancer whose own name begins with the internal- text",
        region: "ap-southeast-2",
        name: "internal-named-clb",
        scheme: Some("internal"),
        protocol: "HTTP",
        load_balancer_port: 80,
    },
    Row {
        what: "an internet-facing load balancer whose own name begins with the internal- text",
        region: "ap-southeast-2",
        name: "internal-named-public-clb",
        scheme: Some("internet-facing"),
        protocol: "HTTP",
        load_balancer_port: 80,
    },
];

/// Create one row's load balancer and answer the value it published as its `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", row.protocol),
        param(
            "Listeners.member.1.LoadBalancerPort",
            &row.load_balancer_port.to_string(),
        ),
        param("Listeners.member.1.InstancePort", "80"),
        param("AvailabilityZones.member.1", &format!("{}a", row.region)),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call(router, row.region, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.what, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.what, created.body
        )
    })
}

/// What `DescribeLoadBalancers` reports for one load balancer: its `DNSName` and the alias
/// target beside it, which carries the NAME minted for a load balancer that has one.
async fn described(router: &MultiServiceRouter, row: &Row) -> (Option<String>, Option<String>) {
    let read = call(
        router,
        row.region,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", row.name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {:?}: DescribeLoadBalancers must answer 200, got {}",
        row.what, read.body
    );
    let doc = parse(&read.body);
    let description = *members(read.result(&doc), "LoadBalancerDescriptions")
        .first()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: one description per named load balancer, got {}",
                row.what, read.body
            )
        });
    (
        kid_text(description, "DNSName"),
        kid_text(description, "CanonicalHostedZoneName"),
    )
}

/// Assert the minted name is built the way the rule says: `[internal-]<name>-<id>` as its
/// first label, then the region, the `elb` label and the zone this emulator announces in.
fn assert_name_template(case: &str, row: &Row, published: &str) {
    let internal = row.scheme == Some("internal");
    let label = service_common::data_plane_addressing::dns_label(row.name);
    let prefix = match internal {
        true => INTERNAL_PREFIX,
        false => "",
    };
    // The zone a client that resolves this name reaches this emulator in: the loopback zone,
    // which is the zone announced for an emulator served at a loopback address.
    let zone = service_common::data_plane_addressing::LOOPBACK_ZONE;
    let expected_tail = format!(".{}.{ELB_LABEL}.{zone}", row.region);
    assert!(
        published.ends_with(&expected_tail),
        "case {case:?}: expected a name ending {expected_tail:?}, got {published:?}"
    );
    let head = published
        .split('.')
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: {published:?} carries no label at all"));
    let expected_head = format!("{prefix}{label}-");
    assert!(
        head.starts_with(&expected_head),
        "case {case:?}: expected the first label to begin {expected_head:?}, got {published:?}"
    );
    if !internal {
        // A name that itself begins with the text is not a load balancer carrying the prefix:
        // what an internal one would publish is the prefix AHEAD of this very label.
        assert!(
            !published.starts_with(&format!("{INTERNAL_PREFIX}{expected_head}")),
            "case {case:?}: only an internal load balancer carries the {INTERNAL_PREFIX:?} \
             prefix, got {published:?}"
        );
    }
    let id = &head[expected_head.len()..];
    assert!(
        id.len() == ID_DIGITS && id.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case:?}: the first label carries a {ID_DIGITS}-digit generated id, got {id:?} in \
         {published:?}"
    );
}

/// RULE: the published `DNSName` is an address USED AS IT STANDS — a client opens a connection
/// to exactly that value and carries it verbatim as the request's `Host`, at this emulator's own
/// endpoint and on the load balancer's own socket, and the load balancer that published it
/// answers — while the NAME kept beside it carries the load balancer's scheme.
#[tokio::test]
async fn the_published_dns_name_is_dialled_as_it_stands() {
    let (router, engine) = emulator_with_ec2_served_at(ENDPOINT);
    let mut published_names: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.what;
        let published = create(&router, row).await;

        // An address of this emulator's own: no scheme, no path, one case, never a zone AWS
        // serves, and the socket this emulator opened for this very load balancer.
        let socket = dialled_authority(&engine, row.region, row.name);
        assert_published_address_reaches(case, &published, &socket);
        // Beside it, the name minted for the load balancer, which is what the scheme is read
        // off.
        let internal = row.scheme == Some("internal");
        let minted = published_name(&engine, row.region, row.name);
        assert_published_name(case, &minted, row.name, internal);
        assert_name_template(case, row, &minted);

        // Used verbatim as the request's `Host` at the address a client that was handed the
        // published value dials, which is the endpoint this emulator answers on.
        let answered = front_door_status(&router, &published).await;
        assert_eq!(
            answered, NO_INSTANCE,
            "case {case:?}: the published address {published:?} must be served by the load \
             balancer at this emulator's endpoint, got {answered}"
        );
        // And on a connection opened to the socket this emulator gave that load balancer, which
        // is the very address the create published.
        let dialled = dial_http(&socket, &published, "/", None).await;
        assert_eq!(
            dialled.status, NO_INSTANCE,
            "case {case:?}: a request carrying {published:?} as its Host must be answered by \
             the load balancer, got {}",
            dialled.status
        );

        // The value is the WHOLE authority of the URL a client builds from it: no scheme and no
        // path travel in it, so `http://<DNSName>/` addresses the load balancer at the address
        // it published and nothing else.
        let url = format!("http://{published}/");
        let parsed = url
            .parse::<http::Uri>()
            .unwrap_or_else(|error| panic!("case {case:?}: {url:?} must parse: {error}"));
        assert_eq!(
            parsed.authority().map(http::uri::Authority::as_str),
            Some(published.as_str()),
            "case {case:?}: the published value must be the whole authority of {url:?}"
        );
        assert_eq!(
            parsed.port_u16(),
            service_common::data_plane_addressing::addressed_port(Some(&published))
                .and_then(|port| u16::try_from(port).ok()),
            "case {case:?}: the published value carries the socket's own port, so {url:?} \
             names it"
        );
        assert_eq!(
            parsed.path(),
            "/",
            "case {case:?}: the published value must carry no path of its own, got {url:?}"
        );

        // And a client that did not keep the create's answer reads the same value back, with
        // the minted name beside it where the scheme gives the load balancer an alias target.
        let (reported, alias) = described(&router, row).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the address the create published, got \
             {reported:?}"
        );
        let expected_alias = (!internal).then(|| minted.clone());
        assert_eq!(
            alias, expected_alias,
            "case {case:?}: expected CanonicalHostedZoneName {expected_alias:?}, got {alias:?}"
        );
        published_names.push(published);
    }

    // The address names ONE load balancer, so no two of them share it.
    let distinct: std::collections::BTreeSet<&String> = published_names.iter().collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "each load balancer must publish an address of its own, got {published_names:?}"
    );
}
