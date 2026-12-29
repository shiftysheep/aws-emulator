// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS `GetIceServerConfig` hands a viewer for the TURN relay.
//!
//! The rule these cases assert, one level above the recorded case (one channel, one call,
//! one address):
//!
//! > Every address this plane announces for a client to DIAL names the SOCKET THIS emulator
//! > answers on AND one THIS CALLER can reach — the emulator's own endpoint this request
//! > reached, port and all, where this process answers on the host it names, else the base the
//! > core publishes post-bind, else the address it is configured to serve on — never a host AWS
//! > publishes an endpoint at and never an authority this process does not answer on, in the
//! > `turn:`/`turns:` URI form `IceServer$Uris` documents. An address that states NO port of
//! > its own is completed with the port this process is SERVED on, never with the one `https`
//! > merely implies.
//!
//! > And the address is SPELLED as the client that dials it can use it: a loopback interface is
//! > announced under the NAME reserved for it, never as one of its address literals, because two
//! > of the three offered transports are `turns:` — dialled over TLS with the URI's host
//! > presented as the name the relay's certificate is validated against, which an address
//! > literal cannot be.
//!
//! So a case asserts the announced authority as a PROPERTY as well as a value: it is READ
//! back out of each announced URI by the tree's own reading of which address a URI names
//! (`service_common::data_plane_addressing::announced_uri_authority`), it names the interface
//! this emulator's listeners are bound on (an address of this process, by the tree's own
//! reading of that question), it names the port a client dials, and it is never one of AWS's
//! own hosts.
//!
//! The rows span what the rule generalises over: the addressing a request carries (the served
//! endpoint itself, another port of this emulator, a loopback name, a bracketed IPv6 literal, a
//! name carrying no port, a routable host this process is not bound on, one of AWS's own hosts,
//! none at all) and the base this process is served at (a port of its own, an ephemeral port, a
//! bracketed IPv6 literal, a name carrying no port, a trailing separator, no port at all). The
//! channel's region and name differ with the rows, because neither is part of the answer.

use std::sync::Arc;

use bytes::Bytes;
use engine::InMemoryEngine;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::{
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    SignalingChannel,
};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

/// The route `GetIceServerConfig` is served at.
const GET_ICE_SERVER_CONFIG: &str = "/v1/get-ice-server-config";

/// The transports the answer offers the relay over, each as the URI scheme carrying it and
/// its `transport` parameter — the URI form `IceServer$Uris` documents
/// (`smithy_query(query="shape", shape="IceServer")`).
const RELAY_TRANSPORTS: [(&str, &str); 3] = [("turn", "udp"), ("turns", "udp"), ("turns", "tcp")];

/// An emulator carrying only this service, served at `base` when this process is served on
/// a port at all (`MultiServiceRouter::set_url_base`, which is what
/// `OperationContext::endpoint` reports).
fn emulator_served_at(base: Option<&str>) -> (Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the announced address, not SigV4: each request carries a
    // credential scope so the router can name the service, but no signature.
    router.set_request_authentication(false);
    router.register_service(signaling::EmulatedService::new(Arc::clone(&engine)));
    if let Some(base) = base {
        router.set_url_base(
            EndpointUrl::parse(base).unwrap_or_else(|| panic!("the base URL {base} must parse")),
        );
    }
    (engine, router)
}

/// Put a channel in the registry the way the Kinesis Video control plane's
/// `CreateSignalingChannel` does.
fn seed_channel(engine: &InMemoryEngine, arn: &str) {
    let channel = SignalingChannel::from_arn(arn)
        .unwrap_or_else(|| panic!("{arn} must parse as a signaling channel ARN"));
    let registered = engine
        .state::<SignalingState>()
        .lock()
        .register_channel(channel);
    assert!(
        registered,
        "case {arn:?}: the registry must accept the seeded channel"
    );
}

/// `GetIceServerConfig` for `arn`, from a client that addressed `authority`.
async fn get_ice_server_config(
    router: &MultiServiceRouter,
    authority: &str,
    arn: &str,
) -> (u16, serde_json::Value) {
    get_ice_server_config_stating(router, authority, &[], arn).await
}

/// [`get_ice_server_config`] with whatever a forwarding front end `stated` about the address
/// its own client dialled it at.
async fn get_ice_server_config_stating(
    router: &MultiServiceRouter,
    authority: &str,
    stated: &[(&str, &str)],
    arn: &str,
) -> (u16, serde_json::Value) {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{authority}{GET_ICE_SERVER_CONFIG}"))
        .header("host", authority)
        .header("content-type", "application/json")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=00",
        );
    for (name, value) in stated {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(
            serde_json::json!({ "ChannelARN": arn }).to_string(),
        ))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "the response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The `Uris` every ICE server of a 200 carries, having checked the answer holds one entry
