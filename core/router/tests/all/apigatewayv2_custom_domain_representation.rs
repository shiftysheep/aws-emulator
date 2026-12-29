// SPDX-License-Identifier: CC0-1.0

//! The Route 53 record a caller writes from an API Gateway v2 CUSTOM DOMAIN NAME's published
//! pair.
//!
//! RULE: **every `DomainNameConfigurations` entry a reader of a custom domain name reports
//! carries the Route 53 hosted zone id AWS publishes for that KIND of endpoint beside an
//! `ApiGatewayDomainName` that is the ADDRESS this emulator answers the record at, while the NAME
//! that endpoint is known by — which this emulator announces beside the address — is what an ALIAS
//! a caller writes in its OWN
//! zone targets, so that alias resolves to the interface the endpoint is answered on, and a pair
//! whose zone holds another service's names is refused as an alias target outside the zone it was
//! declared under.**
//!
//! `DomainNameConfiguration$HostedZoneId` is "the Amazon Route 53 Hosted Zone ID of the
//! endpoint", `$ApiGatewayDomainName` is "a domain name for the API" — the endpoint a caller
//! reaches the custom domain at, which this emulator publishes as the `host:port` of the socket it
//! serves the record on, because no resolver on this machine answers a name composed for it — and
//! `AliasTarget$HostedZoneId` fixes the CloudFront zone ("CloudFront
//! distribution: Specify `Z2FDTNDATAQYW2`"). An alias target carries neither a port nor an
//! address literal, which is what the announced NAME is for. Two crates
//! have to agree for the rule to hold (API
//! Gateway v2 publishes the pair and announces the name, Route 53 holds the record a caller writes
//! from it and resolves it), so the suite lives here rather than in either of them.
//!
//! The rows span what the rule generalises over: how many entries one domain name carries,
//! how deep the domain name itself is, and the Region the create is signed for. Every entry is
//! the one endpoint type this api type serves a custom domain name through — `REGIONAL`, every
//! other value of the modelled catalog being refused before a record exists at all
//! (`services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/domain_name_endpoint_type.rs`)
//! — so the zone a pair of this service names is never CloudFront's, which is the contrast the
//! out-of-zone leg below is written against.
//!
//! What the OWNING crate's own suites pin and this one does not restate: the account-less ARN,
//! the `tags` member, the per-Region hosted-zone catalog in full, the form of the published
//! host and the refusals around a configuration list
//! (`services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/custom_domain_hosted_zone.rs`,
//! `.../tests/all/domain_name_lifecycle.rs`,
//! `.../tests/all/custom_domain_published_host_is_served.rs`).

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The XML element readers and the query-component encoder this test crate writes ONCE
// (`tests/all/query_wire.rs`).
use crate::query_wire::{element, elements, form_encode, opt_element};

/// The status `CreateDomainName` answers (`http POST /v2/domainnames code 201`), and the one
/// every read and every accepted change answers.
const CREATED: u16 = 201;
const OK: u16 = 200;

/// The `EndpointType` every entry of this api type's custom domain names describes, and the
/// one every entry that names no type is left at (`DomainNameConfiguration$EndpointType`
/// documents `REGIONAL` as the kind "for a regional API and its custom domain name").
const REGIONAL: &str = "REGIONAL";

/// The one hosted zone Route 53 publishes for a CloudFront distribution
/// (`AliasTarget$HostedZoneId`, "CloudFront distribution: Specify `Z2FDTNDATAQYW2`") — a zone
/// that holds distribution names and none of the names this emulator serves a custom domain
/// name at, which is what the out-of-zone leg below targets an alias with.
const CLOUDFRONT_ZONE: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::CLOUDFRONT_HOSTED_ZONE_ID;

/// The status the custom domain name's own front door turns away a request that no api
/// mapping of the domain answers — which is every request here, because these rows map no api
/// at all. It is what tells an address THIS emulator serves from one it does not.
const NO_MAPPING: u16 = 403;

