// SPDX-License-Identifier: CC0-1.0

//! How much storage a broker of a given host instance type may be created with.
//!
//! RULE: a broker whose storage is block storage is created with a storage size inside
//! the configurable storage window Amazon MQ publishes for the host instance type the
//! request names, and a size outside that window is refused naming the storage-size
//! member — the broker is never provisioned with a volume the instance type is not
//! offered with. `StorageSize` carries no `@range` in the model
//! (`smithy_query(query="operation", operation="CreateBroker")`: `StorageSize`, jsonName
//! `storageSize`, `__integer`), so the window is the service's own, published per host
//! instance type rather than modelled, and the refusal is this service's to make.
//!
//! WHICH window a host instance type carries is published alongside the broker instance
//! types themselves (the Developer Guide's "Broker instance types" tables, the same
//! tables the instance-option catalog publishes the sizes from), so this module is laid
//! out the way those tables are: the window's MINIMUM
//! follows the instance's size — the part of `mq.<family>.<size>` after the family, which
//! is what fixes the instance's memory, and therefore what the engine needs on disk — and
//! its MAXIMUM is the per-broker storage ceiling of the engine the volume is attached to.
//! A size class the tables do not carry has no published window, and a request naming one
//! is left to the checks that judge the host instance type itself.
//!
//! The ActiveMQ brokers Amazon MQ serves from its shared file system have no window:
//! that storage grows with what the broker holds, so no size is configured for it.

use super::Invalid;

/// The input member a storage-size refusal names, for
/// `BadRequestException$errorAttribute` ("The attribute which caused the error"), in the
/// member's own wire spelling.
pub const STORAGE_SIZE_ATTRIBUTE: &str = "storageSize";

/// The configurable storage window of one host instance type, in GiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageWindow {
    pub minimum: i32,
    pub maximum: i32,
}

impl StorageWindow {
    /// Whether `storage_size` is a size this window offers.
    #[must_use]
    pub fn offers(&self, storage_size: i32) -> bool {
        (self.minimum..=self.maximum).contains(&storage_size)
    }
}

/// The published storage minimum of each instance SIZE, in GiB: the smallest volume
/// Amazon MQ offers a broker of that size, which grows with the memory the size fixes.
///
/// Keyed by the size alone, which is what the published tables vary the window by: two
/// families of one size (`mq.m5.large` and `mq.m7g.large`) carry the same memory and the
/// same window.
const CONFIGURABLE_STORAGE_MINIMUM_BY_SIZE: &[(&str, i32)] = &[
    ("micro", 20),
    ("medium", 20),
    ("large", 20),
    ("xlarge", 25),
    ("2xlarge", 50),
    ("4xlarge", 100),
    ("8xlarge", 175),
    ("12xlarge", 250),
    ("16xlarge", 350),
];

/// The per-broker storage ceiling of the engine a block-storage volume is attached to,
/// in GiB: the largest volume Amazon MQ offers that engine's broker, whatever its size.
const RABBITMQ_STORAGE_MAXIMUM: i32 = 400;

/// The same ceiling for an ActiveMQ broker on block storage, whose message store is
/// smaller than a RabbitMQ node's disk-backed queues.
const ACTIVEMQ_STORAGE_MAXIMUM: i32 = 200;

/// The instance SIZE of `host_instance_type`: the part of `mq.<family>.<size>` after the
/// family, which is the column the published windows are keyed by.
fn instance_size(host_instance_type: &str) -> &str {
    host_instance_type.rsplit('.').next().unwrap_or_default()
}

