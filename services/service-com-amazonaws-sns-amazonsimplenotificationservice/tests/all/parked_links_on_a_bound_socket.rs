// SPDX-License-Identifier: CC0-1.0

//! The URL members of a notification whose delivery could NOT be made, read off the DEAD-LETTER
//! QUEUE it was parked in and dereferenced on the socket this process is bound on.
//!
//! The RULE asserted here is the one `delivered_links_on_a_bound_socket.rs` asserts for a
//! delivery that WAS made, applied where the document ends up somewhere else: every URL member
//! of a document this service leaves for somebody to read names the authority THAT READER
//! reaches this process at, and that authority answers what the member leads to. "RedrivePolicy
//! – When specified, sends undeliverable messages to the specified Amazon SQS dead-letter queue.
//! Messages that can't be delivered due to client errors (for example, when the subscribed
//! endpoint is unreachable) […] are held in the dead-letter queue for further analysis or
//! reprocessing" (`SetSubscriptionAttributesInput$AttributeName`) — so a held copy is read off a
//! QUEUE, by a consumer that polls for it and DIALS what it reads there, and never by the
//! endpoint the delivery was owed to, which is the one that did not take it. A copy addressed to
//! that endpoint would announce the certificate on the default `https` port, which is the form
//! an endpoint resolved INSIDE this process is handed and not an address a client on this
//! machine can open a connection to.
//!
//! The rows differ along what the rule generalises over: the kind of subscriber whose delivery
//! failed — a FUNCTION, whose POST would have been resolved inside this process, and a QUEUE,
//! whose send is made to another service of this emulator — the Region the topic lives in, and
//! the form of the published message (plain, and published as a structure of per-protocol
//! branches, where the held copy carries that subscriber's own branch).
//!
//! Nothing here waits a span out: the park happens on the publishing call itself, so the look
//! for the held copy is answered the moment it is there and its ceiling is only a bound on a
//! test that would otherwise never end.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::delivered_links_on_a_bound_socket::{
    announced_parts, followed, served_on_a_socket, sns, sqs,
};
use crate::signing_certificate_address::element;

/// The account every ARN written here carries, which is the one this emulator answers for.
const ACCOUNT: &str = "000000000000";

/// How long the look for the held copy may go on before the test gives up rather than hang.
/// Generous on purpose: nothing about the assertion depends on how fast the host runs, because
/// the copy is parked by the publishing call that precedes the look.
const HELD_BUDGET: Duration = Duration::from_secs(60);

/// How long the look waits before asking again.
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// The kind of subscriber whose delivery failed, which is what decides which of the fan-out's
/// composers rendered the copy that was parked.
#[derive(Clone, Copy)]
enum Undeliverable {
    /// A subscribed FUNCTION whose endpoint names no function, so the invocation cannot be
    /// made. Its own delivery would have been resolved inside this process.
    Function,
    /// A subscribed QUEUE whose own policy grants this service nothing, so the send cannot be
    /// made.
    Queue,
}

/// One row: the subscriber whose delivery fails, the Region, and what is published.
struct Row {
    case: &'static str,
    undeliverable: Undeliverable,
    /// The Region the topic lives in, which is the Region the message belongs to.
    region: &'static str,
    /// The `Publish` parameters beside the topic.
    params: &'static [(&'static str, &'static str)],
    /// The `Message` the held notification must carry — the body this subscription's own
    /// protocol receives.
    body: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a function subscription whose endpoint names no function",
        undeliverable: Undeliverable::Function,
        region: "us-east-1",
        params: &[("Message", "a body no function took")],
        body: "a body no function took",
    },
    Row {
        // "You can define other top-level keys that define the message you want to send to a
        // specific transport protocol" (`PublishInput$MessageStructure`): the body this
        // subscription would have received is the `lambda` branch, so that is the body held.
        case: "a function subscription in another Region, published as per-protocol branches",
        undeliverable: Undeliverable::Function,
        region: "eu-central-1",
        params: &[
            (
                "Message",
                "{\"default\":\"the default branch\",\"lambda\":\"the lambda branch\"}",
            ),
            ("MessageStructure", "json"),
        ],
        body: "the lambda branch",
    },
    Row {
        case: "a queue subscription whose queue grants this service nothing",
        undeliverable: Undeliverable::Queue,
        region: "us-west-2",
        params: &[("Message", "a body no queue took")],
        body: "a body no queue took",
    },
];

