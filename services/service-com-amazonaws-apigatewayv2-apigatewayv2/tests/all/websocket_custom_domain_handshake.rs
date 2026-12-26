// SPDX-License-Identifier: CC0-1.0

//! A WEBSOCKET api DIALLED through a CUSTOM DOMAIN NAME: the opening handshake made at the
//! address that record publishes, the frames the connection then carries, and the
//! `@connections` calls that address the connection it opened.
//!
//! The rule these cases assert, one level above the recorded case (one domain name, one api
//! mapping on its root, one WebSocket api, one stage):
//!
//! > A custom domain name publishes an address a client DIALS, and WHAT answers there is the
//! > record's own statement — the api mapping whose key the request's path begins with, or the
//! > routing rule whose conditions it meets, as the record's `RoutingMode` admits — which names
//! > an `{ApiId, Stage}`. When that api is a WEBSOCKET api, an RFC 6455 opening handshake made
//! > at the address is COMPLETED by that stage exactly as the api's own `ApiEndpoint` completes
//! > one: the path is the base path the statement matched rather than a stage name, the
//! > connection it opens is dispatched to the api's routes by its `RouteSelectionExpression`,
//! > and that connection is the connection the `@connections` management API addresses — a
//! > `PostToConnection` to it is DELIVERED over the socket, and once the peer has closed, the
//! > same call answers `410` `GoneException`. A statement that names no WebSocket api of the
//! > account completes no handshake at all, and the record's ROUTING RULES may not name such an
//! > api in the first place: a rule invokes a REST api alone, so the statement that carries a
//! > WebSocket api is the record's api mapping.
//!
//! Nothing here is a value this emulator fills in: every served row reads back the api, the
//! stage and the connection id the SERVING stage reported for the call (`$context`), so a row
//! proves WHICH stage carried the connection rather than merely that something answered.
//!
//! The rows span what the rule generalises over: the statement that names the stage (the root
//! mapping, a one-segment key, the longer of two matching keys, and a path that continues a key's
//! last segment), which api and which stage that statement names, the `Host`
//! the client sends (the domain name a caller pointed at the address, and the address itself),
//! the transport the published address is dialled over (in the clear, and the `wss://` whose TLS
//! that address negotiates in band), and — for what completes NO handshake — a path no statement
//! answers, a `Host` the record does not stand for, and a statement naming a stage with no
//! deployment released to it.
//!
//! The control-plane surface of a domain name and its mappings is `domain_name_lifecycle.rs`'s
//! and `api_mapping_lifecycle.rs`'s; the handshake on the api's OWN socket is
//! `websocket_transport_data_plane.rs`'s and `websocket_tls_transport.rs`'s; the `@connections`
//! answers on that socket are `websocket_endpoint_connections.rs`'s. None is restated here.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

use crate::api_lifecycle::{as_str, call, served_domain_name_authority};
use crate::published_invoke_socket_front_door::request_with_body;
use crate::websocket_handshake_data_plane::CLIENT_KEY;
use crate::websocket_tls_transport::upgrade_to_tls;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::ROUTING_RULE_TARGET_PROTOCOL;

/// The status a completed opening handshake carries (RFC 6455 §4.1).
const SWITCHING_PROTOCOLS: u16 = 101;

/// The status this emulator's own endpoint answers a handshake it cannot switch itself: the
/// temporary redirect of RFC 9110 §15.4.8, which names another address for this request and
/// "does not allow the method to be changed", so the client re-makes the same `GET` there.
const SWITCH_ADDRESS: u16 = 307;

/// The status and sentence the front door of a custom domain name turns a request away with
/// when no statement of the record answers its path: the refusal API Gateway answers a request
/// that reaches no api of the account with.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The status a request whose `Host` is not a name this address stands for is answered with:
/// the address stands for ONE record, and a request naming another authority reached a server
/// unwilling to answer for it (RFC 9110 §15.5.22).
const MISDIRECTED: u16 = 421;