/// The configurable storage window of `host_instance_type` for a broker of
/// `engine_type` on `storage_type`, or `None` when the broker's storage carries no
/// configured size at all (the shared file system) or the size class carries no
/// published window.
#[must_use]
pub fn configurable_storage_window(
    engine_type: &str,
    storage_type: &str,
    host_instance_type: &str,
) -> Option<StorageWindow> {
    if storage_type != super::STORAGE_TYPE_EBS {
        return None;
    }
    let maximum = if engine_type == super::ENGINE_TYPE_RABBITMQ {
        RABBITMQ_STORAGE_MAXIMUM
    } else {
        ACTIVEMQ_STORAGE_MAXIMUM
    };
    let size = instance_size(host_instance_type);
    CONFIGURABLE_STORAGE_MINIMUM_BY_SIZE
        .iter()
        .find(|(published, _)| *published == size)
        // A size whose published minimum is past the engine's ceiling is a combination
        // the published tables do not carry — that engine is not offered on that size —
        // so it has no window at all rather than a one-volume window nothing published.
        .filter(|(_, minimum)| *minimum <= maximum)
        .map(|(_, minimum)| StorageWindow {
            minimum: *minimum,
            maximum,
        })
}

/// The spelling the refusal below names a host instance type in: the service's own enum
/// spelling of the value the request sent, which is that value upper-cased with each `.`
/// written as the `_` an enum value is spelled with.
fn host_instance_type_token(host_instance_type: &str) -> String {
    host_instance_type.to_ascii_uppercase().replace('.', "_")
}