/// per relay this service offers and that they all name one authority.
fn served_uris(case: &str, answer: &serde_json::Value) -> Vec<String> {
    let servers = answer
        .get("IceServerList")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no IceServerList in {answer}"));
    assert_eq!(
        servers.len(),
        signaling::state::OFFERED_RELAYS,
        "case {case:?}: expected one ICE server per offered relay, got {servers:?}"
    );
    let per_server: Vec<Vec<String>> = servers
        .iter()
        .map(|server| {
            server
                .get("Uris")
                .and_then(serde_json::Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no Uris in {server}"))
                .iter()
                .map(|uri| {
                    uri.as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: a Uri is not a string"))
                        .to_string()
                })
                .collect()
        })
        .collect();
    for (index, uris) in per_server.iter().enumerate() {
        assert_eq!(
            uris, &per_server[0],
            "case {case:?}: every offered relay is reached at the one address this emulator \
             answered this request at, so ICE server {index} must carry {:?}, got {uris:?}",
            per_server[0]
        );
    }
    per_server
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the answer announced no ICE server at all"))
}

/// The ONE authority every announced URI of a 200 names, having checked they agree on it and
/// carry the documented URI form: `scheme ":" host [":" port] "?transport=" transport`, with
/// no `//` authority marker, one URI per offered transport and in that order.
fn announced_authority(case: &str, uris: &[String]) -> String {
    assert_eq!(
        uris.len(),
        RELAY_TRANSPORTS.len(),
        "case {case:?}: expected one URI per offered transport, got {uris:?}"
    );
    let mut authority: Option<String> = None;
    for (uri, (scheme, transport)) in uris.iter().zip(RELAY_TRANSPORTS) {
        let rest = uri
            .strip_prefix(&format!("{scheme}:"))
            .unwrap_or_else(|| panic!("case {case:?}: expected a {scheme}: URI, got {uri:?}"));
        // The documented TURN URI form carries no `//` authority marker: a client parses
        // `scheme:host:port?transport=…` by that grammar.
        assert!(
            !rest.starts_with("//"),
            "case {case:?}: an announced URI must keep the documented TURN URI form, got \
             {uri:?}"
        );
        let named = rest
            .strip_suffix(&format!("?transport={transport}"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected ?transport={transport} on {uri:?}")
            })
            .to_string();
        match &authority {
            Some(first) => assert_eq!(
                &named, first,
                "case {case:?}: every announced URI must name one authority, got {uris:?}"
            ),
            None => authority = Some(named),
        }
    }
    authority.unwrap_or_else(|| panic!("case {case:?}: the answer announced no URI at all"))
}

/// Require that `authority` is an address of THIS emulator and of nothing else: it names the
/// interface this emulator's listeners are bound on, by the tree's own reading of that
/// question, and no host AWS publishes an endpoint at.
fn names_an_address_of_this_emulator(case: &str, authority: &str) {
    use service_common::data_plane_addressing as addressing;
    assert!(
        addressing::host_names_the_bound_interface(authority),
        "case {case:?}: the announced relay authority must name the interface this emulator \
         is bound on, got {authority:?}"
    );
    assert!(
        !addressing::addresses_an_aws_endpoint(authority),
        "case {case:?}: the announced relay authority must name no AWS endpoint, got \
         {authority:?}"
    );
    assert!(
        addressing::addressed_port(Some(authority)).is_some(),
        "case {case:?}: the announced relay authority must name the port a client dials, got \
         {authority:?}"
    );
}

/// One row: the address a client addressed, the address this process is served at, and the
/// authority every announced relay URI must then name.
struct AddressCase {
    case: &'static str,
    /// The channel the call asks about: its region and name differ along the rows and are
    /// part of no answer.
    arn: &'static str,
    /// The `host[:port]` the client addressed.
    addressed: &'static str,
    /// The base URL this process is served at, or `None` for an emulator served on no port.
    served_base: Option<&'static str>,
    /// The `host:port` every announced relay URI must name.
    expected_authority: &'static str,
}

#[tokio::test]
async fn every_announced_relay_uri_names_the_socket_this_emulator_answers_on() {
    let cases = [
        AddressCase {
            case: "the loopback endpoint the client addressed, which is the served one",
            arn: "arn:aws:kinesisvideo:us-west-2:123456789012:channel/probe-channel/1700000000",
            addressed: "127.0.0.1:9297",
            served_base: Some("https://127.0.0.1:9297"),
            expected_authority: "localhost:9297",
        },
        AddressCase {
            case: "another port of this emulator the caller reached it at is announced as \
                   reached",
            arn: "arn:aws:kinesisvideo:eu-west-2:000000000001:channel/second.channel_2/1",
            addressed: "127.0.0.1:18443",
            served_base: Some("https://127.0.0.1:9297"),
            expected_authority: "localhost:18443",
        },
        AddressCase {
            case: "a loopback name the client reached this emulator at",
            arn: "arn:aws:kinesisvideo:ap-southeast-1:999999999999:channel/named-host/42",
            addressed: "localhost:9297",
            served_base: Some("https://127.0.0.1:9297"),
            expected_authority: "localhost:9297",
        },
        AddressCase {
            case: "a bracketed IPv6 addressing, announced under the name that interface is \
                   reserved under",
            arn: "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/ipv6-host/7",
            addressed: "[::1]:9297",
            served_base: Some("https://127.0.0.1:9297"),
            expected_authority: "localhost:9297",
        },
        AddressCase {
            case: "an addressing naming no port takes the port this process is served on",
            arn: "arn:aws:kinesisvideo:eu-central-1:123456789012:channel/no-port/1700000002",
            addressed: "localhost",
            served_base: Some("https://127.0.0.1:9297"),
            expected_authority: "localhost:9297",
        },
        AddressCase {
            case: "a routable host this process is not bound on is not announced",
            arn: "arn:aws:kinesisvideo:us-west-1:123456789012:channel/foreign-host/1700000001",
            addressed: "10.0.0.7:8443",
            served_base: Some("https://127.0.0.1:35713"),
            expected_authority: "localhost:35713",
        },
        AddressCase {
            case: "a client that addressed AWS's own host is told where this process is served",
            arn: "arn:aws:kinesisvideo:us-east-1:123456789012:channel/aws-addressed/1700000003",
            addressed: "kinesisvideo.us-east-1.amazonaws.com",
            served_base: Some("https://127.0.0.1:19297"),
            expected_authority: "localhost:19297",
        },
        AddressCase {
            case: "a served IPv6 endpoint is announced under the loopback name for such a \
                   client",
            arn: "arn:aws:kinesisvideo:ca-central-1:123456789012:channel/ipv6-served/8",
            addressed: "kinesisvideo.ca-central-1.amazonaws.com",
            served_base: Some("https://[::1]:9443"),
            expected_authority: "localhost:9443",
        },
        AddressCase {
            case: "a served base naming no port is dialled on the port https implies",
            arn: "arn:aws:kinesisvideo:eu-north-1:123456789012:channel/implicit-port/1700000005",
            addressed: "kinesisvideo.eu-north-1.amazonaws.com",
            served_base: Some("https://localhost"),
            expected_authority: "localhost:443",
        },
        AddressCase {
            case: "a served base with a trailing path separator",
            arn: "arn:aws:kinesisvideo:ap-south-1:123456789012:channel/trailing-slash/1700000006",
            addressed: "kinesisvideo.ap-south-1.amazonaws.com",
            served_base: Some("https://127.0.0.1:9443/"),
            expected_authority: "localhost:9443",
        },
    ];

    for case in &cases {
        let (engine, router) = emulator_served_at(case.served_base);
        seed_channel(&engine, case.arn);

        let (status, answer) = get_ice_server_config(&router, case.addressed, case.arn).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {answer}",
            case.case
        );

        let uris = served_uris(case.case, &answer);
        let authority = announced_authority(case.case, &uris);
        assert_eq!(
            authority, case.expected_authority,
            "case {:?}: expected the relay authority {:?}, got {authority:?}",
            case.case, case.expected_authority
        );
        names_an_address_of_this_emulator(case.case, &authority);

        // The channel's own identity names no part of the address.
        let channel_name = case.arn.split('/').nth(1).expect("the ARN names a channel");
        let region = case
            .arn
            .split(':')
            .nth(3)
            .expect("the ARN names a region")
            .to_string();
        for uri in &uris {
            assert!(
                !uri.contains("amazonaws.com") && !uri.contains(&region),
                "case {:?}: an announced URI must name no AWS endpoint, got {uri:?}",
                case.case
            );
            assert!(
                !uri.contains(channel_name),
                "case {:?}: an announced URI must not name the channel ({channel_name}), got \
                 {uri:?}",
                case.case
            );
        }

        // The records the call stored carry the SAME addresses it answered with, so a
        // later read of them announces nothing else.
        let recorded = {
            let state = engine.state::<SignalingState>();
            let store = state.lock();
            let channel = store
                .resolve_channel(case.arn)
                .unwrap_or_else(|error| panic!("case {:?}: {error:?}", case.case));
            assert_eq!(
                channel.ice_servers.len(),
                signaling::state::OFFERED_RELAYS,
                "case {:?}: the call must record one issuance per offered relay, got {:?}",
                case.case,
                channel.ice_servers
            );
            channel
                .ice_servers
                .first()
                .unwrap_or_else(|| panic!("case {:?}: the call recorded no issuance", case.case))
                .uris
                .clone()
        };
        assert_eq!(
            recorded, uris,
            "case {:?}: the recorded issuance must carry the announced relay URIs",
            case.case
        );
    }
}