/// The `@connections` answers: `200` for a payload delivered to a live connection, and the
/// modelled `GoneException` (`@httpError(410)`) for one the peer has closed.
const DELIVERED: u16 = 200;
const GONE: u16 = 410;
const GONE_SHAPE: &str = "GoneException";

/// The field a restJson1 client resolves an error SHAPE from.
const ERROR_TYPE_FIELD: &str = "x-amzn-errortype";

/// How long a case waits for a condition it must reach — the handshake's answer, the frame the
/// serving route owes, the connection's end becoming visible to the management API. Generous,
/// so a loaded machine still reaches it; nothing here reads the clock or asserts on elapsed
/// time, and no case's outcome depends on how fast the host runs.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);
const REPLY_DEADLINE: Duration = Duration::from_secs(120);

/// How often a case LOOKS AGAIN for a condition that another task settles (the peer's close
/// reaching the connection registry). A poll interval, never a bound on the behaviour.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The expression AWS documents for a WebSocket api whose messages carry an `action` property.
const ACTION_SELECTION_EXPRESSION: &str = "$request.body.action";

/// The region the ACM certificate the record names lives in, which is the region every control
/// call below is signed for (`crate::api_lifecycle::REGION`).
const CERTIFICATE_ARN: &str =
    "arn:aws:acm:eu-west-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// An emulator serving this service's control plane, its WEBSOCKET data plane's own sockets AND
/// the `@connections` management API over ONE engine — which is how a connection a socket of
/// this service carries is the connection that API addresses — plus the engine itself, because
/// the socket a domain name is served on is read there
/// (`crate::api_lifecycle::served_domain_name_authority`).
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_apigatewaymanagementapi_apigatewaymanagementapi::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Create one resource and answer what the create reported.
async fn created(emulator: &MultiServiceRouter, case: &str, uri: &str, body: Value) -> Value {
    let (status, answer) = call(emulator, "POST", uri, Some(body)).await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: POST {uri} must be answered a success, got {status} {answer}"
    );
    answer
}

/// Create a WEBSOCKET api whose `$default` route is TWO-WAY over a loopback integration that
/// renders the CALL's own `$context` — the api, the stage and the connection — and release a
/// deployment of it to `stage`. Answers the `ApiId`.
///
/// The api holds NO `$connect` route: there is then nothing to refuse the connection request
/// and no backend in front of it, so what a row asserts is the ADDRESSING that reached the
/// stage. What may decide a connection request is `websocket_connect_mock_integration.rs`'s.
async fn given_websocket_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    stage: &str,
) -> String {
    let api = created(
        emulator,
        case,
        "/v2/apis",
        json!({
            "name": name,
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": ACTION_SELECTION_EXPRESSION
        }),
    )
    .await;
    let api_id = as_str(&api, "apiId");
    let integration = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/integrations"),
        json!({
            "integrationType": "MOCK",
            "requestTemplates": { "$default": "{\"statusCode\": 200}" }
        }),
    )
    .await;
    let integration_id = as_str(&integration, "integrationId");
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/integrations/{integration_id}/integrationresponses"),
        json!({
            "integrationResponseKey": "/2\\d\\d/",
            "responseTemplates": {
                "$default": "{\"api\":\"$context.apiId\",\"stage\":\"$context.stage\",\
                              \"connection\":\"$context.connectionId\"}"
            }
        }),
    )
    .await;
    let route = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/routes"),
        json!({
            "routeKey": "$default",
            "target": format!("integrations/{integration_id}")
        }),
    )
    .await;
    let route_id = as_str(&route, "routeId");
    // "To define a two-way route, create a route response": without one the route answers the
    // client nothing, and these rows read the stage's own report back.
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/routes/{route_id}/routeresponses"),
        json!({ "routeResponseKey": "$default" }),
    )
    .await;
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/stages"),
        json!({ "stageName": stage }),
    )
    .await;
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/deployments"),
        json!({ "stageName": stage }),
    )
    .await;
    api_id
}

