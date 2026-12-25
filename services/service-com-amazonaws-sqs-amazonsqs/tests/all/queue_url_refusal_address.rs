// SPDX-License-Identifier: CC0-1.0

//! WHICH address an `InvalidAddress` refusal names, driven over the wire through the shared
//! harness in [`super::support`] against an emulator reached on an address that is NOT the
//! endpoint of the region the call was made in.
//!
//! The rule under test: **the one variable part of "The address <address> is not valid for
//! this endpoint." is the SERVICE ENDPOINT address the supplied value resolves to, with any
//! queue path dropped — the value's own authority where it carries one, and this API's
//! published endpoint for the region the call was made in where the value carries a path
//! alone and so names no endpoint of its own. A value naming neither an authority nor a path
//! points at no endpoint at all, so the refusal names that value verbatim. The address is
//! never the `host:port` the request happened to reach this emulator on: that is no endpoint
//! of this API, and it is a value the caller itself supplies in a header.**
//!
//! A client reads the address out of the refusal to find out which of its queue addresses is
//! unusable, so an address taken from wherever the server is listening names something the
//! caller never addressed and correlates with none of its urls.
//!
//! Every row is driven on a request ARRIVING on a host that is neither the region's published
//! endpoint nor the authority any row's value carries — the seam that tells the three readings
//! apart, since on a request reaching the published endpoint all of them agree. The rows span
//! what the rule generalises over: whether the value carries an authority of its own (the
//! region's published endpoint, another endpoint of this emulator), a PATH alone (rooted,
//! relative, naming another account or no account at all), or neither (a queue ARN, a lone
//! value shaped like no queue name); the REGION the call is made in, which is what a path-only
//! value resolves against; and the OPERATION, both one that reports about a queue and the tag
//! listing the recorded probe used.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    account, call_on_host, create_ok_in, emulator, error_shape, expected_arn_in, host_in,
    message_of, OTHER_ACCOUNT,
};

/// The modelled shape id this refusal is named by on the JSON surface, and the status the
/// model binds to it (`smithy_query(query="operation", operation="ListQueueTags",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`,
/// which binds `InvalidAddress` with `httpError` 404).
const INVALID_ADDRESS_SHAPE: &str = "com.amazonaws.sqs#InvalidAddress";
const INVALID_ADDRESS_STATUS: u16 = 404;

/// The address this emulator is REACHED on for every row: a loopback socket, which is no
/// endpoint of this API and is the value a row must never see named back.
const REACHED_ON: &str = "127.0.0.1:45261";

/// Another endpoint this emulator answers on, carried by the rows whose value names an
/// authority of its own that is neither the published endpoint nor the reached one.
const ANOTHER_ENDPOINT: &str = "http://127.0.0.2:40193/";

/// How Amazon SQS words the refusal of a value that is no queue address this endpoint
/// serves, for the `address` that value points at.
fn invalid_address_sentence(address: &str) -> String {
    format!("The address {address} is not valid for this endpoint.")
}

/// The queue every row is built around: it EXISTS in each region under test, so nothing but
/// the form of the address can make a call about it fail.
const LIVE_QUEUE_NAME: &str = "url-refusal-address-queue";

/// The regions the table is driven in: a path-only value resolves against the endpoint of the
/// region the call was made in, so each region must name its own.
const REGIONS: &[&str] = &["us-east-1", "us-west-2"];

/// The operations each row is driven through: the tag listing the recorded probe used, and
/// the attribute read every client meets this refusal on first.
const OPERATIONS: &[&str] = &["ListQueueTags", "GetQueueAttributes"];

/// One row: a value supplied for a `QueueUrl` and the address its refusal must name, both as
/// a function of the region the call is made in.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The value the request carries where its `QueueUrl` goes.
    value: fn(&str) -> String,
    /// The address the refusal must name.
    address: fn(&str) -> String,
}

/// Every row of the table.
const ROWS: &[Row] = &[
    Row {
        case: "another account's queue url on the region's published endpoint",
        value: another_accounts_url,
        address: published_endpoint_root,
    },
    Row {
        case: "another account's queue url on another endpoint this emulator answers on",
        value: another_accounts_url_elsewhere,
        address: another_endpoint_root,
    },
    Row {
        case: "a url naming no account id at all",
        value: url_naming_no_account,
        address: published_endpoint_root,
    },
    Row {
        case: "a rooted path whose first segment is a word, not an account id",
        value: rooted_path_naming_no_account,
        address: published_endpoint_root,
    },
    Row {
        case: "another account's path with no endpoint before it",
        value: another_accounts_path,
        address: published_endpoint_root,
    },
    Row {
        case: "the live queue's own ARN, which points at no endpoint",
        value: live_queue_arn,
        address: live_queue_arn,
    },
    Row {
        case: "a lone value holding characters no queue name admits",
        value: lone_unnameable_value,
        address: lone_unnameable_value,
    },
];