/// RULE, stated as the invariant it is: an issuance keeps its CREDENTIALS for its whole
/// lifetime, while every call is answered with the address that call reached this emulator at
/// — so a viewer is never handed a relay address its own call did not reach, and no stored
/// address outlives the client it was minted for.
#[tokio::test]
async fn a_stored_credential_set_is_re_addressed_onto_the_endpoint_each_call_reached() {
    const ARN: &str = "arn:aws:kinesisvideo:us-west-2:123456789012:channel/re-addressed/1700000000";
    const SERVED_AUTHORITY: &str = "127.0.0.1:9297";
    /// The served socket as it is ANNOUNCED: the same interface under the name reserved for it,
    /// which is the spelling an ICE agent can present to a `turns:` relay.
    const ANNOUNCED_AUTHORITY: &str = "localhost:9297";
    // The rows are the endpoints one client after another addresses it on, in order, differing
    // along the spelling (a literal, a name, a bracketed IPv6 literal, a port this process does
    // not serve, one of AWS's own hosts) — each answered at the address its own call reached,
    // and the last, which is no endpoint of this emulator, at the served one.
    let addressings = [
        ("127.0.0.1:9297", ANNOUNCED_AUTHORITY),
        ("localhost:9297", ANNOUNCED_AUTHORITY),
        ("[::1]:9297", ANNOUNCED_AUTHORITY),
        ("127.0.0.1:43577", "localhost:43577"),
        ("kinesisvideo.us-west-2.amazonaws.com", ANNOUNCED_AUTHORITY),
    ];

    let (engine, router) = emulator_served_at(Some(&format!("https://{SERVED_AUTHORITY}")));
    seed_channel(&engine, ARN);

    let mut credentials: Option<(String, String)> = None;
    for (addressed, expected) in addressings {
        let (status, answer) = get_ice_server_config(&router, addressed, ARN).await;
        assert_eq!(
            status, 200,
            "case {addressed:?}: expected HTTP 200, got {status} with {answer}"
        );

        let uris = served_uris(addressed, &answer);
        let authority = announced_authority(addressed, &uris);
        assert_eq!(
            authority, expected,
            "case {addressed:?}: expected the relay authority {expected:?}, got {authority:?}"
        );
        names_an_address_of_this_emulator(addressed, &authority);

        // The stored set carries the address of the call that was just answered, never the
        // one an earlier client reached.
        let recorded = {
            let state = engine.state::<SignalingState>();
            let store = state.lock();
            store
                .resolve_channel(ARN)
                .unwrap_or_else(|error| panic!("case {addressed:?}: {error:?}"))
                .ice_servers
                .iter()
                .map(|record| record.uris.clone())
                .collect::<Vec<_>>()
        };
        for (index, stored) in recorded.iter().enumerate() {
            assert_eq!(
                stored, &uris,
                "case {addressed:?}: issuance {index} must hold the announced relay URIs"
            );
        }

        let server = &answer["IceServerList"][0];
        let issued = (
            server["Username"]
                .as_str()
                .unwrap_or_else(|| panic!("case {addressed:?}: no Username in {server}"))
                .to_string(),
            server["Password"]
                .as_str()
                .unwrap_or_else(|| panic!("case {addressed:?}: no Password in {server}"))
                .to_string(),
        );
        match &credentials {
            // The credentials are the channel's and outlive the addressing: only the
            // address a client is sent to follows the call.
            Some(first) => assert_eq!(
                &issued, first,
                "case {addressed:?}: a repeat call must answer with the recorded credentials"
            ),
            None => credentials = Some(issued),
        }
    }
}