/// Create the custom domain name, under the certificate a caller issued for it, and answer the
/// `host:port` this emulator serves that name at — the socket the published
/// `ApiGatewayDomainName` stands for, which is what a client in this process dials.
async fn given_domain_name(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    domain: &str,
    routing_mode: Option<&str>,
) -> String {
    let mut request = json!({
        "domainName": domain,
        "domainNameConfigurations": [{ "certificateArn": CERTIFICATE_ARN }]
    });
    if let Some(mode) = routing_mode {
        request["routingMode"] = json!(mode);
    }
    created(emulator, case, "/v2/domainnames", request).await;
    served_domain_name_authority(engine, domain)
}

/// Map `api`'s `stage` onto `key` of the domain name — the statement a request's path is read
/// against.
async fn given_mapping(
    emulator: &MultiServiceRouter,
    case: &str,
    domain: &str,
    api: &str,
    stage: &str,
    key: Option<&str>,
) {
    let mut request = json!({ "apiId": api, "stage": stage });
    if let Some(key) = key {
        request["apiMappingKey"] = json!(key);
    }
    created(
        emulator,
        case,
        &format!("/v2/domainnames/{domain}/apimappings"),
        request,
    )
    .await;
}

/// Ask for a ROUTING RULE of the domain name serving `base_path` with `api`'s `stage` — the
/// other statement a record's `RoutingMode` can admit — and answer `(status, body)` without
/// asserting the outcome: a rule may invoke a REST api alone, so one naming an api of THIS
/// service's protocols is refused (see
/// [`a_routing_rule_of_the_record_may_not_name_a_websocket_api`]).
async fn routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    api: &str,
    stage: &str,
    base_path: &str,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/routingrules"),
        Some(json!({
            "priority": 1,
            "conditions": [{ "matchBasePaths": { "anyOf": [base_path] } }],
            "actions": [{ "invokeApi": { "apiId": api, "stage": stage } }]
        })),
    )
    .await
}

/// The port of a published `host:port`, having checked it is the loopback address the core
/// binds on — so a case dials this machine's own listener and nothing else.
fn loopback_port(case: &str, authority: &str) -> u16 {
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a host:port, got {authority:?}"));
    assert_eq!(
        host, "127.0.0.1",
        "case {case:?}: a case dials only the emulator's own loopback listener, got \
         {authority:?}"
    );
    port.parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a port, got {authority:?}"))
}

/// How a row dials the ONE address a custom domain name publishes: in the clear, as a client
/// that does not verify a self-signed certificate does, and with the TLS that address
/// negotiates in band, which is what a `wss://` client of the record's own name completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Plaintext,
    Tls,
}

/// The socket a client holds once the handshake completed, over whichever transport it dialled.
///
/// Both streams are boxed: they differ in size by more than a kilobyte, and a case holds one of
/// them across every frame it exchanges.
enum Dialled {
    Plaintext(Box<tokio_tungstenite::WebSocketStream<TcpStream>>),
    Tls(Box<tokio_tungstenite::WebSocketStream<crate::websocket_tls_transport::ClientStream>>),
}

impl Dialled {
    /// Send one message and read the frame the api answers it with.
    async fn exchanged(&mut self, case: &str, message: &str) -> String {
        let frame = Message::Text(message.to_string().into());
        let answered = match self {
            Self::Plaintext(socket) => {
                socket.send(frame).await.unwrap_or_else(|error| {
                    panic!("case {case:?}: the frame must be sent, got {error}")
                });
                tokio::time::timeout(REPLY_DEADLINE, socket.next()).await
            }
            Self::Tls(socket) => {
                socket.send(frame).await.unwrap_or_else(|error| {
                    panic!("case {case:?}: the frame must be sent, got {error}")
                });
                tokio::time::timeout(REPLY_DEADLINE, socket.next()).await
            }
        };
        match answered {
            Ok(Some(Ok(Message::Text(text)))) => text.as_str().to_string(),
            other => panic!(
                "case {case:?}: expected the serving route's reply as a text frame, got {other:?}"
            ),
        }
    }

