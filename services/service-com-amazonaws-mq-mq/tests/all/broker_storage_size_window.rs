// SPDX-License-Identifier: CC0-1.0

//! How much storage a broker may be created with, driven over the wire.
//!
//! RULE: a broker whose storage is block storage is created with a storage size inside
//! the configurable storage window the service publishes for the host instance type the
//! request names; a size outside that window is refused with the modelled
//! `BadRequestException` — HTTP 400, `x-amzn-errortype: BadRequestException`,
//! `errorAttribute` naming `storageSize`, and the sentence naming the instance type, the
//! size asked for and that type's window — and no broker is created. Storage that
//! carries no configured size (Amazon MQ's shared file system) has no window, so no size
//! is refused for it.
//!
//! The table spans what the rule generalises over: both instance families, the smallest,
//! a middle and the largest published size (sizes the issue did not cite included), both
//! engines, and both storage types — each exercised on BOTH published bounds of its own
//! window and one past each, plus a size far outside it.
//!
//! The windows are the service's published catalog (`state::configurable_storage_window`,
//! the per-instance-type windows `CreateBroker` validates against), never numbers
//! invented here, so a row that disagrees with the catalog is a disagreement with the
//! service rather than with this file.

use serde_json::{json, Value};

use service_com_amazonaws_mq_mq::state::{
    configurable_storage_window, ENGINE_TYPE_ACTIVEMQ, ENGINE_TYPE_RABBITMQ, STORAGE_TYPE_EBS,
    STORAGE_TYPE_EFS,
};

use crate::broker_lifecycle::{create_body, string_at, Mq};

/// One broker a row asks for: the engine, the storage it is given and the host instance
/// type whose window the size is judged against.
struct Row {
    engine_type: &'static str,
    storage_type: &'static str,
    host_instance_type: &'static str,
}

/// Rows spanning the classes the rule covers, with the sizes taken from each row's own
/// published window rather than written out here.
const ROWS: &[Row] = &[
    // The size the behavioral check exercises.
    Row {
        engine_type: ENGINE_TYPE_RABBITMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m7g.8xlarge",
    },
    // The smallest and the largest published Graviton sizes, and a middle one.
    Row {
        engine_type: ENGINE_TYPE_RABBITMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m7g.medium",
    },
    Row {
        engine_type: ENGINE_TYPE_RABBITMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m7g.2xlarge",
    },
    Row {
        engine_type: ENGINE_TYPE_RABBITMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m7g.16xlarge",
    },
    // The other instance family, at a size both families carry.
    Row {
        engine_type: ENGINE_TYPE_RABBITMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m5.xlarge",
    },
    // The other engine, on block storage.
    Row {
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m5.large",
    },
];

/// The `CreateBroker` body a row sends, with `storageSize` set to `size`.
fn broker_body(name: &str, row: &Row, size: i32) -> Value {
    let mut body = create_body(name);
    body["engineType"] = json!(row.engine_type);
    body["hostInstanceType"] = json!(row.host_instance_type);
    body["storageType"] = json!(row.storage_type);
    body["storageSize"] = json!(size);
    body
}

/// Amazon MQ's whole sentence for a storage size the instance type is not offered with:
/// fixed text around the instance type in the service's enum spelling (upper-cased, each
/// `.` written as `_`), the size the request asked for, and that type's window.
fn outside_the_window(host_instance_type: &str, size: i32, minimum: i32, maximum: i32) -> String {
    format!(
        "Instance type [{}] does not support a configurable storage size value of [{size}]. \
         Valid values are between [{minimum}] and [{maximum}]",
        host_instance_type.to_ascii_uppercase().replace('.', "_")
    )
}

/// How many brokers the account holds, which is what proves a refused create stored
/// nothing.
async fn brokers_held(mq: &Mq) -> usize {
    let (status, listed) = mq.list_brokers("maxResults=100").await;
    assert_eq!(status, 200, "ListBrokers: expected 200, got {listed:?}");
    listed
        .pointer("/brokerSummaries")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE, refusal half: one past each published bound of the row's own window is refused
/// naming `storageSize`, with the window in the sentence, and no broker is created.
#[tokio::test]
async fn a_storage_size_outside_the_instance_type_window_is_refused() {
    let mq = Mq::new("us-east-1");
    let mut rows = 0usize;

    for (index, row) in ROWS.iter().enumerate() {
        let window =
            configurable_storage_window(row.engine_type, row.storage_type, row.host_instance_type)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the service publishes no window for this instance type",
                        row.host_instance_type
                    )
                });

        // One past each bound, and far outside each.
        for (probe, size) in [
            ("one below the minimum", window.minimum - 1),
            ("one past the maximum", window.maximum + 1),
            ("ten times the maximum", window.maximum * 10),
            ("no storage at all", 0),
        ] {
            let case = format!(
                "{} on {} with {probe} ({size})",
                row.engine_type, row.host_instance_type
            );
            let (status, code, answer) = mq
                .call_with_code(
                    "POST",
                    "/v1/brokers",
                    Some(broker_body(
                        &format!("storage-outside-{index}-{rows}"),
                        row,
                        size,
                    )),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {code:?} {answer:?}"
            );
            assert_eq!(
                code, "BadRequestException",
                "case {case:?}: expected BadRequestException, got {code:?} {answer:?}"
            );
            assert_eq!(
                answer.pointer("/errorAttribute").and_then(Value::as_str),
                Some("storageSize"),
                "case {case:?}: the refusal must name the member at fault, got {answer:?}"
            );
            assert_eq!(
                string_at(&answer, "/message"),
                outside_the_window(
                    row.host_instance_type,
                    size,
                    window.minimum,
                    window.maximum
                ),
                "case {case:?}: unexpected refusal sentence, got {answer:?}"
            );
            rows += 1;
        }
    }

    assert_eq!(rows, ROWS.len() * 4, "every row must be probed on each bound");
    assert_eq!(
        brokers_held(&mq).await,
        0,
        "a refused create must store no broker"
    );
}