/// RULE, on the addressings a request can carry that are NOT addresses of this process: every
/// announced relay URI then names the authority this process is SERVED at — so no client is
/// ever sent to an address this emulator does not answer on.
///
/// The rows differ along the carried addressing (one of AWS's own hosts, a routable host this
/// process is not bound on, a hostname an operator points a client at, a name under one of
/// AWS's short-form endpoint zones) and along the port this process is served on, which is the
/// one every answer has to carry.
#[tokio::test]
async fn a_carried_host_this_process_does_not_answer_on_is_never_announced() {
    const SERVED_PORTS: [u16; 3] = [9297, 35713, 18443];
    // One carried addressing per row, with the channel it asks about: the channel's name
    // and region are part of no answer, so they differ with the rows.
    let carried: [(&str, &str); 4] = [
        (
            "kinesisvideo.us-west-2.amazonaws.com",
            "arn:aws:kinesisvideo:us-west-2:123456789012:channel/aws-host/1700000000",
        ),
        (
            "10.0.0.7:8443",
            "arn:aws:kinesisvideo:eu-west-1:000000000001:channel/routable-host/1700000001",
        ),
        (
            "front-door.example.test:8443",
            "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/front-door/1700000002",
        ),
        (
            "kinesisvideo.us-west-2.api.aws",
            "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/short-form/1700000003",
        ),
    ];

    for served_port in SERVED_PORTS {
        let served_authority = format!("127.0.0.1:{served_port}");
        // The same socket as it is ANNOUNCED: the loopback interface under its reserved name.
        let expected_authority = format!("localhost:{served_port}");
        let (engine, router) = emulator_served_at(Some(&format!("https://{served_authority}")));
        for (addressed, arn) in &carried {
            let case = format!("{addressed} at the served port {served_port}");
            seed_channel(&engine, arn);

            let (status, answer) = get_ice_server_config(&router, addressed, arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {answer}"
            );

            let uris = served_uris(&case, &answer);
            let authority = announced_authority(&case, &uris);
            assert_eq!(
                authority, expected_authority,
                "case {case:?}: expected the relay authority {expected_authority:?}, got \
                 {authority:?}"
            );
            names_an_address_of_this_emulator(&case, &authority);
            assert_ne!(
                authority, *addressed,
                "case {case:?}: a carried host this process does not answer on must not be \
                 announced"
            );
        }
    }
}

