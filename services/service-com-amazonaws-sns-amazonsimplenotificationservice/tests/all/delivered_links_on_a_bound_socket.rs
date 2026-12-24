// SPDX-License-Identifier: CC0-1.0

//! The URL members of a delivered notification, read off an emulator that is SERVED ON A REAL
//! SOCKET and dereferenced there by a client holding nothing but the message body.
//!
//! The RULE asserted here: every URL member of the JSON envelope a non-raw `sqs` subscription
//! receives — the `SigningCertURL` a subscriber "retrieve[s] … and extract[s] the public key
//! from" and the `UnsubscribeURL` it may follow, "a URL that you can use to unsubscribe the
//! endpoint from this topic" (Amazon SNS Developer Guide, "Verifying the signatures of Amazon
//! SNS messages" and "Parsing message formats") — names the ONE authority this process ANSWERS
//! ON, whatever address the publishing call stated it had arrived at, and that authority really
//! answers what each member leads to: a credential-less GET of the certificate address serves
//! the PEM, and a credential-less GET of the sibling link performs the unsubscribe it writes.
//!
//! What this suite adds to the in-process cover of the same rule
//! (`announced_authority_is_the_served_socket.rs` over the ports a call can claim,
//! `announced_address_a_client_is_reached_on.rs` over the statements of where it arrived,
//! `signing_certificate_address.rs` over the Regions and document kinds) is the one thing
//! in-process dispatch cannot show: the base the announcement is read off is the socket the
//! OPERATING SYSTEM assigned this process, not a base the test wrote, and the two addresses are
//! dereferenced by writing bytes onto that socket — the hop the consumer of the queue takes
//! after reading the body. A member naming an authority this process does not answer on fails
//! here at the connection rather than at an assertion about text.
//!
//! The rows differ along what the rule generalises over: how the publishing client reaches this
//! process (its own socket by address, the same socket by the loopback NAME the resolver answers
//! with that interface, one of AWS's own endpoint hosts, and a front end re-addressing the call
//! while stating another address as the one its client dialled) and the Region the topic lives
//! in. Every row must announce the bound socket's own authority.
//!
//! The socket this suite binds terminates no TLS, while a served emulator's data port does, so
//! what a row asserts about a member is its AUTHORITY and its PATH; the scheme every announced
//! URL carries is pinned by the suites above.
//!
//! Nothing here waits a span out: every step is a call this suite makes itself.

use std::io::{Read, Write};
use std::net::TcpStream;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::signing_certificate_address::{authorization, built};
use crate::topics_subscriptions_publish::percent_encode;

/// The subscription protocol under test: a queue, whose consumer is a client of this emulator
/// that polls for the document and DIALS what it reads there.
const SQS_PROTOCOL: &str = "sqs";

/// The API version every awsQuery call of this service carries.
const SNS_API_VERSION: &str = "2010-03-31";

/// One answer read back off the socket: the status line's code and the body.
///
/// `pub(crate)` with the helpers below: a sibling suite that drives this same bound socket
/// reads its answers through them rather than opening a second reading of one.
pub(crate) struct Answered {
    pub(crate) status: u16,
    pub(crate) body: String,
}

/// One request written onto the socket this emulator is bound on, with the whole answer read
/// back.
///
/// `connection: close` so the server closes the socket after answering and the read ends on
/// EOF, which needs nothing of the response but its status line and its body.
fn exchange(
    port: u16,
    method: &str,
    target: &str,
    host: &str,
    headers: &[(String, String)],
    body: &str,
) -> Answered {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to the bound port");
    let mut request = format!("{method} {target} HTTP/1.1\r\nhost: {host}\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ));
    stream
        .write_all(request.as_bytes())
        .expect("write the request");
    let mut answered = Vec::new();
    stream
        .read_to_end(&mut answered)
        .expect("read the whole answer");
    let head_end = answered
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "an answer with a head: {:?}",
                String::from_utf8_lossy(&answered)
            )
        });
    let head = String::from_utf8_lossy(&answered[..head_end]).into_owned();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("an answer with a status line: {head:?}"));
    Answered {
        status,
        body: String::from_utf8_lossy(&answered[head_end + 4..]).into_owned(),
    }
}

/// The same, off the runtime's blocking pool so the server task keeps serving meanwhile.
async fn exchanged(
    port: u16,
    method: &str,
    target: &str,
    host: &str,
    headers: Vec<(String, String)>,
    body: &str,
) -> Answered {
    let (method, target, host, body) = (
        method.to_string(),
        target.to_string(),
        host.to_string(),
        body.to_string(),
    );
    tokio::task::spawn_blocking(move || {
        exchange(port, &method, &target, &host, &headers, &body)
    })
    .await
    .expect("the socket exchange runs to completion")
}

