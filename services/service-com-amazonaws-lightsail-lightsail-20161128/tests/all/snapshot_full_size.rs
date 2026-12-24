// SPDX-License-Identifier: CC0-1.0

//! The full size a Lightsail SNAPSHOT reports, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk and the
//! handlers are exercised rather than bypassed.
//!
//! The rule under test: a snapshot reports `fullSnapshotSizeInBytes` — "the full
//! size of the disk snapshot, in bytes", and for an instance snapshot "the sum of
//! the full snapshot sizes of the instance's system disk and any attached disks
//! included in the snapshot" — as the capacity the snapshot CAPTURED, converted to
//! bytes, and only once it HOLDS that data: a snapshot the clock has not settled
//! yet reports no size at all, because the copy it would measure does not exist.
//! This store keeps no account of which blocks of a volume carried data, so what a
//! snapshot captured is the whole capacity of the volumes it was taken of — the
//! same reading a completed disk snapshot's own `progress` reports as `100%`.
//!
//! The rows span what the rule generalises over: the KIND of source (a block
//! storage disk, an instance's system volume, a whole instance), the captured
//! capacity — the smallest disk Lightsail creates, the documented example and a
//! large one — how many disks the capture covers (none attached, two attached of
//! different sizes), and which reader reports it (the single read, the listing).
//!
//! The expected value is computed from the capacities the service itself reports
//! for those volumes (`GetDisk`, `GetInstance`, and the snapshot's own
//! `fromAttachedDisks`), so no figure here is a constant copied out of one run.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_lightsail_lightsail_20161128::state;

use crate::disk_attachment::{create_available_disk, create_running_instance};
use crate::instance_lifecycle::Emulator;

/// The bytes one GB of provisioned block storage holds.
///
/// Source: the capacity members of these shapes (`DiskSnapshot$sizeInGb`,
/// `InstanceSnapshot$sizeInGb`, `Disk$sizeInGb`) report a volume's size in GB while
/// `fullSnapshotSizeInBytes` reports the captured data in BYTES, so the comparison
/// needs the one conversion between them.
const BYTES_PER_GB: i64 = 1_024 * 1_024 * 1_024;

/// A generous deadline for a transition the clock owes: the span itself is short,
/// and the loop waits for the CONDITION rather than for a time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll waits between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The zone every resource of this suite is created in.
const ZONE: &str = "us-east-1a";

/// The stored disk snapshot `name`, as `GetDiskSnapshot` reports it.
async fn disk_snapshot(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok("GetDiskSnapshot", json!({"diskSnapshotName": name}))
        .await["diskSnapshot"]
        .clone()
}

/// The stored instance snapshot `name`, as `GetInstanceSnapshot` reports it.
async fn instance_snapshot(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok("GetInstanceSnapshot", json!({"instanceSnapshotName": name}))
        .await["instanceSnapshot"]
        .clone()
}

/// The entry of `name` in the listing `operation` answers under `member`.
async fn listed(emulator: &Emulator, operation: &str, member: &str, name: &str) -> Value {
    let body = emulator.ok(operation, json!({})).await;
    body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case listing {name}: expected an array, got {body:?}"))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case listing {name}: the listing does not report it"))
        .clone()
}