/// Refuse a `StorageSize` the requested host instance type is not offered with.
///
/// `storage_size` is the size the request named — a request naming none asks for the
/// storage the instance type comes with, so there is nothing to refuse. The sentence is
/// Amazon MQ's own for this failure: fixed text around the instance type the request
/// named, the size it asked for, and that instance type's published window.
pub fn validate_storage_size(
    engine_type: &str,
    storage_type: &str,
    host_instance_type: &str,
    storage_size: Option<i32>,
) -> Result<(), Invalid> {
    let (Some(storage_size), Some(window)) = (
        storage_size,
        configurable_storage_window(engine_type, storage_type, host_instance_type),
    ) else {
        return Ok(());
    };
    if window.offers(storage_size) {
        return Ok(());
    }
    Err(Invalid::new(
        STORAGE_SIZE_ATTRIBUTE,
        format!(
            "Instance type [{}] does not support a configurable storage size value of \
             [{storage_size}]. Valid values are between [{}] and [{}]",
            host_instance_type_token(host_instance_type),
            window.minimum,
            window.maximum
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::super::{
        ENGINE_TYPE_ACTIVEMQ, ENGINE_TYPE_RABBITMQ, STORAGE_TYPE_EBS, STORAGE_TYPE_EFS,
    };
    use super::*;

    /// RULE: a window belongs to the instance's SIZE and the engine's storage ceiling, so
    /// every published size carries one on block storage, the two families of one size
    /// carry the same one, and the shared file system carries none.
    #[test]
    fn a_window_follows_the_instance_size_and_the_engine_ceiling() {
        // Rows span the classes: both engines, both storage types, both families, the
        // smallest and largest published sizes, and a size class no table carries.
        let rows: &[(&str, &str, &str, &str, Option<StorageWindow>)] = &[
            (
                "the smallest RabbitMQ Graviton size",
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.medium",
                Some(StorageWindow {
                    minimum: 20,
                    maximum: RABBITMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "a RabbitMQ Graviton size the issue did not cite",
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.2xlarge",
                Some(StorageWindow {
                    minimum: 50,
                    maximum: RABBITMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "the same size in the other family",
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                "mq.m5.2xlarge",
                Some(StorageWindow {
                    minimum: 50,
                    maximum: RABBITMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "the largest published size",
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.16xlarge",
                Some(StorageWindow {
                    minimum: 350,
                    maximum: RABBITMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "an ActiveMQ broker on block storage",
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EBS,
                "mq.m5.large",
                Some(StorageWindow {
                    minimum: 20,
                    maximum: ACTIVEMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "a size whose published minimum is past this engine's ceiling",
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.16xlarge",
                None,
            ),
            (
                "the largest size this engine's ceiling still carries",
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.4xlarge",
                Some(StorageWindow {
                    minimum: 100,
                    maximum: ACTIVEMQ_STORAGE_MAXIMUM,
                }),
            ),
            (
                "an ActiveMQ broker on the shared file system",
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EFS,
                "mq.m5.large",
                None,
            ),
            (
                "a size class no published table carries",
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.48xlarge",
                None,
            ),
        ];

        for (case, engine_type, storage_type, host_instance_type, want) in rows {
            let got = configurable_storage_window(engine_type, storage_type, host_instance_type);
            assert_eq!(
                got, *want,
                "case {case:?}: expected the window of {host_instance_type:?} to be {want:?}, \
                 got {got:?}"
            );
        }
    }

    /// RULE, refusal half: every size inside a window is offered and every size outside
    /// it is refused, naming the member, the size asked for and that instance type's
    /// window — checked on each published bound and one past each.
    #[test]
    fn a_size_outside_the_window_is_refused_naming_the_member_and_the_window() {
        for host_instance_type in ["mq.m7g.medium", "mq.m7g.8xlarge", "mq.m5.4xlarge"] {
            let window = configurable_storage_window(
                ENGINE_TYPE_RABBITMQ,
                STORAGE_TYPE_EBS,
                host_instance_type,
            )
            .unwrap_or_else(|| panic!("case {host_instance_type:?}: expected a published window"));

            for size in [window.minimum, window.minimum + 1, window.maximum] {
                let got = validate_storage_size(
                    ENGINE_TYPE_RABBITMQ,
                    STORAGE_TYPE_EBS,
                    host_instance_type,
                    Some(size),
                );
                assert!(
                    got.is_ok(),
                    "case {host_instance_type:?} at {size}: a size inside the window must be \
                     offered, got {got:?}"
                );
            }

            for size in [window.minimum - 1, window.maximum + 1, 0, -1] {
                let got = validate_storage_size(
                    ENGINE_TYPE_RABBITMQ,
                    STORAGE_TYPE_EBS,
                    host_instance_type,
                    Some(size),
                )
                .expect_err("a size outside the window must be refused");
                assert_eq!(
                    got.attribute.as_deref(),
                    Some(STORAGE_SIZE_ATTRIBUTE),
                    "case {host_instance_type:?} at {size}: the refusal must name the member, \
                     got {got:?}"
                );
                assert_eq!(
                    got.message,
                    format!(
                        "Instance type [{}] does not support a configurable storage size \
                         value of [{size}]. Valid values are between [{}] and [{}]",
                        host_instance_type.to_ascii_uppercase().replace('.', "_"),
                        window.minimum,
                        window.maximum
                    ),
                    "case {host_instance_type:?} at {size}: unexpected sentence"
                );
            }
        }
    }

    /// A request naming no size asks for the storage the instance type comes with, and a
    /// broker whose storage carries no configured size is never refused for one.
    #[test]
    fn a_request_naming_no_size_is_never_refused() {
        for (engine_type, storage_type) in [
            (ENGINE_TYPE_RABBITMQ, STORAGE_TYPE_EBS),
            (ENGINE_TYPE_ACTIVEMQ, STORAGE_TYPE_EFS),
        ] {
            let got = validate_storage_size(engine_type, storage_type, "mq.m7g.8xlarge", None);
            assert!(
                got.is_ok(),
                "case {engine_type:?}/{storage_type:?}: a request naming no size must be \
                 served, got {got:?}"
            );
            // A combination the published tables do not carry has no window either, so no
            // size is refused for it.
            let got = validate_storage_size(
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EBS,
                "mq.m7g.16xlarge",
                Some(10_000),
            );
            assert!(
                got.is_ok(),
                "case {engine_type:?}: a size class this engine carries no window for must be \
                 served, got {got:?}"
            );
            // The shared file system has no window, so even a size far outside every
            // published one is not refused for it.
            let got = validate_storage_size(
                ENGINE_TYPE_ACTIVEMQ,
                STORAGE_TYPE_EFS,
                "mq.m7g.8xlarge",
                Some(100_000),
            );
            assert!(
                got.is_ok(),
                "case {engine_type:?}: storage with no configured size must be served, got \
                 {got:?}"
            );
        }
    }
}
