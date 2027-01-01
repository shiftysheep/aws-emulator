// SPDX-License-Identifier: CC0-1.0

//! WHICH address an `InvalidAddress` refusal names, driven over the wire through the shared
//! harness in [`super::support`] against an emulator reached on an address that is NOT the
//! endpoint of the region the call was made in.
//!
//! The rule under test: **the one variable part of "The address <address> is not valid for
//! this endpoint." is the ENDPOINT address the supplied value resolves to, with any queue
//! path dropped — the endpoint root the REQUEST itself was addressed to where the value
//! points at an address of this emulator or carries a path alone, and the value's own
//! authority where that authority names some other host. A value naming neither an authority
//! nor a path points at no endpoint at all, so the refusal names that value verbatim.**
//!
//! A client reads the address out of the refusal to find out which endpoint its queue address
//! resolved against, so the address is the one the CALLER addressed: the Region's own endpoint
//! for a client that dialled it, and whatever address of this emulator a client reached it at
//! otherwise. A sentence naming an endpoint the caller never used is a diagnosis it cannot act
//! on.
//!
//! The rows span what the rule generalises over: whether the value carries an authority of its
//! own (the region's published endpoint, the endpoint another region publishes, another address
//! of this emulator, a host of some other site), with a queue path under that authority or with
//! no path at all, a PATH alone
//! (rooted, relative, naming another account or no account at all), or neither (a queue ARN, a
//! lone value shaped like no queue name); the ADDRESS the request arrives on (a loopback socket
//! of this emulator's own, and the
//! region's published endpoint); the REGION the call is made in; and the OPERATION —
//! the tag listing and the queue purge the recorded probes used, the attribute read, and a
//! visibility change, which acts on one message of the queue the url names.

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

/// A loopback socket this emulator is reached on, which is neither the region's published
/// endpoint nor any authority a row's value carries: the seam that shows the refusal names the
/// address the CALL was addressed to rather than a constant.
const REACHED_ON: &str = "127.0.0.1:45261";

/// Another address this emulator answers on, carried by the rows whose value names an
/// authority of its own that is neither the published endpoint nor the reached one.
const ANOTHER_ENDPOINT: &str = "http://127.0.0.2:40193/";

/// A host of some other site, carried by the row whose value points at an endpoint nothing of
/// this emulator answers for.
const FOREIGN_ENDPOINT: &str = "https://queues.example.test/";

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

/// The operations each row is driven through: the tag listing and the queue purge the recorded
/// probes used, the attribute read every client meets this refusal on first, and a visibility
/// change, which carries a handle beside its url — so the address a refusal names is pinned on
/// an operation that reads a queue, one that empties it and one that acts on one message of it.
const OPERATIONS: &[&str] = &[
    "ListQueueTags",
    "GetQueueAttributes",
    "PurgeQueue",
    "ChangeMessageVisibility",
];

/// A value shaped like a receipt handle, for the operation that takes one beside its url: the
/// address is resolved before anything else the request carries is judged, so the handle only
/// has to be there.
const SOME_RECEIPT_HANDLE: &str = "url-refusal-address-handle";

/// One row: a value supplied for a `QueueUrl` and the address its refusal must name, both as
/// a function of the region the call is made in.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The value the request carries where its `QueueUrl` goes.
    value: fn(&str) -> String,
    /// The address the refusal must name, as a function of the region the call is made in
    /// and the ROOT of the endpoint the request was received on.
    address: fn(&str, &str) -> String,
}

/// Every row of the table.
const ROWS: &[Row] = &[
    Row {
        case: "another account's queue url on the region's published endpoint",
        value: another_accounts_url,
        address: published_endpoint_root,
    },
    Row {
        case: "another account's queue url on another address this emulator answers on",
        value: another_accounts_url_elsewhere,
        address: received_endpoint_root,
    },
    Row {
        case: "another account's queue url on a host of some other site",
        value: another_accounts_url_on_a_foreign_host,
        address: foreign_endpoint_root,
    },
    Row {
        case: "a url naming no account id at all",
        value: url_naming_no_account,
        address: published_endpoint_root,
    },
    Row {
        case: "the region's published endpoint root alone, with no queue path under it",
        value: published_endpoint_root_value,
        address: published_endpoint_root,
    },
    Row {
        case: "the endpoint root another region publishes, with no queue path under it",
        value: another_regions_endpoint_root,
        address: the_other_regions_endpoint_root,
    },
    Row {
        case: "another address this emulator answers on, with no queue path under it",
        value: another_emulator_endpoint_root,
        address: received_endpoint_root,
    },
    Row {
        case: "a host of some other site, with no queue path under it",
        value: foreign_endpoint_root_value,
        address: foreign_endpoint_root,
    },
    Row {
        case: "a rooted path whose first segment is a word, not an account id",
        value: rooted_path_naming_no_account,
        address: received_endpoint_root,
    },
    Row {
        case: "another account's path with no endpoint before it",
        value: another_accounts_path,
        address: received_endpoint_root,
    },
    Row {
        case: "the live queue's own ARN, which points at no endpoint",
        value: live_queue_arn,
        address: the_live_queue_arn,
    },
    Row {
        case: "a lone value holding characters no queue name admits",
        value: lone_unnameable_value,
        address: the_lone_unnameable_value,
    },
];