/// Poll `read` until the snapshot it answers reports `want`, answering the snapshot.
///
/// The transition is owed by the clock, not by the poll: it arrives without anyone
/// asking more than once.
async fn wait_for_snapshot_state<F, Fut>(read: F, name: &str, want: &str) -> Value
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Value>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let snapshot = read().await;
        if snapshot["state"].as_str() == Some(want) {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for '{want}' on {name}: expected the clock to settle it, got {:?}",
            snapshot["state"]
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The size in GB of the system disk `GetInstance` reports for `name`.
async fn system_disk_size_in_gb(emulator: &Emulator, name: &str) -> i64 {
    let instance = emulator
        .ok("GetInstance", json!({"instanceName": name}))
        .await["instance"]
        .clone();
    let disks = instance["hardware"]["disks"]
        .as_array()
        .unwrap_or_else(|| panic!("case {name}: expected the instance's hardware disks"))
        .clone();
    let system = disks
        .iter()
        .find(|disk| disk["isSystemDisk"].as_bool() == Some(true))
        .unwrap_or_else(|| panic!("case {name}: expected a system disk, got {disks:?}"));
    system["sizeInGb"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {name}: expected the system disk size, got {system:?}"))
}

/// Assert `snapshot` reports the full size of `size_in_gb` GB of captured capacity.
fn assert_full_size(case: &str, what: &str, snapshot: &Value, size_in_gb: i64) {
    let want = size_in_gb * BYTES_PER_GB;
    assert_eq!(
        snapshot["fullSnapshotSizeInBytes"].as_i64(),
        Some(want),
        "case {case}: expected {what} to report {size_in_gb} GB as {want} bytes, got {:?} \
         ({snapshot:?})",
        snapshot["fullSnapshotSizeInBytes"]
    );
}

/// What one disk-snapshot row captures.
#[derive(Debug)]
enum Source {
    /// A block storage disk of this size in GB, created through `CreateDisk`.
    Disk { size_in_gb: i64 },
    /// An instance's system volume, snapshotted through `CreateDiskSnapshot`'s
    /// `instanceName`.
    SystemVolume,
}

/// One disk snapshot the service must report the full size of.
struct Row {
    case: &'static str,
    source_name: &'static str,
    snapshot_name: &'static str,
    source: Source,
}

/// The table. The sizes span the smallest block storage disk Lightsail creates, the
/// size the modelled `CreateDiskSnapshot` documentation uses in its own example, and
/// a large one; the last row captures an instance's system volume instead, whose
/// size the service — not this table — decides.
const ROWS: &[Row] = &[
    Row {
        case: "the smallest disk Lightsail creates",
        source_name: "full-size-disk-8",
        snapshot_name: "full-size-snapshot-8",
        source: Source::Disk { size_in_gb: 8 },
    },
    Row {
        case: "the documented disk size",
        source_name: "full-size-disk-32",
        snapshot_name: "full_size_snapshot_32",
        source: Source::Disk { size_in_gb: 32 },
    },
    Row {
        case: "a large disk",
        source_name: "full-size-disk-4096",
        snapshot_name: "full-size-snapshot-4096",
        source: Source::Disk { size_in_gb: 4096 },
    },
    Row {
        case: "an instance's system volume",
        source_name: "full-size-host",
        snapshot_name: "full-size-system-volume",
        source: Source::SystemVolume,
    },
];

/// RULE: a completed disk snapshot reports the captured capacity in bytes, through
/// both readers of the record; one the clock has not settled yet reports no size.
#[tokio::test]
async fn a_disk_snapshot_reports_the_captured_capacity_in_bytes() {
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let name = row.snapshot_name;
        let (body, want_size_in_gb) = match row.source {
            Source::Disk { size_in_gb } => {
                create_available_disk(&emulator, row.source_name, ZONE, size_in_gb).await;
                (
                    json!({"diskSnapshotName": name, "diskName": row.source_name}),
                    size_in_gb,
                )
            }
            Source::SystemVolume => {
                create_running_instance(&emulator, row.source_name, ZONE).await;
                let size = system_disk_size_in_gb(&emulator, row.source_name).await;
                (
                    json!({"diskSnapshotName": name, "instanceName": row.source_name}),
                    size,
                )
            }
        };

        emulator.ok("CreateDiskSnapshot", body).await;

        // The copy is still being taken when the call returns, so there is no
        // captured data to measure yet.
        let pending = disk_snapshot(&emulator, name).await;
        assert_eq!(
            pending["state"].as_str(),
            Some(state::DISK_SNAPSHOT_STATE_PENDING),
            "case {case}: expected the snapshot to start pending, got {pending:?}"
        );
        assert!(
            pending["fullSnapshotSizeInBytes"].is_null(),
            "case {case}: a snapshot still being taken holds no data to measure, got {pending:?}"
        );

        let settled = wait_for_snapshot_state(
            || disk_snapshot(&emulator, name),
            name,
            state::DISK_SNAPSHOT_STATE_COMPLETED,
        )
        .await;
        // The capacity the service itself reports for the snapshot is what the full
        // size must measure.
        assert_eq!(
            settled["sizeInGb"].as_i64(),
            Some(want_size_in_gb),
            "case {case}: expected the captured capacity of the source, got {settled:?}"
        );
        assert_full_size(case, "the single read", &settled, want_size_in_gb);

        let entry = listed(&emulator, "GetDiskSnapshots", "diskSnapshots", name).await;
        assert_eq!(
            entry["fullSnapshotSizeInBytes"], settled["fullSnapshotSizeInBytes"],
            "case {case}: one record, two readers, so expected the same full size, got {entry:?}"
        );
    }
}

/// One instance snapshot the service must report the summed full size of.
struct SumRow {
    case: &'static str,
    /// The instance the snapshot is taken of.
    host: &'static str,
    snapshot_name: &'static str,
    /// The block storage disks attached to that instance before the snapshot is
    /// taken, each with its size in GB.
    disks: &'static [(&'static str, i64)],
}