/// RULE: an emulator served on no port at all announces the endpoint the request REACHED it at
/// when that endpoint is one of its own, and otherwise the address it is CONFIGURED to serve on
/// — never the host nothing resolves that such a process reports as its base, and never
/// anything the request carried that this process does not answer on.
#[tokio::test]
async fn an_emulator_served_on_no_port_announces_the_endpoint_the_request_reached() {
    const ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/unserved/1700000007";
    // The configured address, resolved the way the service resolves it for a call that
    // reached this process at no endpoint of its own.
    let configured = {
        let parts = http::Request::builder()
            .method("POST")
            .uri(GET_ICE_SERVER_CONFIG)
            .body(())
            .expect("the probe request is well formed")
            .into_parts()
            .0;
        signaling::state::relay_authority(&parts, smithy_server_runtime::UNSERVED_URL_BASE)
    };
    // The rows are the addressings a client of such a process can carry: one of this
    // emulator's own endpoints, its loopback name on the same port, a routable host this
    // process is not bound on, and one of AWS's own hosts — the last two naming no endpoint of
    // this process, which leaves the configured address.
    let addressings = [
        ("127.0.0.1:21443", "localhost:21443".to_string()),
        ("localhost:21443", "localhost:21443".to_string()),
        ("10.0.0.7:8443", configured.clone()),
        ("kinesisvideo.us-east-1.amazonaws.com", configured.clone()),
    ];

    for (addressed, expected) in addressings {
        let (engine, router) = emulator_served_at(None);
        seed_channel(&engine, ARN);

        let (status, answer) = get_ice_server_config(&router, addressed, ARN).await;
        assert_eq!(
            status, 200,
            "case {addressed:?}: expected HTTP 200, got {status} with {answer}"
        );
        let uris = served_uris(addressed, &answer);
        let authority = announced_authority(addressed, &uris);
        assert_eq!(
            authority, expected,
            "case {addressed:?}: expected the relay authority {expected:?}, got {authority:?}"
        );
        names_an_address_of_this_emulator(addressed, &authority);
        assert!(
            !authority.contains("invalid"),
            "case {addressed:?}: the announced relay authority must not name the host an \
             unserved base reports, got {authority:?}"
        );
    }
}

/// One row of the mapped-or-forwarded rule: how the call states where it arrived, the base
/// this process is served at, and the authority every announced relay URI must then name.
struct ReachedRow {
    case: &'static str,
    /// The `Host` the call carries.
    addressed: &'static str,
    /// What a forwarding front end states about the address its own client dialled it at.
    stated: &'static [(&'static str, &'static str)],
    /// The base this process is served at.
    base: &'static str,
    /// The `host:port` every announced relay URI must name.
    expected: &'static str,
    /// The channel the call asks about: its region and name are part of no answer, so they
    /// differ with the rows.
    arn: &'static str,
}