/// The root of the endpoint the region `region` publishes.
fn published_root(region: &str) -> String {
    format!("https://{}/", host_in(region))
}

/// The root of the endpoint the region `region` publishes, which is where a value carrying
/// THAT authority points whatever address the request itself arrived on.
fn published_endpoint_root(region: &str, _received_on: &str) -> String {
    published_root(region)
}

/// The root of the endpoint the REQUEST was addressed to, which is the endpoint every value
/// pointing at this emulator — and every value carrying a path alone — resolved against.
fn received_endpoint_root(_region: &str, received_on: &str) -> String {
    received_on.to_string()
}

/// Another account's queue url on that published endpoint.
fn another_accounts_url(region: &str) -> String {
    format!("{}{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}", published_root(region))
}

/// The same address written on another address this emulator answers on.
fn another_accounts_url_elsewhere(_region: &str) -> String {
    format!("{ANOTHER_ENDPOINT}{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}")
}

/// The same address written on a host of some other site, which nothing of this emulator
/// answers for.
fn another_accounts_url_on_a_foreign_host(_region: &str) -> String {
    format!("{FOREIGN_ENDPOINT}{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}")
}

/// That foreign endpoint's own root, which is where the value above points.
fn foreign_endpoint_root(_region: &str, _received_on: &str) -> String {
    FOREIGN_ENDPOINT.to_string()
}

/// The region's own published endpoint root supplied as the WHOLE value: a url naming an
/// endpoint with no queue path under it at all, which is the form a client that kept only the
/// root of a queue url sends.
fn published_endpoint_root_value(region: &str) -> String {
    published_root(region)
}

/// The endpoint root ANOTHER region publishes, supplied to a call made in this one: the seam
/// that shows the address a refusal names is read off the value the request supplied and not off
/// the region the call was made in.
fn another_regions_endpoint_root(region: &str) -> String {
    published_root(other_region(region))
}

/// That other region's root as the address its own refusal names: the value points at that
/// endpoint, so that endpoint is the one the sentence names.
fn the_other_regions_endpoint_root(region: &str, _received_on: &str) -> String {
    published_root(other_region(region))
}

/// The region of [`REGIONS`] the call was NOT made in.
fn other_region(region: &str) -> &'static str {
    REGIONS
        .iter()
        .copied()
        .find(|candidate| *candidate != region)
        .expect("the table is driven in more than one region")
}

/// Another address this emulator answers on, with no queue path under it.
fn another_emulator_endpoint_root(_region: &str) -> String {
    ANOTHER_ENDPOINT.to_string()
}

/// A host of some other site, with no queue path under it.
fn foreign_endpoint_root_value(_region: &str) -> String {
    FOREIGN_ENDPOINT.to_string()
}

/// A url under the published endpoint whose path names no account id at all.
fn url_naming_no_account(region: &str) -> String {
    format!("{}{LIVE_QUEUE_NAME}", published_root(region))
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

/// That ARN as the address its own refusal names: a value pointing at no endpoint is named
/// back verbatim.
fn the_live_queue_arn(region: &str, _received_on: &str) -> String {
    live_queue_arn(region)
}

/// The same for the lone value no queue name admits.
fn the_lone_unnameable_value(region: &str, _received_on: &str) -> String {
    lone_unnameable_value(region)
}

/// The JSON-surface request `operation` is driven with, carrying `value` where its `QueueUrl`
/// goes and everything else well formed.
fn request(operation: &str, value: &str) -> Value {
    match operation {
        "GetQueueAttributes" => json!({"QueueUrl": value, "AttributeNames": ["QueueArn"]}),
        "ChangeMessageVisibility" => json!({
            "QueueUrl": value,
            "ReceiptHandle": SOME_RECEIPT_HANDLE,
            "VisibilityTimeout": 30,
        }),
        _ => json!({"QueueUrl": value}),
    }
}

/// Every value that is no queue address of this endpoint is refused naming the endpoint
/// address it points at: the endpoint root the call was addressed to for a value pointing at
/// this emulator or carrying a path alone, and its own authority for a value naming another
/// host.
#[tokio::test]
async fn an_invalid_address_refusal_names_the_endpoint_the_value_points_at() {
    let router = live_queue_emulator().await;

    for region in REGIONS.iter().copied() {
        // The addresses the call ARRIVES on: a loopback socket of this emulator's own, and the
        // endpoint the region publishes — so a value pointing at this emulator is pinned to
        // the address the call was addressed to, and one naming another host to its own.
        for arriving_on in [REACHED_ON, host_in(region).as_str()] {
            let received_on = format!("https://{arriving_on}/");
            for row in ROWS {
                let value = (row.value)(region);
                let sentence = invalid_address_sentence(&(row.address)(region, &received_on));
                for operation in OPERATIONS.iter().copied() {
                    let (status, parsed) = call_on_host(
                        &router,
                        arriving_on,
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
                        "case {operation} in {region} on {} ({value:?}), arriving on \
                         {arriving_on}: expected {INVALID_ADDRESS_STATUS} \
                         {INVALID_ADDRESS_SHAPE} reading {sentence:?}, got {status} with \
                         {parsed}",
                        row.case
                    );
                }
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
            published_root(region),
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