/// The `ChangeInfo$Status` a Route 53 change batch reaches once every name server has it, and
/// the response code of a DNS query the zone answers.
const INSYNC: &str = "INSYNC";
const NOERROR: &str = "NOERROR";

/// How long the suite keeps asking whether a clock-owed transition has come due, and how long
/// it waits between looks. The wait is on the CONDITION; the deadline is only the point past
/// which the suite stops looking, and it is far above anything a loaded host needs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them — and that engine, so the suite can read the
/// `host:port` this emulator SERVES a custom domain name at.
///
/// What API Gateway PUBLISHES for the record is the ADDRESS of its endpoint
/// (`DomainNameConfiguration$ApiGatewayDomainName`), which is the `host:port` held in
/// the store, read here so a case can check what an alias resolves to.
fn build_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// The `host:port` this emulator SERVES the custom domain name `domain` at, read out of the
/// shared engine's own store, where the handle that keeps that socket open is held — which is the
/// address the record PUBLISHES for its endpoint.
fn served_authority(engine: &Arc<engine::InMemoryEngine>, domain: &str) -> String {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries API Gateway v2's store");
    let store = state.lock();
    store
        .domain_name_transport
        .authority(domain)
        .unwrap_or_else(|| panic!("expected a socket to be open for {domain}"))
}

/// The NAME API Gateway gives the endpoint that serves `domain`, composed from the record's own
/// parts the way the create composed it — the crate's own composer over the id this store minted
/// for the record, its Region, and the zone an emulator reached in process announces its own names
/// in.
///
/// This is the name this emulator ANNOUNCES for the endpoint beside the address the control plane
/// publishes, and it is read here independently of the answer under test, so a case targets an
/// alias at the record's own parts rather than at itself. A caller writing a Route 53 ALIAS, whose
/// target may carry neither a port nor an address literal, targets this name, which this emulator
/// announces as one it answers at.
fn endpoint_name(engine: &Arc<engine::InMemoryEngine>, domain: &str) -> String {
    let state = service_com_amazonaws_apigatewayv2_apigatewayv2::state::service_state(&**engine)
        .expect("the engine carries API Gateway v2's store");
    let store = state.lock();
    let record = store
        .domain_names
        .get(domain)
        .unwrap_or_else(|| panic!("expected a record for {domain}"));
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::published_regional_endpoint_host(
        &record.domain_name_id,
        &record.region,
        ANNOUNCED_ZONE,
    )
}

/// The zone an emulator reached IN PROCESS announces its own names in: the name RFC 6761
/// reserves for the loopback interface the core binds its listeners on, which is where a
/// resolver of this emulator answers a name it announced.
const ANNOUNCED_ZONE: &str = "localhost";

/// A SigV4 `Authorization` header whose credential scope names `service` and `region`, which
/// is what routes the request. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// Call one API Gateway v2 operation over its restJson1 wire, signed for `region`.
async fn apigatewayv2(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(document) => Bytes::from(document.to_string()),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("apigateway.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("apigateway", region))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// Call one Amazon Route 53 operation over its restXml wire.
async fn route53(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("route53.{region}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", authorization("route53", region))
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// A string member of an answered document, or a panic quoting the whole document.
fn member(case: &str, document: &Value, name: &str) -> String {
    document
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} in {document}"))
        .to_string()
}

/// The `domainNameConfigurations` entries of an answered document, which every row carries at
/// least one of.
fn configurations(case: &str, document: &Value) -> Vec<Value> {
    let entries = document
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected the domain name's configurations, got {document}"
    );
    entries
}

/// The `(hostedZoneId, apiGatewayDomainName)` pair of each configuration entry, in the order
/// the document lists them: the whole of what a caller needs to write its own record.
fn alias_pairs(case: &str, document: &Value) -> Vec<(String, String)> {
    configurations(case, document)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let case = format!("{case} (configuration {index})");
            (
                member(&case, entry, "hostedZoneId"),
                member(&case, entry, "apiGatewayDomainName"),
            )
        })
        .collect()
}