/// RULE, on the class the reported instances belong to: a caller that reached this emulator at
/// an address OTHER than the socket this process reports for itself — a published port mapping
/// it dialled, or a forwarding front end that states where its own client dialled it — is
/// announced THAT address, on every offered relay and on every transport of each, and again on
/// a repeat call inside the issuance's `Ttl` (where the held credentials are re-addressed). A
/// caller that stated no PORT of its own is announced the port this process is SERVED on, the
/// one port of this emulator anything here knows.
///
/// This is the half of the rule a served socket alone cannot show: the socket this process
/// reports is spelled in its own namespace, and announcing it sends such a caller at a port
/// nothing answers on from where it stands.
///
/// The rows differ along how that address reaches the handler (the `Host` the client wrote, a
/// front end's forwarded host carrying the port, the same split across the forwarded host and
/// port fields, a loopback NAME on a mapped port, a forwarded host carrying no port at all) and
/// along the base this process is served at behind it (another port of this host, a name
/// carrying no port).
#[tokio::test]
async fn a_caller_reached_through_a_mapping_or_a_front_end_is_announced_the_address_it_reached() {
    use service_common::data_plane_addressing as addressing;

    // The `Host` the call carries, what a front end states about its own client, the base this
    // process is served at, the authority every announced URI must then name, and the channel.
    let cases: [ReachedRow; 5] = [
        ReachedRow {
            case: "a published port mapping the client dialled",
            addressed: "127.0.0.1:31001",
            stated: &[],
            base: "https://127.0.0.1:35713",
            expected: "localhost:31001",
            arn: "arn:aws:kinesisvideo:us-west-2:123456789012:channel/mapped-port/1700000000",
        },
        ReachedRow {
            case: "a front end stating the address its client dialled it at",
            addressed: "127.0.0.1:35713",
            stated: &[(addressing::FORWARDED_HOST_HEADER, "localhost:8443")],
            base: "https://127.0.0.1:35713",
            expected: "localhost:8443",
            arn: "arn:aws:kinesisvideo:eu-west-1:000000000001:channel/front.door_1/1700000001",
        },
        ReachedRow {
            case: "a front end stating that host and that port in separate fields",
            addressed: "127.0.0.1:35713",
            stated: &[
                (addressing::FORWARDED_HOST_HEADER, "127.0.0.1"),
                (addressing::FORWARDED_PORT_HEADER, "8443"),
            ],
            base: "https://127.0.0.1:35713",
            expected: "localhost:8443",
            arn: "arn:aws:kinesisvideo:ap-southeast-2:999999999999:channel/front-door-split/7",
        },
        ReachedRow {
            case: "a loopback name on a mapped port, served at a base naming no port",
            addressed: "localhost:31002",
            stated: &[],
            base: "https://localhost",
            expected: "localhost:31002",
            arn: "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/mapped-name/1700000002",
        },
        ReachedRow {
            case: "a front end stating a host and no port at all: the port this process is \
                   served on",
            addressed: "127.0.0.1:35713",
            stated: &[(addressing::FORWARDED_HOST_HEADER, "localhost")],
            base: "https://127.0.0.1:35713",
            expected: "localhost:35713",
            arn: "arn:aws:kinesisvideo:ca-central-1:123456789012:channel/front-door-portless/9",
        },
    ];

    for ReachedRow {
        case,
        addressed,
        stated,
        base,
        expected,
        arn,
    } in cases
    {
        let (engine, router) = emulator_served_at(Some(base));
        seed_channel(&engine, arn);

        let (status, answer) =
            get_ice_server_config_stating(&router, addressed, stated, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answer}"
        );

        // EVERY entry of the offered set and every transport of each: a client walks the list
        // and the transports within it, so one wrong authority destroys the whole fallback.
        let uris = served_uris(case, &answer);
        let authority = announced_authority(case, &uris);
        assert_eq!(
            authority, expected,
            "case {case:?}: expected the relay authority {expected:?}, got {authority:?}"
        );
        names_an_address_of_this_emulator(case, &authority);
        assert_ne!(
            authority,
            addressing::url_authority(base),
            "case {case:?}: the socket this process reports for itself is no address this \
             caller can dial, got {authority:?}"
        );
        // The PORT, stated as the rule rather than as this row's literal: the one this call
        // stated it reached this emulator at — a front end's statement, else the `Host` the
        // client wrote — and the port this process is SERVED on for a call that stated none,
        // never the port `https` merely implies while a served port is known.
        let front_end_host = stated
            .iter()
            .find(|(name, _)| *name == addressing::FORWARDED_HOST_HEADER)
            .map(|(_, value)| *value);
        let front_end_port = stated
            .iter()
            .find(|(name, _)| *name == addressing::FORWARDED_PORT_HEADER)
            .and_then(|(_, value)| value.parse::<i32>().ok());
        let stated_port = match front_end_host {
            Some(host) => addressing::addressed_port(Some(host)).or(front_end_port),
            None => addressing::addressed_port(Some(addressed)),
        };
        let served_port = addressing::addressed_port(Some(addressing::url_authority(base)));
        let dialled_port = stated_port
            .or(served_port)
            .unwrap_or(i32::from(addressing::IMPLICIT_HTTPS_PORT));
        assert_eq!(
            addressing::addressed_port(Some(authority.as_str())),
            Some(dialled_port),
            "case {case:?}: expected the relay authority to carry the port this call stated \
             ({stated_port:?}), else the one this process is served on ({served_port:?}), got \
             {authority:?}"
        );

        // The repeat call inside the issuance's lifetime re-addresses the HELD set, so it is
        // answered the same address.
        let (repeat_status, repeated) =
            get_ice_server_config_stating(&router, addressed, stated, arn).await;
        assert_eq!(
            repeat_status, 200,
            "case {case:?}: expected HTTP 200 on the repeat call, got {repeat_status} with \
             {repeated}"
        );
        let repeated_uris = served_uris(case, &repeated);
        assert_eq!(
            repeated_uris, uris,
            "case {case:?}: a repeat call inside the Ttl must announce the same relay URIs"
        );
    }
}