/// One SNS awsQuery call written onto the socket as a client that reached this process at
/// `host` and whatever a front end `stated` about where its client dialled, requiring HTTP 200.
pub(crate) async fn sns(
    port: u16,
    case: &str,
    host: &str,
    stated: &[(&str, &str)],
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={SNS_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&percent_encode(value));
    }
    let mut headers = vec![
        (
            "content-type".to_string(),
            "application/x-www-form-urlencoded".to_string(),
        ),
        ("authorization".to_string(), authorization(region, "sns")),
    ];
    headers.extend(
        stated
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    let answered = exchanged(port, "POST", "/", host, headers, &body).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected {action} over the socket to answer HTTP 200, got {} / {}",
        answered.status, answered.body
    );
    answered.body
}

/// One Amazon SQS call written onto the same socket, requiring HTTP 200.
pub(crate) async fn sqs(
    port: u16,
    case: &str,
    host: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let headers = vec![
        (
            "content-type".to_string(),
            "application/x-amz-json-1.0".to_string(),
        ),
        ("x-amz-target".to_string(), format!("AmazonSQS.{operation}")),
        ("authorization".to_string(), authorization(region, "sqs")),
    ];
    let answered = exchanged(port, "POST", "/", host, headers, &body.to_string()).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected {operation} over the socket to answer HTTP 200, got {} / {}",
        answered.status, answered.body
    );
    match answered.body.is_empty() {
        true => Value::Null,
        false => serde_json::from_str(&answered.body).unwrap_or_else(|error| {
            panic!("case {case:?}: {operation} must answer JSON: {error} / {}", answered.body)
        }),
    }
}

/// A credential-less GET of an announced URL, written onto the socket exactly as the holder of
/// that URL dials it: the authority it names as the `Host`, its path and query as the target,
/// and no `Authorization` at all.
pub(crate) async fn followed(port: u16, url: &str) -> Answered {
    let (authority, target) = announced_parts(url);
    exchanged(port, "GET", &target, &authority, Vec::new(), "").await
}

/// The authority and the request target (path and query) of an announced absolute URL, which is
/// how a client addresses it.
pub(crate) fn announced_parts(url: &str) -> (String, String) {
    let without_scheme = url.split_once("://").map_or(url, |(_scheme, rest)| rest);
    match without_scheme.find('/') {
        Some(at) => (
            without_scheme[..at].to_string(),
            without_scheme[at..].to_string(),
        ),
        None => (without_scheme.to_string(), "/".to_string()),
    }
}

/// The text of the first `<tag>…</tag>` element of an awsQuery response.
fn element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("no <{tag}> in {body}"))
        + open.len();
    let end = body[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("no </{tag}> in {body}"));
    body[start..start + end].to_string()
}

/// SNS and Amazon SQS over one engine, SERVED on a socket the operating system assigns: the port
/// it is bound on, the authority it publishes itself at, and the router, which the caller keeps
/// alive for as long as the socket is to answer.
///
/// The base a served emulator publishes for itself is the one the long-lived serve path hands
/// the router when it binds (`EmulatorService::serving_at`), and that path terminates TLS on
/// every listener, so the base is the `https` URL of the port bound here.
pub(crate) async fn served_on_a_socket() -> (u16, String, MultiServiceRouter) {
    let emulator = built(false, None);
    let (endpoint, mut router) = emulator_server::serve_on_ephemeral_port(emulator.router).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("an endpoint with a port, got {endpoint:?}"));
    let served = format!("127.0.0.1:{port}");
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(&format!("https://{served}"))
            .expect("a base URL the router accepts"),
    );
    (port, served, router)
}

/// One row: how the publishing client reaches the bound socket, and in which Region.
struct Row {
    case: &'static str,
    /// The `Host` the publishing calls carry; `None` for the bound socket's own authority.
    host: Option<&'static str>,
    /// What a front end states about the address its client dialled it at, if anything.
    stated: &'static [(&'static str, &'static str)],
    /// The Region the topic lives in, which is the Region the message belongs to.
    region: &'static str,
}

/// The rows differ along the statement of where the call arrived (the socket's own address, the
/// loopback NAME of that same socket, one of AWS's own endpoint hosts, and a front end's account
/// of another address entirely) and along the Region. The port a front-end row states is below
/// the range the operating system assigns a loopback listener (Linux's `ip_local_port_range`,
/// 32768 upwards), so it can never name the socket bound here.
const ROWS: &[Row] = &[
    Row {
        case: "a client that dialled this socket by address",
        host: None,
        stated: &[],
        region: "us-east-1",
    },
    Row {
        case: "a client that dialled this socket by its loopback name",
        host: Some("localhost"),
        stated: &[],
        region: "us-west-2",
    },
    Row {
        case: "a caller that resolves AWS's own endpoint hosts",
        host: Some("sns.eu-central-1.amazonaws.com"),
        stated: &[],
        region: "eu-central-1",
    },
    Row {
        case: "a front end re-addressing the call, stating another address as its client's",
        host: None,
        stated: &[("x-forwarded-host", "127.0.0.1:9463")],
        region: "us-west-2",
    },
];