/// One row of the table: the create to make, and what its representation must report.
struct Row {
    case: &'static str,
    region: &'static str,
    domain: &'static str,
    /// The `domainNameConfigurations` the create asks for.
    configurations: Value,
    /// The `EndpointType` each resulting entry describes, in order.
    endpoint_types: Vec<&'static str>,
    /// The `tags` member of the request, or `None` for a create that attaches none.
    tags: Option<Value>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one configuration left to the default endpoint type, no tags",
            region: "us-west-2",
            domain: "v2-representation.example.com",
            configurations: json!([{}]),
            endpoint_types: vec![REGIONAL],
            tags: None,
        },
        Row {
            case: "a named regional endpoint with a certificate, in another Region, one tag",
            region: "eu-west-1",
            domain: "shop.api.v2-representation.example.com",
            configurations: json!([{
                "endpointType": REGIONAL,
                "certificateArn":
                    "arn:aws:acm:eu-west-1:000000000000:certificate/\
                     11111111-2222-3333-4444-555555555555"
            }]),
            endpoint_types: vec![REGIONAL],
            tags: Some(json!({ "team": "edge" })),
        },
        Row {
            case: "one entry naming its type, in a third Region, no tags",
            region: "ap-northeast-1",
            domain: "v2-named-type.example.com",
            configurations: json!([{ "endpointType": REGIONAL }]),
            endpoint_types: vec![REGIONAL],
            tags: None,
        },
        Row {
            case: "two entries on a deep name, two tags",
            region: "us-west-2",
            domain: "api.eu.v2-both-types.example.com",
            configurations: json!([
                { "endpointType": REGIONAL },
                {}
            ]),
            endpoint_types: vec![REGIONAL, REGIONAL],
            tags: Some(json!({ "team": "edge", "env": "test" })),
        },
    ]
}

/// Create the domain name one row describes and answer the created document.
async fn create(router: &MultiServiceRouter, row: &Row) -> Value {
    let mut request = json!({
        "domainName": row.domain,
        "domainNameConfigurations": row.configurations.clone()
    });
    if let Some(tags) = &row.tags {
        request["tags"] = tags.clone();
    }
    let (status, created) =
        apigatewayv2(router, row.region, "POST", "/v2/domainnames", Some(request)).await;
    assert_eq!(
        status, CREATED,
        "case {:?}: expected {CREATED} from CreateDomainName, got {status} with {created}",
        row.case
    );
    created
}

/// What a client that DIALS the address a record is served at is answered: the status and the
/// body.
///
/// The wire work is the ONE raw HTTP/1.1 client the suites of this crate that dial a published
/// address share ([`crate::cloudfront_dialled_edge_address_over_a_private_s3_origin::dial`]), so
/// this target carries one copy of it rather than one per suite.
async fn exchange(case: &str, served: &str, host: &str) -> (u16, String) {
    let answered = crate::cloudfront_dialled_edge_address_over_a_private_s3_origin::dial(
        case, served, host, "/",
    )
    .await;
    (answered.status, answered.body)
}