/// The root of the endpoint the region `region` publishes, which is what a value naming no
/// endpoint of its own resolves against.
fn published_endpoint_root(region: &str) -> String {
    format!("https://{}/", host_in(region))
}

/// Another account's queue url on that published endpoint.
fn another_accounts_url(region: &str) -> String {
    format!(
        "{}{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}",
        published_endpoint_root(region)
    )
}

/// The same address written on another endpoint this emulator answers on.
fn another_accounts_url_elsewhere(_region: &str) -> String {
    format!("{ANOTHER_ENDPOINT}{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}")
}

/// That endpoint's own root, which is where the value above points.
fn another_endpoint_root(_region: &str) -> String {
    ANOTHER_ENDPOINT.to_string()
}

/// A url under the published endpoint whose path names no account id at all.
fn url_naming_no_account(region: &str) -> String {
    format!("{}{LIVE_QUEUE_NAME}", published_endpoint_root(region))
}

/// The form the recorded probe supplied: a rooted path, naming no endpoint and no account.
fn rooted_path_naming_no_account(_region: &str) -> String {
    format!("/queue-owner/{LIVE_QUEUE_NAME}")
}

/// Another account's `<accountId>/<QueueName>` path with no endpoint before it.
fn another_accounts_path(_region: &str) -> String {
    format!("{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}")
}

/// The live queue's own ARN, supplied where a url belongs.
fn live_queue_arn(region: &str) -> String {
    expected_arn_in(region, LIVE_QUEUE_NAME)
}

/// A lone value holding characters no `QueueName` admits, which names no queue and no
/// endpoint either.
fn lone_unnameable_value(_region: &str) -> String {
    "url refusal!".to_string()
}

/// The JSON-surface request `operation` is driven with, carrying `value` where its `QueueUrl`
/// goes and everything else well formed.
fn request(operation: &str, value: &str) -> Value {
    match operation {
        "GetQueueAttributes" => json!({"QueueUrl": value, "AttributeNames": ["QueueArn"]}),
        _ => json!({"QueueUrl": value}),
    }
}

/// Every value that is no queue address of this endpoint is refused naming the SERVICE
/// endpoint address it points at — never the socket the request reached this emulator on.
#[tokio::test]
async fn an_invalid_address_refusal_names_the_endpoint_the_value_points_at() {
    let router = live_queue_emulator().await;

    for region in REGIONS.iter().copied() {
        for row in ROWS {
            let value = (row.value)(region);
            let sentence = invalid_address_sentence(&(row.address)(region));
            for operation in OPERATIONS.iter().copied() {
                let (status, parsed) = call_on_host(
                    &router,
                    REACHED_ON,
                    region,
                    operation,
                    &request(operation, &value),
                )
                .await;
                assert_eq!(
                    (status, error_shape(&parsed), message_of(&parsed)),
                    (
                        INVALID_ADDRESS_STATUS,
                        INVALID_ADDRESS_SHAPE.to_string(),
                        sentence.clone()
                    ),
                    "case {operation} in {region} on {} ({value:?}), reached on {REACHED_ON}: \
                     expected {INVALID_ADDRESS_STATUS} {INVALID_ADDRESS_SHAPE} reading \
                     {sentence:?}, got {status} with {parsed}",
                    row.case
                );
                assert!(
                    !message_of(&parsed).contains(REACHED_ON),
                    "case {operation} in {region} on {} ({value:?}): the refusal must name no \
                     address of the server's own, got {}",
                    row.case,
                    message_of(&parsed)
                );
            }
        }
    }
}

/// The live queue of each region keeps answering through its own url while the table runs, so
/// nothing in the refusal path depends on the queue being absent.
#[tokio::test]
async fn the_live_queue_answers_through_its_own_url_either_way() {
    let router = live_queue_emulator().await;

    for region in REGIONS.iter().copied() {
        let url = format!(
            "{}{}/{LIVE_QUEUE_NAME}",
            published_endpoint_root(region),
            account()
        );
        let expected = expected_arn_in(region, LIVE_QUEUE_NAME);
        let (status, parsed) = call_on_host(
            &router,
            REACHED_ON,
            region,
            "GetQueueAttributes",
            &request("GetQueueAttributes", &url),
        )
        .await;
        let reported = parsed["Attributes"]["QueueArn"].as_str().unwrap_or_default();
        assert_eq!(
            (status, reported),
            (200, expected.as_str()),
            "case the live queue of {region} ({url:?}): expected HTTP 200 reporting \
             {expected:?}, got {status} with {parsed}"
        );
    }
}

/// The emulator with the one live queue each region under test holds, and nothing else.
async fn live_queue_emulator() -> MultiServiceRouter {
    let router = emulator();
    for region in REGIONS.iter().copied() {
        let _ = create_ok_in(&router, region, LIVE_QUEUE_NAME, &json!({})).await;
    }
    assert_ne!(
        OTHER_ACCOUNT,
        account(),
        "case the other account: the rows need an account that is not this emulator's"
    );
    router
}