/// RULE: an instance snapshot reports the SUM of the capacities it captured — the
/// instance's system disk and every block storage disk attached to it when the
/// snapshot was taken — and reports none until the clock settles it.
#[tokio::test]
async fn an_instance_snapshot_sums_the_system_disk_and_the_attached_disks() {
    // The rows differ along the one thing this half of the rule generalises over:
    // how many disks the capture covers, and of which sizes.
    const SUM_ROWS: &[SumRow] = &[
        SumRow {
            case: "no attached disks",
            host: "sum-host-bare",
            snapshot_name: "sum-snapshot-bare",
            disks: &[],
        },
        SumRow {
            case: "two attached disks of different sizes",
            host: "sum-host-disks",
            snapshot_name: "sum_snapshot_disks",
            disks: &[("sum-disk-16", 16), ("sum-disk-8", 8)],
        },
    ];

    for SumRow {
        case,
        host,
        snapshot_name,
        disks,
    } in SUM_ROWS
    {
        let emulator = Emulator::new();
        create_running_instance(&emulator, host, ZONE).await;
        let system_disk = system_disk_size_in_gb(&emulator, host).await;
        for (index, (disk_name, size_in_gb)) in disks.iter().enumerate() {
            create_available_disk(&emulator, disk_name, ZONE, *size_in_gb).await;
            emulator
                .ok(
                    "AttachDisk",
                    json!({
                        "diskName": disk_name,
                        "instanceName": host,
                        "diskPath": format!("/dev/xvd{}", (b'f' + index as u8) as char),
                    }),
                )
                .await;
        }

        emulator
            .ok(
                "CreateInstanceSnapshot",
                json!({"instanceSnapshotName": snapshot_name, "instanceName": host}),
            )
            .await;

        let pending = instance_snapshot(&emulator, snapshot_name).await;
        assert_eq!(
            pending["state"].as_str(),
            Some(state::INSTANCE_SNAPSHOT_STATE_PENDING),
            "case {case}: expected the snapshot to start pending, got {pending:?}"
        );
        assert!(
            pending["fullSnapshotSizeInBytes"].is_null(),
            "case {case}: a snapshot still being taken holds no data to measure, got {pending:?}"
        );

        let settled = wait_for_snapshot_state(
            || instance_snapshot(&emulator, snapshot_name),
            snapshot_name,
            state::INSTANCE_SNAPSHOT_STATE_AVAILABLE,
        )
        .await;

        // The sum is taken over what the SNAPSHOT says it captured — its own system
        // disk size and the disks it reports — so the expectation follows the
        // service's own account of the capture rather than this table.
        let captured_disks: Vec<i64> = settled["fromAttachedDisks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected the captured disks, got {settled:?}"))
            .iter()
            .map(|disk| {
                disk["sizeInGb"]
                    .as_i64()
                    .unwrap_or_else(|| panic!("case {case}: expected a disk size, got {disk:?}"))
            })
            .collect();
        assert_eq!(
            captured_disks.len(),
            disks.len(),
            "case {case}: expected the attached disks to be captured, got {captured_disks:?}"
        );
        let want_size_in_gb: i64 = settled["sizeInGb"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case}: expected the system disk size, got {settled:?}"))
            + captured_disks.iter().sum::<i64>();
        assert_eq!(
            want_size_in_gb,
            system_disk + disks.iter().map(|(_, size)| *size).sum::<i64>(),
            "case {case}: expected the capture to cover the system disk and every attached \
             disk, got {settled:?}"
        );
        assert_full_size(case, "the single read", &settled, want_size_in_gb);

        let entry = listed(
            &emulator,
            "GetInstanceSnapshots",
            "instanceSnapshots",
            snapshot_name,
        )
        .await;
        assert_eq!(
            entry["fullSnapshotSizeInBytes"], settled["fullSnapshotSizeInBytes"],
            "case {case}: one record, two readers, so expected the same full size, got {entry:?}"
        );
    }
}