/// A queue called `name` over the bound socket: its url and its ARN. `writable_by_sns` carries
/// the policy that lets this service deliver to it — which a DEAD-LETTER queue needs and an
/// endpoint whose delivery must FAIL is denied.
async fn given_queue(
    port: u16,
    case: &str,
    host: &str,
    region: &str,
    name: &str,
    writable_by_sns: bool,
) -> (String, String) {
    let created = sqs(
        port,
        case,
        host,
        region,
        "CreateQueue",
        &json!({ "QueueName": name }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        port,
        case,
        host,
        region,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    if writable_by_sns {
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "AllowSns",
                "Effect": "Allow",
                "Principal": { "Service": "sns.amazonaws.com" },
                "Action": "sqs:SendMessage",
                "Resource": &arn,
            }],
        })
        .to_string();
        sqs(
            port,
            case,
            host,
            region,
            "SetQueueAttributes",
            &json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
        )
        .await;
    }
    (url, arn)
}

/// The bodies waiting on the queue at `url`, looked for until there is one — the copy is parked
/// by the publishing call, so this is answered as soon as it is asked, and the deadline only
/// keeps a test from running forever.
async fn held(port: u16, case: &str, host: &str, region: &str, url: &str) -> Vec<String> {
    let deadline = Instant::now() + HELD_BUDGET;
    loop {
        let received = sqs(
            port,
            case,
            host,
            region,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        let waiting: Vec<String> = received["Messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
            .collect();
        if !waiting.is_empty() || Instant::now() >= deadline {
            return waiting;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE, end to end over a bound socket: the notification a delivery could not make is held in
/// the subscription's dead-letter queue with both of its URL members on the authority this
/// process answers on, and the consumer that reads it there is answered what each member leads
/// to — the certificate it verifies the notification with, and the unsubscribe the link writes.
#[tokio::test(flavor = "multi_thread")]
async fn a_parked_notifications_links_are_answered_at_the_socket_this_process_is_bound_on() {
    let (port, served, _router) = served_on_a_socket().await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let host = served.as_str();
        let named = format!("parked-links-{index}");

        let topic = element(
            &sns(
                port,
                case,
                host,
                &[],
                region,
                "CreateTopic",
                &[("Name", &named)],
            )
            .await,
            "TopicArn",
        );
        let (dead_letter_url, dead_letter_arn) = given_queue(
            port,
            case,
            host,
            region,
            &format!("{named}-dead-letters"),
            true,
        )
        .await;
        let (protocol, endpoint) = match row.undeliverable {
            Undeliverable::Function => (
                "lambda",
                format!("arn:aws:lambda:{region}:{ACCOUNT}:function:{named}-probe"),
            ),
            Undeliverable::Queue => {
                let (_url, arn) = given_queue(
                    port,
                    case,
                    host,
                    region,
                    &format!("{named}-denied"),
                    false,
                )
                .await;
                ("sqs", arn)
            }
        };
        let subscription = element(
            &sns(
                port,
                case,
                host,
                &[],
                region,
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", protocol),
                    ("Endpoint", &endpoint),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await,
            "SubscriptionArn",
        );
        let redrive = json!({ "deadLetterTargetArn": dead_letter_arn }).to_string();
        sns(
            port,
            case,
            host,
            &[],
            region,
            "SetSubscriptionAttributes",
            &[
                ("SubscriptionArn", &subscription),
                ("AttributeName", "RedrivePolicy"),
                ("AttributeValue", &redrive),
            ],
        )
        .await;

        sns(port, case, host, &[], region, "Publish", &{
            let mut params = vec![("TopicArn", topic.as_str())];
            params.extend(row.params.iter().copied());
            params
        })
        .await;

        let parked = held(port, case, host, region, &dead_letter_url).await;
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one held copy of the undeliverable notification, \
             got {parked:?}"
        );
        let envelope: Value = serde_json::from_str(&parked[0]).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the held copy must be the JSON envelope: {error} / {:?}",
                parked[0]
            )
        });
        assert_eq!(
            (
                envelope["Type"].as_str(),
                envelope["Message"].as_str(),
                envelope["TopicArn"].as_str(),
            ),
            (Some("Notification"), Some(row.body), Some(topic.as_str())),
            "case {case:?}: expected the undeliverable notification of this publish, got \
             {envelope}"
        );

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
                "case {case:?}: {member} of a held copy must name the authority its consumer \
                 reaches this process at ({served:?}) and no other, got {url:?}"
            );
        }

        // What each member LEADS TO is answered at that authority, fetched the way the consumer
        // that read the body fetches it: over the socket, with no credential of its own.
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
                certificate.body.starts_with("-----BEGIN CERTIFICATE-----"),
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
            "case {case:?}: the unsubscribe link must write the call that ends the subscription \
             the delivery was owed to, got {unsubscribe_url:?}"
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
        let listed = sns(
            port,
            case,
            host,
            &[],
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