    /// Read the next frame the api WRITES, without sending one of its own — what a client holds
    /// while it waits for a payload a backend posts to it — or nothing when the api wrote none
    /// inside [`REPLY_DEADLINE`].
    async fn received(&mut self, case: &str) -> Option<String> {
        let answered = match self {
            Self::Plaintext(socket) => tokio::time::timeout(REPLY_DEADLINE, socket.next()).await,
            Self::Tls(socket) => tokio::time::timeout(REPLY_DEADLINE, socket.next()).await,
        };
        match answered {
            Ok(Some(Ok(Message::Text(text)))) => Some(text.as_str().to_string()),
            Err(_elapsed) => None,
            other => panic!("case {case:?}: expected a text frame from the api, got {other:?}"),
        }
    }

    /// Close the connection as a peer that is finished does, and consume what the api writes
    /// back, so the close is on the wire before the case looks for its effect.
    async fn closed(mut self) {
        match &mut self {
            Self::Plaintext(socket) => {
                let _ = SinkExt::close(socket.as_mut()).await;
                while let Ok(Some(Ok(_frame))) =
                    tokio::time::timeout(ANSWER_DEADLINE, socket.next()).await
                {}
            }
            Self::Tls(socket) => {
                let _ = SinkExt::close(socket.as_mut()).await;
                while let Ok(Some(Ok(_frame))) =
                    tokio::time::timeout(ANSWER_DEADLINE, socket.next()).await
                {}
            }
        }
    }
}

/// Open an RFC 6455 handshake at `path` of the published address, stating `host` as the
/// authority — the record's own name, or the address itself — and answer the established socket
/// or the status the refusal carried.
async fn handshake(
    case: &str,
    authority: &str,
    host: &str,
    path: &str,
    transport: Transport,
) -> Result<Dialled, u16> {
    let port = loopback_port(case, authority);
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the published address {authority:?} must accept a connection, \
                 got {error}"
            )
        });
    // The URL carries the authority the client STATES, which is what it sends as `Host`; the
    // connection itself was opened to the loopback address above.
    let url = match transport {
        Transport::Plaintext => format!("ws://{host}{path}"),
        Transport::Tls => format!("wss://{host}{path}"),
    };
    let opened = match transport {
        Transport::Plaintext => tokio::time::timeout(
            ANSWER_DEADLINE,
            tokio_tungstenite::client_async(&url, stream),
        )
        .await
        .map(|opened| {
            opened.map(|(socket, response)| (Dialled::Plaintext(Box::new(socket)), response))
        }),
        Transport::Tls => {
            let tls = upgrade_to_tls(stream).await;
            tokio::time::timeout(
                ANSWER_DEADLINE,
                tokio_tungstenite::client_async(&url, tls),
            )
            .await
            .map(|opened| {
                opened.map(|(socket, response)| (Dialled::Tls(Box::new(socket)), response))
            })
        }
    };
    let opened = opened
        .unwrap_or_else(|_| panic!("case {case:?}: the handshake at {url:?} must be answered"));
    match opened {
        Ok((socket, response)) => {
            assert_eq!(
                response.status().as_u16(),
                SWITCHING_PROTOCOLS,
                "case {case:?}: a completed handshake at {url:?} must answer \
                 {SWITCHING_PROTOCOLS}"
            );
            Ok(socket)
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            Err(response.status().as_u16())
        }
        Err(error) => {
            panic!("case {case:?}: the handshake at {url:?} failed before any answer: {error}")
        }
    }
}

/// One ORDINARY HTTP request made at the published address, as a client of the record's own
/// name makes it: the `@connections` calls a backend configured with that record's callback URL
/// makes (the mapped base path, then the modelled `/@connections/{id}` binding), and any other
/// path of the record. Signed as a data-plane caller signs one.
async fn http_call(
    case: &str,
    authority: &str,
    host: &str,
    method: &str,
    path: &str,
    body: &str,
) -> crate::published_invoke_socket_front_door::Answered {
    request_with_body(
        case,
        authority,
        method,
        path,
        host,
        &[(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDTESTAPIGWV2/20261209/eu-west-1/execute-api/aws4_request, \
             SignedHeaders=host, Signature=0",
        )],
        body,
    )
    .await
}