/// RULE, asserted the way a CLIENT reads it: every announced relay URI carries this
/// emulator's own `host` and `port` in the URI's AUTHORITY component, so a reader that knows
/// nothing about TURN — the tree's own reading of which address a URI names
/// (`service_common::data_plane_addressing::announced_uri_authority`, over `host_only` and
/// `addressed_port`) — resolves the address this process answered on out of each one, port
/// included.
///
/// This is what the announced value is FOR: a client hands each URI to an ICE agent, which
/// dials the address it reads out of it. So the rows below assert the host and the port a
/// reader resolves, and that the host is one this emulator answers on, rather than the
/// spelling this service writes.
///
/// The rows span the endpoint's form — a loopback literal with a port, an ephemeral port, a
/// bracketed IPv6 literal, and a name carrying no port of its own (dialled on the port `https`
/// implies) — because the authority a client must read back is the one it reached in every one
/// of them. The channel's region and name differ with the rows and are part of no answer.
#[tokio::test]
async fn a_uri_reader_resolves_this_emulators_host_and_port_from_every_announced_relay_uri() {
    use service_common::data_plane_addressing as addressing;

    // The endpoint the client dials (which is the one this process is served at), the host a
    // reader must resolve, the port it must resolve, and the channel. A loopback endpoint is
    // announced under the name reserved for that interface, whichever of its address literals
    // the client dialled.
    let cases: [(&str, &str, &str, i32, &str); 4] = [
        (
            "the loopback endpoint this process is served at",
            "127.0.0.1:9297",
            "localhost",
            9297,
            "arn:aws:kinesisvideo:us-west-2:123456789012:channel/read-back/1700000000",
        ),
        (
            "an ephemeral port chosen at boot",
            "127.0.0.1:35713",
            "localhost",
            35713,
            "arn:aws:kinesisvideo:eu-west-1:000000000001:channel/read.back_2/1700000001",
        ),
        (
            "a bracketed IPv6 endpoint is announced under the loopback name",
            "[::1]:9443",
            "localhost",
            9443,
            "arn:aws:kinesisvideo:ap-southeast-2:999999999999:channel/read-back-ipv6/7",
        ),
        (
            "an endpoint naming no port is dialled on the port https implies",
            "localhost",
            "localhost",
            i32::from(addressing::IMPLICIT_HTTPS_PORT),
            "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/read-back-implicit/1700000002",
        ),
    ];

    for (case, dialled, expected_host, expected_port, arn) in cases {
        let (engine, router) = emulator_served_at(Some(&format!("https://{dialled}")));
        seed_channel(&engine, arn);

        let (status, answer) = get_ice_server_config(&router, dialled, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answer}"
        );

        let servers = answer["IceServerList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no IceServerList in {answer}"));
        assert_eq!(
            servers.len(),
            signaling::state::OFFERED_RELAYS,
            "case {case:?}: expected one ICE server per offered relay, got {servers:?}"
        );
        for (index, server) in servers.iter().enumerate() {
            let uris = server["Uris"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no Uris in {server}"));
            assert_eq!(
                uris.len(),
                RELAY_TRANSPORTS.len(),
                "case {case:?}: ICE server {index} must offer one URI per transport, got {uris:?}"
            );
            for uri in uris {
                let uri = uri
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: a Uri is not a string"));
                // What a reader does with the value: resolve the authority the URI names, in
                // whichever of the two forms a URI writes one, and read the host and port out
                // of it.
                let authority = addressing::announced_uri_authority(uri);
                assert_ne!(
                    authority, uri,
                    "case {case:?}: the URI {uri:?} must name an authority a reader can resolve, \
                     so it cannot read back as the whole value"
                );
                let host = addressing::host_only(authority);
                assert_eq!(
                    host, expected_host,
                    "case {case:?}: expected the host {expected_host:?} in {uri:?}, got {host:?}"
                );
                let port = addressing::addressed_port(Some(authority));
                assert_eq!(
                    port,
                    Some(expected_port),
                    "case {case:?}: expected the port {expected_port} in {uri:?}, got {port:?}"
                );
                assert!(
                    addressing::host_names_the_bound_interface(host),
                    "case {case:?}: the host read out of {uri:?} must name the interface this \
                     emulator is bound on, got {host:?}"
                );
                assert!(
                    !addressing::addresses_an_aws_endpoint(host),
                    "case {case:?}: the host read out of {uri:?} must name no AWS endpoint, got \
                     {host:?}"
                );
            }
        }
    }
}

/// One row of the spelling rule: how the call states where it arrived, the base this process is
/// served at, and the PORT every announced relay URI must then carry — the host is not a row's
/// to state, because the rule is that it is a NAME whichever spelling the call used.
struct SpellingRow {
    case: &'static str,
    /// The `host[:port]` the client addressed.
    addressed: &'static str,
    /// What a forwarding front end states about the address its own client dialled it at.
    stated: &'static [(&'static str, &'static str)],
    /// The base this process is served at.
    base: &'static str,
    /// The port every announced relay URI must carry.
    port: u16,
    /// The channel the call asks about: its region and name are part of no answer.
    arn: &'static str,
}