/// RULE, served half: both published bounds of a window are created and read back
/// carrying the size the request asked for.
#[tokio::test]
async fn a_storage_size_inside_the_window_is_created_and_reads_back() {
    let mq = Mq::new("eu-west-2");
    let mut created = 0usize;

    for (index, row) in ROWS.iter().enumerate() {
        let window =
            configurable_storage_window(row.engine_type, row.storage_type, row.host_instance_type)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the service publishes no window for this instance type",
                        row.host_instance_type
                    )
                });

        for (probe, size) in [
            ("the minimum", window.minimum),
            ("the maximum", window.maximum),
        ] {
            let case = format!(
                "{} on {} at {probe} ({size})",
                row.engine_type, row.host_instance_type
            );
            let (status, answer) = mq
                .create_broker(broker_body(
                    &format!("storage-inside-{index}-{created}"),
                    row,
                    size,
                ))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a size inside the window must be served, got {status} {answer:?}"
            );
            let broker_id = string_at(&answer, "/brokerId");
            let (status, described) = mq.describe_broker(&broker_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the broker to read back, got {status} {described:?}"
            );
            assert_eq!(
                described.pointer("/storageSize").and_then(Value::as_i64),
                Some(i64::from(size)),
                "case {case:?}: the broker must report the size it was created with, \
                 got {described:?}"
            );
            created += 1;
        }
    }

    assert_eq!(
        brokers_held(&mq).await,
        created,
        "every served create must have stored its broker"
    );
}

/// Storage that carries no configured size has no window, so no size is refused for it:
/// an ActiveMQ broker on the shared file system takes any size the request names, and a
/// request naming no size at all is served on every row.
#[tokio::test]
async fn storage_with_no_configured_size_refuses_nothing() {
    let mq = Mq::new("us-east-1");

    let shared = Row {
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        storage_type: STORAGE_TYPE_EFS,
        host_instance_type: "mq.m5.large",
    };
    assert_eq!(
        configurable_storage_window(
            shared.engine_type,
            shared.storage_type,
            shared.host_instance_type
        ),
        None,
        "the shared file system must carry no window"
    );
    // A size far outside every published window, on storage that has none.
    let (status, answer) = mq
        .create_broker(broker_body("storage-shared", &shared, 10_000))
        .await;
    assert_eq!(
        status, 200,
        "the shared file system must take any size, got {status} {answer:?}"
    );

    // A combination the published tables do not carry — an engine whose storage ceiling
    // is below that size class's published minimum — has no window either, so no size is
    // refused for it.
    let unpublished = Row {
        engine_type: ENGINE_TYPE_ACTIVEMQ,
        storage_type: STORAGE_TYPE_EBS,
        host_instance_type: "mq.m7g.16xlarge",
    };
    assert_eq!(
        configurable_storage_window(
            unpublished.engine_type,
            unpublished.storage_type,
            unpublished.host_instance_type
        ),
        None,
        "a size class this engine carries no window for must carry none"
    );
    let (status, answer) = mq
        .create_broker(broker_body("storage-unpublished", &unpublished, 10_000))
        .await;
    assert_eq!(
        status, 200,
        "a combination with no published window must refuse no size, got {status} {answer:?}"
    );

    // A request naming no size asks for the storage the instance type comes with.
    for (index, row) in ROWS.iter().enumerate() {
        let case = format!("{} on {}", row.engine_type, row.host_instance_type);
        let mut body = broker_body(&format!("storage-default-{index}"), row, 0);
        body.as_object_mut()
            .expect("a JSON object")
            .remove("storageSize");
        let (status, created) = mq.create_broker(body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a request naming no size must be served, got {status} {created:?}"
        );
    }
}