/// RULE, end to end over a bound socket: both URL members of the envelope delivered into a
/// subscribed queue name the authority this process answers on, and that authority answers what
/// each of them leads to — the certificate a subscriber verifies the notification with, and the
/// unsubscribe the link writes.
#[tokio::test(flavor = "multi_thread")]
async fn both_delivered_links_are_answered_at_the_socket_this_process_is_bound_on() {
    let (port, served, _router) = served_on_a_socket().await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let host = row.host.map_or_else(|| served.clone(), |host| match host {
            // The loopback NAME of this very socket, which a resolver answers with the
            // interface it is bound on.
            "localhost" => format!("localhost:{port}"),
            stated => stated.to_string(),
        });
        let named = format!("bound-socket-links-{index}");

        let topic = element(
            &sns(
                port,
                case,
                &host,
                row.stated,
                region,
                "CreateTopic",
                &[("Name", &named)],
            )
            .await,
            "TopicArn",
        );
        let created = sqs(
            port,
            case,
            &host,
            region,
            "CreateQueue",
            &json!({ "QueueName": named }),
        )
        .await;
        let queue_url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
            .to_string();
        let attributes = sqs(
            port,
            case,
            &host,
            region,
            "GetQueueAttributes",
            &json!({ "QueueUrl": queue_url, "AttributeNames": ["QueueArn"] }),
        )
        .await;
        let queue_arn = attributes["Attributes"]["QueueArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
            .to_string();
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "AllowSns",
                "Effect": "Allow",
                "Principal": { "Service": "sns.amazonaws.com" },
                "Action": "sqs:SendMessage",
                "Resource": &queue_arn,
            }],
        })
        .to_string();
        sqs(
            port,
            case,
            &host,
            region,
            "SetQueueAttributes",
            &json!({ "QueueUrl": queue_url, "Attributes": { "Policy": policy } }),
        )
        .await;

        // A DEFAULT subscription, which is the one that receives the JSON envelope: nothing
        // here asks for raw delivery.
        let subscription = element(
            &sns(
                port,
                case,
                &host,
                row.stated,
                region,
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", SQS_PROTOCOL),
                    ("Endpoint", &queue_arn),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await,
            "SubscriptionArn",
        );
        sns(
            port,
            case,
            &host,
            row.stated,
            region,
            "Publish",
            &[("TopicArn", &topic), ("Message", "a body for one consumer")],
        )
        .await;

        // Read where the consumer reads it: off the queue, as the message body.
        let received = sqs(
            port,
            case,
            &host,
            region,
            "ReceiveMessage",
            &json!({ "QueueUrl": queue_url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            messages.len(),
            1,
            "case {case:?}: expected exactly one delivered message, got {received}"
        );
        let body = messages[0]["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the delivered body must be the JSON envelope: {error} / {body}")
        });

        let certificate_url = envelope["SigningCertURL"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no SigningCertURL in {envelope}"))
            .to_string();
        let unsubscribe_url = envelope["UnsubscribeURL"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no UnsubscribeURL in {envelope}"))
            .to_string();
        for (member, url) in [
            ("SigningCertURL", &certificate_url),
            ("UnsubscribeURL", &unsubscribe_url),
        ] {
            let (authority, _target) = announced_parts(url);
            assert_eq!(
                authority, served,
                "case {case:?}: {member} must name the authority this process answers on \
                 ({served:?}) and no other, got {url:?}"
            );
        }

        // What each member LEADS TO is answered at that authority, fetched the way the holder of
        // the body fetches it: over the socket, with no credential of its own.
        let (_authority, certificate_target) = announced_parts(&certificate_url);
        assert!(
            certificate_target.starts_with("/SimpleNotificationService-")
                && certificate_target.ends_with(".pem"),
            "case {case:?}: the certificate address must name the published certificate file, \
             got {certificate_url:?}"
        );
        let certificate = followed(port, &certificate_url).await;
        assert_eq!(
            (
                certificate.status,
                certificate
                    .body
                    .starts_with("-----BEGIN CERTIFICATE-----")
            ),
            (200, true),
            "case {case:?}: a credential-less fetch of {certificate_url:?} must serve the PEM \
             certificate, got {} / {}",
            certificate.status,
            certificate.body
        );

        assert!(
            unsubscribe_url
                .ends_with(&format!("?Action=Unsubscribe&SubscriptionArn={subscription}")),
            "case {case:?}: the unsubscribe link must write the call that ends this \
             subscription, got {unsubscribe_url:?}"
        );
        let ended = followed(port, &unsubscribe_url).await;
        assert_eq!(
            (ended.status, ended.body.contains("UnsubscribeResponse")),
            (200, true),
            "case {case:?}: following {unsubscribe_url:?} must perform the unsubscribe it \
             writes, got {} / {}",
            ended.status,
            ended.body
        );
        // And it was PERFORMED: the subscription the link named is no longer one of the
        // topic's.
        let listed = sns(
            port,
            case,
            &host,
            row.stated,
            region,
            "ListSubscriptionsByTopic",
            &[("TopicArn", &topic)],
        )
        .await;
        assert!(
            !listed.contains(subscription.as_str()),
            "case {case:?}: the followed link must have ended {subscription:?}, which the topic \
             still lists: {listed}"
        );
    }
}