/// RULE, on the SPELLING of the announced address: the relay a viewer is handed is reached at
/// the LOOPBACK INTERFACE under the name reserved for it — never written as one of that
/// interface's address literals — because the holder of `IceServer$Uris` dials it with the TURN
/// protocol and not over HTTP: two of the three offered transports are `turns:`, which RFC 7065
/// section 3.2 has the client dial over TLS presenting the URI's host as the name it validates
/// the relay against, and RFC 6066 section 3 admits no address literal as such a name. The two
/// spellings name one interface and every resolver answers that name with it, which is what each
/// row proves by RESOLVING the announced host and finding the loopback interface behind it.
///
/// The rows span what the rule generalises over: the spelling the call reached this process by
/// (the IPv4 loopback literal, the bracketed IPv6 literal, the reserved name itself), the port it
/// reached (the served one, a mapped one, one stated by a front end, none at all), where that
/// statement comes from (the `Host` the client wrote, a front end's host, its host and port in
/// separate fields), and a caller that stated no address of this emulator at all (one of AWS's
/// own hosts, answered the served socket) — on bases served under an IPv4 literal, a bracketed
/// IPv6 literal and a name carrying no port.
#[tokio::test]
async fn every_announced_relay_uri_names_the_loopback_interface_rather_than_its_literal() {
    use service_common::data_plane_addressing as addressing;

    let rows: [SpellingRow; 7] = [
        SpellingRow {
            case: "the IPv4 loopback literal the client dialled",
            addressed: "127.0.0.1:9297",
            stated: &[],
            base: "https://127.0.0.1:9297",
            port: 9297,
            arn: "arn:aws:kinesisvideo:us-west-2:123456789012:channel/spelled-v4/1700000000",
        },
        SpellingRow {
            case: "the bracketed IPv6 loopback literal the client dialled",
            addressed: "[::1]:9297",
            stated: &[],
            base: "https://127.0.0.1:9297",
            port: 9297,
            arn: "arn:aws:kinesisvideo:eu-west-1:000000000001:channel/spelled.v6_1/1700000001",
        },
        SpellingRow {
            case: "the reserved name itself, which is already a name",
            addressed: "localhost:9297",
            stated: &[],
            base: "https://127.0.0.1:9297",
            port: 9297,
            arn: "arn:aws:kinesisvideo:ap-southeast-1:999999999999:channel/spelled-name/42",
        },
        SpellingRow {
            case: "a published port mapping the client dialled by literal",
            addressed: "127.0.0.1:31001",
            stated: &[],
            base: "https://127.0.0.1:35713",
            port: 31001,
            arn: "arn:aws:kinesisvideo:sa-east-1:123456789012:channel/spelled-mapped/1700000002",
        },
        SpellingRow {
            case: "a front end stating its client's literal in separate host and port fields",
            addressed: "127.0.0.1:35713",
            stated: &[
                (addressing::FORWARDED_HOST_HEADER, "127.0.0.1"),
                (addressing::FORWARDED_PORT_HEADER, "8443"),
            ],
            base: "https://127.0.0.1:35713",
            port: 8443,
            arn: "arn:aws:kinesisvideo:ca-central-1:123456789012:channel/spelled-front-door/9",
        },
        SpellingRow {
            case: "a caller that stated no address of this emulator: the served IPv6 socket",
            addressed: "kinesisvideo.eu-central-1.amazonaws.com",
            stated: &[],
            base: "https://[::1]:9443",
            port: 9443,
            arn: "arn:aws:kinesisvideo:eu-central-1:123456789012:channel/spelled-served/17",
        },
        SpellingRow {
            case: "a base served under a name carrying no port, reached at the literal",
            addressed: "127.0.0.1",
            stated: &[],
            base: "https://localhost",
            port: addressing::IMPLICIT_HTTPS_PORT,
            arn: "arn:aws:kinesisvideo:eu-north-1:123456789012:channel/spelled-implicit/1700003",
        },
    ];

    for SpellingRow {
        case,
        addressed,
        stated,
        base,
        port,
        arn,
    } in rows
    {
        let (engine, router) = emulator_served_at(Some(base));
        seed_channel(&engine, arn);

        let (status, answer) = get_ice_server_config_stating(&router, addressed, stated, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answer}"
        );

        // Every entry of the offered set and every transport of each: the whole answer is
        // written in one spelling, so a client walking the list finds no literal behind it.
        let uris = served_uris(case, &answer);
        let authority = announced_authority(case, &uris);
        let host = addressing::host_only(&authority).to_string();
        assert!(
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_err(),
            "case {case:?}: the relay a client dials over TLS must be named, not written as an \
             address literal, got {authority:?} in {uris:?}"
        );
        assert_eq!(
            addressing::addressed_port(Some(authority.as_str())),
            Some(i32::from(port)),
            "case {case:?}: expected the relay authority to carry the port this call reached \
             ({port}), got {authority:?}"
        );

        // What makes the NAME the same socket: a resolver answers it with the interface this
        // process answers on, so the holder of the URI opens its connection there.
        let resolving = authority.clone();
        let resolved: Vec<std::net::SocketAddr> = tokio::task::spawn_blocking(move || {
            use std::net::ToSocketAddrs;
            resolving
                .to_socket_addrs()
                .map(Iterator::collect)
                .unwrap_or_default()
        })
        .await
        .expect("the resolution runs to completion");
        assert!(
            !resolved.is_empty() && resolved.iter().all(|address| address.ip().is_loopback()),
            "case {case:?}: the announced host must resolve to the loopback interface this \
             process answers on, got {resolved:?} for {authority:?}"
        );
        assert!(
            resolved
                .iter()
                .all(|address| address.port() == port),
            "case {case:?}: every address the announced authority resolves to must carry the \
             port this call reached ({port}), got {resolved:?}"
        );

        // A repeat call inside the issuance's lifetime re-addresses the HELD set, so the
        // spelling does not change under a viewer that asks twice.
        let (repeat_status, repeated) =
            get_ice_server_config_stating(&router, addressed, stated, arn).await;
        assert_eq!(
            repeat_status, 200,
            "case {case:?}: expected HTTP 200 on the repeat call, got {repeat_status} with \
             {repeated}"
        );
        assert_eq!(
            served_uris(case, &repeated),
            uris,
            "case {case:?}: a repeat call inside the Ttl must announce the same relay URIs"
        );
    }
}