/// The record leg: the value the representation publishes for the endpoint this emulator SERVES
/// the domain name at is the ADDRESS a client dials, the NAME that endpoint is known by is what an
/// ALIAS a caller writes in its OWN zone targets, that alias resolves to the interface the endpoint
/// is answered on, and that same name written under the zone CloudFront's distributions live in,
/// which holds none of the names this emulator serves a domain name at, is refused as an alias
/// target outside the zone it was declared under.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_written_from_the_published_pair_resolves_to_the_served_address() {
    let (router, engine) = build_router();
    let aliased: Vec<Row> = rows()
        .into_iter()
        .filter(|row| row.region == "us-west-2")
        .collect();
    assert_eq!(
        aliased.len(),
        2,
        "expected the rows aliased here to cover a domain name of one entry and one of two"
    );

    for row in aliased {
        let case = row.case;
        let created = create(&router, &row).await;
        let pairs = alias_pairs(case, &created);
        // Every entry of this api type's records describes the one endpoint type it serves, so
        // the pair a caller writes its alias from is that entry's.
        let regional = row
            .endpoint_types
            .iter()
            .position(|endpoint_type| *endpoint_type == REGIONAL)
            .unwrap_or_else(|| panic!("case {case:?}: every aliased row carries a regional entry"));
        let (hosted_zone_id, published) = pairs[regional].clone();
        assert_ne!(
            hosted_zone_id, CLOUDFRONT_ZONE,
            "case {case:?}: this api type fronts no CloudFront distribution, so no entry of its \
             records publishes {CLOUDFRONT_ZONE}"
        );
        // The published value is the ADDRESS of the endpoint serving the record — the one value a
        // client handed it can connect to — while the NAME that endpoint is announced under is what
        // an alias target may carry: a portless, multi-label name and never an address literal.
        let served = served_authority(&engine, row.domain);
        let endpoint_host = endpoint_name(&engine, row.domain);
        assert_eq!(
            published, served,
            "case {case:?}: expected apiGatewayDomainName to be the address this emulator serves \
             the record at ({served:?}), got {published:?}"
        );
        assert!(
            !endpoint_host.contains(':') && endpoint_host.parse::<std::net::IpAddr>().is_err(),
            "case {case:?}: expected the endpoint's own name to be a DNS name an alias target may \
             carry, got {endpoint_host:?}"
        );
        // And the published value is the socket this emulator serves the record at, port and all,
        // which is what a client of this machine reads the control plane for.
        let authority: std::net::SocketAddr = served.parse().unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected the record to be served at an address a client can \
                 dial, got {served:?}: {error}"
            )
        });

        // The zone the caller owns, and the record set that points a name of its own at what
        // API Gateway published.
        let zone_name = format!("alias-{}", row.domain);
        let (status, zone) = route53(
            &router,
            row.region,
            "POST",
            "/2013-04-01/hostedzone",
            &format!(
                "<CreateHostedZoneRequest \
                 xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Name>{zone_name}\
                 </Name><CallerReference>{}</CallerReference></CreateHostedZoneRequest>",
                row.domain
            ),
        )
        .await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: expected {CREATED} from CreateHostedZone, got {status} with {zone}"
        );
        let zone_id = element(&zone, "Id")
            .trim_start_matches("/hostedzone/")
            .to_string();
        let record_name = format!("api.{zone_name}");

        // The zone CloudFront's distributions live in holds the names of distributions and not
        // the host this emulator serves the domain name at, so an alias written under it for
        // this endpoint's own name targets a name outside the zone it was declared under and is
        // refused — the one answer that says the zone a pair names is read rather than taken on
        // trust.
        {
            let (status, refused) = route53(
                &router,
                row.region,
                "POST",
                &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
                &format!(
                    "<ChangeResourceRecordSetsRequest \
                     xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><ChangeBatch>\
                     <Changes><Change><Action>CREATE</Action><ResourceRecordSet>\
                     <Name>edge.{zone_name}</Name><Type>A</Type><AliasTarget>\
                     <HostedZoneId>{CLOUDFRONT_ZONE}</HostedZoneId>\
                     <DNSName>{endpoint_host}</DNSName>\
                     <EvaluateTargetHealth>false</EvaluateTargetHealth></AliasTarget>\
                     </ResourceRecordSet></Change></Changes></ChangeBatch>\
                     </ChangeResourceRecordSetsRequest>"
                ),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 for a target outside the zone it was declared \
                 under, got {status} with {refused}"
            );
            assert!(
                refused.contains("InvalidChangeBatch")
                    && refused.contains("does not lie within the target zone"),
                "case {case:?}: expected the service's own sentence for a target outside its \
                 zone, got {refused}"
            );
        }

        // The record the caller writes in its OWN zone: the ALIAS the announced name exists for
        // — `AliasTarget$DNSName` the NAME the endpoint is known by, `AliasTarget$HostedZoneId`
        // the zone id published beside the address — which is the record a caller cannot write at
        // all for a value carrying a port, and so the leg that says the two are kept apart.
        let (status, changed) = route53(
            &router,
            row.region,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
            &format!(
                "<ChangeResourceRecordSetsRequest \
                 xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><ChangeBatch>\
                 <Changes><Change><Action>CREATE</Action><ResourceRecordSet>\
                 <Name>{record_name}</Name><Type>A</Type><AliasTarget>\
                 <HostedZoneId>{hosted_zone_id}</HostedZoneId>\
                 <DNSName>{endpoint_host}</DNSName>\
                 <EvaluateTargetHealth>false</EvaluateTargetHealth></AliasTarget>\
                 </ResourceRecordSet></Change></Changes></ChangeBatch>\
                 </ChangeResourceRecordSetsRequest>"
            ),
        )
        .await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected {OK} from ChangeResourceRecordSets, got {status} with \
             {changed}"
        );
        let change_id = element(&changed, "Id")
            .trim_start_matches("/change/")
            .to_string();

        // The change propagates on a span Route 53 owes; the suite looks again until it has,
        // and the deadline is only where it stops looking.
        let mut change_status = element(&changed, "Status");
        let deadline = Instant::now() + SETTLE_DEADLINE;
        while change_status != INSYNC && Instant::now() < deadline {
            tokio::time::sleep(LOOK_INTERVAL).await;
            let (status, document) = route53(
                &router,
                row.region,
                "GET",
                &format!("/2013-04-01/change/{change_id}"),
                "",
            )
            .await;
            assert_eq!(
                status, OK,
                "case {case:?}: expected {OK} from GetChange, got {status} with {document}"
            );
            change_status = element(&document, "Status");
        }
        assert_eq!(
            change_status, INSYNC,
            "case {case:?}: expected the change to reach {INSYNC}, got {change_status:?}"
        );

        // What a resolver gets for the aliased name: the ADDRESS the front door answers on, as
        // an address literal — an alias answer is never a name or an authority.
        let (status, answered) = route53(
            &router,
            row.region,
            "GET",
            &format!(
                "/2013-04-01/testdnsanswer?hostedzoneid={zone_id}&recordname={}&recordtype=A",
                form_encode(&record_name)
            ),
            "",
        )
        .await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected {OK} from TestDNSAnswer, got {status} with {answered}"
        );
        assert_eq!(
            opt_element(&answered, "ResponseCode").as_deref(),
            Some(NOERROR),
            "case {case:?}: expected {NOERROR}, got {answered}"
        );
        let resolved = elements(&answered, "RecordDataEntry");
        assert_eq!(
            resolved,
            vec![authority.ip().to_string()],
            "case {case:?}: expected the address the front door answers on ({}), got \
             {resolved:?}",
            authority.ip()
        );

        // And the resolved address really is that front door: a request made there for the
        // custom domain name is answered by the gateway itself. (The port comes from the
        // control plane, which is where a client on this machine reads it: DNS carries the
        // address alone, and the core binds its listeners on the loopback interface.)
        assert_eq!(
            resolved[0],
            Ipv4Addr::LOCALHOST.to_string(),
            "case {case:?}: expected the resolved address to be the loopback interface the \
             core binds its listeners on, got {:?}",
            resolved[0]
        );
        let (status, body) = exchange(case, &authority.to_string(), row.domain).await;
        assert_eq!(
            status, NO_MAPPING,
            "case {case:?}: expected the front door the alias resolves to to answer \
             {NO_MAPPING}, got {status} with {body:?}"
        );
    }
}