/// What the serving stage reported for one call of the connection: the api, the stage and the
/// connection id out of its own `$context`.
fn reported(case: &str, frame: &str) -> (String, String, String) {
    let document: Value = serde_json::from_str(frame)
        .unwrap_or_else(|_| panic!("case {case:?}: expected the stage's own report, got {frame:?}"));
    let member = |name: &str| {
        document
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    (member("api"), member("stage"), member("connection"))
}

/// One row: the path a client dials on the domain name, and the api and stage whose statement
/// must answer it.
struct Row {
    case: &'static str,
    path: &'static str,
    /// Which of the two apis answered, and the stage it answered under.
    served: (Api, &'static str),
}

/// Which of the apis a row's answer must come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Api {
    /// The api the ROOT mapping names, on its own stage.
    Root,
    /// The api the KEYED mappings name, on another stage.
    Keyed,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_handshake_dialled_at_a_custom_domain_name_is_completed_by_the_statements_stage() {
    let case = "two WebSocket apis mapped onto one custom domain name";
    let (emulator, engine) = emulator();
    let root_api = given_websocket_api(&emulator, case, "custom-domain-root", "prod").await;
    let keyed_api = given_websocket_api(&emulator, case, "custom-domain-keyed", "live").await;
    let domain = "ws.api.example.com";
    let authority = given_domain_name(&emulator, &engine, case, domain, None).await;
    given_mapping(&emulator, case, domain, &root_api, "prod", None).await;
    given_mapping(&emulator, case, domain, &keyed_api, "live", Some("shop")).await;
    given_mapping(&emulator, case, domain, &keyed_api, "live", Some("shop/eu")).await;

    let rows = [
        Row {
            case: "the record's own root, which the root mapping answers",
            path: "/",
            served: (Api::Root, "prod"),
        },
        Row {
            case: "a path no key claims falls to the root mapping",
            path: "/items",
            served: (Api::Root, "prod"),
        },
        Row {
            case: "a one-segment key",
            path: "/shop",
            served: (Api::Keyed, "live"),
        },
        Row {
            case: "the longer of two matching keys",
            path: "/shop/eu",
            served: (Api::Keyed, "live"),
        },
        Row {
            case: "a segment that continues a key is answered by that key's mapping",
            path: "/shopping",
            served: (Api::Keyed, "live"),
        },
    ];

    for row in rows {
        let (api, stage) = row.served;
        let expected_api = match api {
            Api::Root => root_api.clone(),
            Api::Keyed => keyed_api.clone(),
        };
        // Under BOTH authorities a client of the published address states, and over both
        // transports that one address serves: the name a caller pointed at it (dialled
        // `wss://`, as a client of the record's own name does) and the address itself.
        for (host, transport) in [
            (domain, Transport::Tls),
            (authority.as_str(), Transport::Plaintext),
        ] {
            let case = format!("{} under Host {host:?} ({transport:?})", row.case);
            let mut socket = handshake(&case, &authority, host, row.path, transport)
                .await
                .unwrap_or_else(|status| {
                    panic!(
                        "case {case:?}: the statement names a deployed WebSocket stage, so the \
                         handshake must complete; it was refused {status}"
                    )
                });
            let frame = socket.exchanged(&case, "{\"action\":\"report\"}").await;
            let (served_api, served_stage, connection) = reported(&case, &frame);
            assert_eq!(
                (served_api.as_str(), served_stage.as_str()),
                (expected_api.as_str(), stage),
                "case {case:?}: expected the connection to be carried by {expected_api}/{stage}, \
                 got {frame:?}"
            );
            assert!(
                !connection.is_empty(),
                "case {case:?}: the stage must report the connection it carries, got {frame:?}"
            );
            socket.closed().await;
        }
    }
}

/// RULE: the ROUTING RULES of a custom domain name invoke a REST api alone, so a rule naming a
/// WebSocket api of this service is refused with the fixed sentence and the record stores none —
/// a record in `ROUTING_RULE_ONLY` therefore completes no handshake at all, since the one
/// statement its mode admits may not name such an api. The statement that DOES carry a WebSocket
/// api is the record's api mapping, which the rows above drive.
#[tokio::test(flavor = "multi_thread")]
async fn a_routing_rule_of_the_record_may_not_name_a_websocket_api() {
    let case = "a WebSocket api named by a routing rule of a custom domain name";
    let (emulator, engine) = emulator();
    let api_id = given_websocket_api(&emulator, case, "custom-domain-rule", "beta").await;
    let domain = "rules.api.example.com";
    let authority =
        given_domain_name(&emulator, &engine, case, domain, Some("ROUTING_RULE_ONLY")).await;

    let (status, refused) = routing_rule(&emulator, domain, &api_id, "beta", "socket").await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from CreateRoutingRule naming a WebSocket api, got \
         {status} {refused}"
    );
    assert_eq!(
        refused.get("message").and_then(Value::as_str),
        Some(ROUTING_RULE_TARGET_PROTOCOL),
        "case {case:?}: expected the fixed protocol-type sentence, got {refused}"
    );

    // Nothing was stored, so the record states nothing at all — and a handshake at the path the
    // refused rule named completes no handshake.
    let (status, listed) = call(
        &emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules"),
        None,
    )
    .await;
    assert_eq!(
        (status, listed.get("routingRules")),
        (200, Some(&json!([]))),
        "case {case:?}: expected the record to hold no routing rule, got {status} {listed}"
    );
    let refused = handshake(case, &authority, domain, "/socket", Transport::Plaintext).await;
    assert_eq!(
        refused.err(),
        Some(FORBIDDEN),
        "case {case:?}: a record whose only admitted statement was refused must complete no \
         handshake"
    );
}

/// RULE: the connection a handshake at a custom domain name opened is the connection the
/// `@connections` management API addresses — a `PostToConnection` to it is delivered over that
/// socket, and once the peer has closed, the same call answers the modelled `GoneException`.
#[tokio::test(flavor = "multi_thread")]
async fn the_connection_opened_through_a_custom_domain_name_is_the_one_connections_addresses() {
    let case = "a payload posted to a connection opened through a custom domain name";
    let (emulator, engine) = emulator();
    let api_id = given_websocket_api(&emulator, case, "custom-domain-push", "prod").await;
    let domain = "push.api.example.com";
    let authority = given_domain_name(&emulator, &engine, case, domain, None).await;
    given_mapping(&emulator, case, domain, &api_id, "prod", Some("ws")).await;

    let mut socket = handshake(case, &authority, domain, "/ws", Transport::Plaintext)
        .await
        .unwrap_or_else(|status| {
            panic!("case {case:?}: the mapped stage must complete the handshake, got {status}")
        });
    // The id the serving stage reports for the connection is the id a backend addresses it by.
    let frame = socket.exchanged(case, "{\"action\":\"report\"}").await;
    let (_api, _stage, connection) = reported(case, &frame);
    assert!(
        !connection.is_empty(),
        "case {case:?}: the stage must report the connection it carries, got {frame:?}"
    );
    let encoded = crate::path_label::addressed(&connection);
    let path = format!("/ws/@connections/{encoded}");

    // The payload a backend posts through the record's own address is DELIVERED to the client
    // over the socket that handshake established.
    let payload = "through-the-custom-domain";
    let answered = http_call(case, &authority, domain, "POST", &path, payload).await;
    assert_eq!(
        answered.status, DELIVERED,
        "case {case:?}: expected {DELIVERED} for a payload posted to a live connection, got \
         {answered:?}"
    );
    // The push is carried by ANOTHER task, so the case READS this socket until the payload
    // arrives rather than sending a frame of its own and relying on the order the two writes
    // land in: nothing but what the backend posted is written on it from here, so the frame the
    // case is waiting for is the condition it waits for and not a count of looks.
    let deadline = std::time::Instant::now() + ANSWER_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    let read = loop {
        match socket.received(case).await {
            Some(frame) if frame == payload => break frame,
            Some(frame) => seen.push(frame),
            None => break String::new(),
        }
        if std::time::Instant::now() >= deadline {
            break String::new();
        }
    };
    assert_eq!(
        read, payload,
        "case {case:?}: expected the posted payload to arrive over the socket, got {seen:?}"
    );

    // Once the PEER has closed, the connection no longer exists: the same call answers the
    // modelled `GoneException`. The close is carried by another task, so the case looks again
    // until the registry has seen it rather than waiting a fixed time.
    socket.closed().await;
    let deadline = std::time::Instant::now() + ANSWER_DEADLINE;
    let mut answered = http_call(case, &authority, domain, "POST", &path, payload).await;
    while answered.status != GONE && std::time::Instant::now() < deadline {
        tokio::time::sleep(POLL_INTERVAL).await;
        answered = http_call(case, &authority, domain, "POST", &path, payload).await;
    }
    assert_eq!(
        answered.status, GONE,
        "case {case:?}: expected {GONE} once the peer has closed, got {answered:?}"
    );
    assert_eq!(
        answered.field(ERROR_TYPE_FIELD),
        Some(GONE_SHAPE),
        "case {case:?}: expected the modelled error shape in {ERROR_TYPE_FIELD}, got {answered:?}"
    );
}

/// RULE: a client that cannot reach the record's own address — one configured with this
/// emulator's single endpoint, which is the only address it resolves — states the custom domain
/// name as the `Host` of its handshake there, and is answered the ADDRESS that completes it:
/// the socket the record is served at, carrying the path and the query the client wrote. A
/// client that follows that field holds a real session on the stage the record's statement
/// names.
///
/// Why an address and not the `101`: this emulator's front door serves one BUFFERED request per
/// call and can switch no connection to another protocol, which is the same reason a handshake
/// addressed to the api's own endpoint there is answered an address
/// (`websocket_handshake_switches_to_the_apis_socket`, which owns that half of the rule).
///
/// The rows span the statement that answers (the mapping carrying no key, at the record's root,
/// and a keyed one) and the query string the client carried (none, and one parameter).
#[tokio::test(flavor = "multi_thread")]
async fn a_handshake_at_this_emulators_endpoint_under_the_name_is_sent_to_the_records_socket() {
    let case = "a WebSocket api dialled through a custom domain name at this emulator's endpoint";
    let (emulator, engine) = emulator();
    let api_id = given_websocket_api(&emulator, case, "custom-domain-front-door", "prod").await;
    let domain = "front.api.example.com";
    let authority = given_domain_name(&emulator, &engine, case, domain, None).await;
    given_mapping(&emulator, case, domain, &api_id, "prod", None).await;
    given_mapping(&emulator, case, domain, &api_id, "prod", Some("ws")).await;

    // (case, the path the client asks the name for, the query it carries)
    let rows: [(&str, &str, &str); 3] = [
        ("the mapping carrying no key, at the record's root", "/", ""),
        ("a keyed mapping", "/ws", ""),
        ("a keyed mapping with a query string", "/ws", "token=abc"),
    ];
    for (row, path, query) in rows {
        let asked = if query.is_empty() {
            path.to_string()
        } else {
            format!("{path}?{query}")
        };
        let answered = crate::websocket_handshake_data_plane::send(
            &emulator,
            domain,
            "GET",
            &asked,
            &[
                ("connection", "Upgrade"),
                ("upgrade", "websocket"),
                ("sec-websocket-key", CLIENT_KEY),
                ("sec-websocket-version", "13"),
            ],
        )
        .await;
        assert_eq!(
            answered.status, SWITCH_ADDRESS,
            "case {row:?}: expected {SWITCH_ADDRESS} naming the socket that completes the \
             handshake, got {}",
            answered.summary()
        );
        let owed = if query.is_empty() {
            format!("wss://{authority}{path}")
        } else {
            format!("wss://{authority}{path}?{query}")
        };
        assert_eq!(
            answered.location.as_deref(),
            Some(owed.as_str()),
            "case {row:?}: expected the address of the record's own socket {owed:?}, got {}",
            answered.summary()
        );
        // And FOLLOWING that address is a real session on the stage the record's statement
        // names, which is what a client library that honours the redirect statuses does.
        let mut socket = handshake(row, &authority, &authority, &asked, Transport::Plaintext)
            .await
            .unwrap_or_else(|status| {
                panic!("case {row:?}: the address a client is sent to must complete the \
                        handshake, got {status}")
            });
        let frame = socket.exchanged(row, "{\"action\":\"report\"}").await;
        let (served_api, served_stage, connection) = reported(row, &frame);
        assert_eq!(
            (served_api.as_str(), served_stage.as_str()),
            (api_id.as_str(), "prod"),
            "case {row:?}: expected the statement's own api and stage to carry the session, \
             got {frame:?}"
        );
        assert!(
            !connection.is_empty(),
            "case {row:?}: the stage must report the connection it carries, got {frame:?}"
        );
        socket.closed().await;
    }
}

/// RULE: an address that answers no DEPLOYED WebSocket stage for the request completes NO
/// handshake — and the request is then answered as the HTTP half of that address answers it.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_names_no_deployed_websocket_stage_completes_no_handshake() {
    let case = "a custom domain name whose statement names no deployed WebSocket stage";
    let (emulator, engine) = emulator();
    let api_id = given_websocket_api(&emulator, case, "custom-domain-refusals", "prod").await;
    // A second stage of the same api with NO deployment released to it: an `execute-api`
    // endpoint serves a stage of an api it holds whose deployment has been released, and a
    // statement naming any other stage names an endpoint that serves nothing.
    created(
        &emulator,
        case,
        &format!("/v2/apis/{api_id}/stages"),
        json!({ "stageName": "cold" }),
    )
    .await;
    let domain = "mixed.api.example.com";
    let authority = given_domain_name(&emulator, &engine, case, domain, None).await;
    given_mapping(&emulator, case, domain, &api_id, "prod", Some("socket")).await;
    given_mapping(&emulator, case, domain, &api_id, "cold", Some("cold")).await;

    // A path no statement of the record answers reaches no api of the account.
    let refused = handshake(case, &authority, domain, "/nowhere", Transport::Plaintext).await;
    assert_eq!(
        refused.err(),
        Some(FORBIDDEN),
        "case {case:?}: a path no statement answers must complete no handshake"
    );
    // And the HTTP half of the same address words that refusal the way the gateway does.
    let answered = http_call(case, &authority, domain, "GET", "/nowhere", "").await;
    assert_eq!(
        (answered.status, answered.message().as_str()),
        (FORBIDDEN, FORBIDDEN_MESSAGE),
        "case {case:?}: expected the gateway's own refusal for a path no statement answers, got \
         {answered:?}"
    );

    // A `Host` this address does not stand for is answered for none of the account's records.
    for host in ["other.api.example.com", "evil-mixed.api.example.com"] {
        let refused = handshake(case, &authority, host, "/socket", Transport::Plaintext).await;
        assert_eq!(
            refused.err(),
            Some(MISDIRECTED),
            "case {case:?}: a Host {host:?} this address does not stand for must complete no \
             handshake"
        );
    }

    // A statement naming a stage with no deployment released to it names an endpoint that
    // serves nothing, so the handshake is refused rather than completed.
    let refused = handshake(case, &authority, domain, "/cold", Transport::Plaintext).await;
    assert_eq!(
        refused.err(),
        Some(FORBIDDEN),
        "case {case:?}: an undeployed stage completes no handshake"
    );

    // While the statement that DOES name a deployed WebSocket stage goes on completing one.
    let socket = handshake(case, &authority, domain, "/socket", Transport::Plaintext)
        .await
        .unwrap_or_else(|status| {
            panic!("case {case:?}: the mapped WebSocket stage must still upgrade, got {status}")
        });
    socket.closed().await;
}
