// SPDX-License-Identifier: CC0-1.0

//! The HOST a custom domain name's endpoint is KNOWN BY, composed from the record's own parts
//! — whatever address the creating request reached this emulator at — which is what EVERY such
//! record publishes, a socket of its own or none.
//!
//! The rule these cases assert, one level above the recorded case (one record whose published
//! value a client could not use as a `CloudFront` origin or a DNS target at all):
//!
//! > The NAME API Gateway gives the endpoint of a custom domain name is the one a caller points its
//! > own DNS record at — a `CNAME`, or a Route 53 ALIAS whose target may carry neither a port nor
//! > an address literal — so EVERY value of it this emulator composes is a PORTLESS, MULTI-LABEL
//! > DNS name whose parent zone a resolver can be asked for name servers: the record's own minted
//! > endpoint id behind `d-`, the `execute-api` label and the Region, written over the zone this
//! > emulator may announce a name of its own in. An `<address>:<port>` authority is no value of
//! > that NAME — it carries a port, its leading labels are numeric and it lies in no zone at all
//! > — and neither is a host AWS publishes its OWN endpoints at, which resolves nowhere near this
//! > process. The composition does not depend on a socket: it is what every record publishes as
//! > its `ApiGatewayDomainName`, and a record this emulator could open no socket for publishes the
//! > same name and is answered at this emulator's own front door for a client that states the
//! > record's name there.
//!
//! The rows span what the composition generalises over: the address the creating request stated it
//! reached this emulator at (a loopback address, the loopback name, a bracketed IPv6 literal, a
//! host of AWS's own, a host of the CALLER's own choosing, the name an operator serves this
//! emulator under, and no address at all), whether that address carried a port, whether this
//! process is served at an address of its own at all, the Region the record lives in (one carrying
//! a digit, one spelled in capitals) and the endpoint id the store minted for it.
//!
//! The SERVED path — the record of an assembled emulator, whose published name stands for the
//! address of the socket it is served on — is pinned by `custom_domain_published_host_is_served.rs`
//! and `custom_domain_published_address_is_dialled_as_published.rs` beside this file; what this
//! suite holds is the SHAPE of the name every record's endpoint is known by, whichever address the
//! creating request arrived at.

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::published_regional_endpoint_host;
use service_common::regional_custom_domain_host::endpoint_host_reached_at;

use crate::api_lifecycle::names_an_endpoint_host;

/// The label API Gateway writes an endpoint host under, in front of the Region — the crate's own
/// constant, so this suite reads the same spelling the handlers publish.
const ENDPOINT_LABEL: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// One row: the address the creating request stated, the address this process is served at, the
/// record's own parts, and the host it then publishes.
struct Row {
    case: &'static str,
    /// The `Host` the creating request carried, or `None` for a request that stated none — an
    /// in-process call of another service, the position the CloudFormation provisioner is in.
    reached: Option<&'static str>,
    /// The `host[:port]` this process is served at, or `None` for one served on no port at all,
    /// which is what an in-process router reports.
    served: Option<&'static str>,
    /// The Region the record lives in, from the request's own credential scope.
    region: &'static str,
    /// The endpoint id this service's store minted for the record.
    endpoint_id: &'static str,
    /// The host every reader of the record then publishes.
    published: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a request that reached this emulator at a loopback address",
        reached: Some("127.0.0.1:9297"),
        served: Some("127.0.0.1:9297"),
        region: "us-west-2",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
    },
    Row {
        case: "a request that reached it at the loopback name itself",
        reached: Some("localhost:9297"),
        served: Some("127.0.0.1:9297"),
        region: "us-east-1",
        endpoint_id: "0123456789",
        published: "d-0123456789.execute-api.us-east-1.localhost",
    },
    Row {
        case: "a request that reached it at a bracketed IPv6 loopback literal",
        reached: Some("[::1]:9297"),
        served: Some("127.0.0.1:9297"),
        region: "eu-central-1",
        endpoint_id: "zyxwvutsrq",
        published: "d-zyxwvutsrq.execute-api.eu-central-1.localhost",
    },
    Row {
        case: "a request addressed to a host of AWS's own, which this process does not answer on",
        reached: Some("apigateway.us-west-2.amazonaws.com"),
        served: Some("127.0.0.1:9297"),
        region: "us-west-2",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
    },
    Row {
        case: "a request stating a host of the caller's own choosing",
        reached: Some("chosen-by-the-caller.example.com"),
        served: Some("127.0.0.1:9297"),
        region: "ap-southeast-4",
        endpoint_id: "mnopqrstuv",
        published: "d-mnopqrstuv.execute-api.ap-southeast-4.localhost",
    },
    Row {
        case: "an in-process call that stated no address of its own",
        reached: None,
        served: Some("127.0.0.1:9297"),
        region: "us-east-2",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.us-east-2.localhost",
    },
    Row {
        case: "a request on an emulator served at no port at all",
        reached: None,
        served: None,
        region: "us-west-1",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.us-west-1.localhost",
    },
    Row {
        case: "a request that reached the name an operator serves this emulator under",
        reached: Some("emulator.example.test:8443"),
        served: Some("emulator.example.test:8443"),
        region: "eu-west-3",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.eu-west-3.emulator.example.test",
    },
    Row {
        case: "a Region spelled in capitals, stated with no port",
        reached: Some("127.0.0.1"),
        served: Some("127.0.0.1"),
        region: "AP-SOUTH-1",
        endpoint_id: "a1b2c3d4e5",
        published: "d-a1b2c3d4e5.execute-api.ap-south-1.localhost",
    },
];

/// RULE: every host a custom domain name's endpoint is known by — and so every value a record
/// publishes, with a socket of its own or without one — is the record's own
/// `d-<id>.execute-api.<region>`
/// name written over the zone this emulator may announce a name of its own in: a portless,
/// multi-label DNS name, whatever the creating request reached this emulator at.
#[test]
fn every_published_endpoint_host_is_a_portless_name_of_the_records_own_endpoint() {
    for row in ROWS {
        let case = row.case;
        let zone = endpoint_host_reached_at(row.reached, row.served);
        let published = published_regional_endpoint_host(row.endpoint_id, row.region, &zone);
        assert_eq!(
            published, row.published,
            "case {case:?}: expected {:?}, got {published:?}",
            row.published
        );
        // The properties every value of the member holds, whatever it was composed from: it is a
        // DNS name a `CNAME` or an alias target may carry, it names the record's own endpoint, and
        // it is no host of AWS's own.
        assert!(
            names_an_endpoint_host(&published),
            "case {case:?}: expected a portless DNS host of the record's own endpoint, got \
             {published:?}"
        );
        let labels: Vec<&str> = published.split('.').collect();
        assert_eq!(
            labels[0],
            format!("d-{}", row.endpoint_id),
            "case {case:?}: expected the record's own minted id in the first label, got \
             {published:?}"
        );
        assert_eq!(
            labels[1], ENDPOINT_LABEL,
            "case {case:?}: expected the endpoint label behind the id, got {published:?}"
        );
        assert_eq!(
            labels[2],
            row.region.to_ascii_lowercase(),
            "case {case:?}: expected the record's own Region behind the endpoint label, got \
             {published:?}"
        );
        // The leg a dotless or port-carrying value dies on: the zone HOLDING the name, which is
        // what a caller asks for name servers before pointing a record of its own at it.
        let parent = labels[1..].join(".");
        assert!(
            parent.split('.').count() >= 3 && parent.split('.').all(|label| !label.is_empty()),
            "case {case:?}: expected a parent zone whose name servers can be asked for the host, \
             got {parent:?}"
        );
    }
}
