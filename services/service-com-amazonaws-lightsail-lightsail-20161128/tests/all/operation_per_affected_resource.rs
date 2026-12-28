// SPDX-License-Identifier: CC0-1.0

//! How MANY `Operation` records a Lightsail call publishes, and which resource
//! each of them is keyed to, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: a call whose work CHANGES more than one resource —
//! joining or separating two of them, putting one under a new watch, or granting
//! one access to another — answers its `OperationList` with ONE record PER
//! changed resource. The record of the resource the call acts on comes first and
//! the mirror record keyed to the counterpart follows; each carries its OWN
//! resource's `resourceName`/`resourceType` and the location of its own
//! resource's scope, each details what the call joined it to — the counterpart
//! by name, or, for the calls the object-storage plane serves, the store the
//! access was set for — and all of them carry the call's `operationType` and the
//! status the one piece of work has. A call that changes ONE resource answers
//! the one record for it.
//!
//! The mirror record is what makes the change visible to a client watching the
//! COUNTERPART: every case below reads each record back by its id through
//! `GetOperation` and finds it in the operation history of the resource it is
//! keyed to through `GetOperationsForResource`.
//!
//! The rows span what the rule generalises over: the KIND of change (an
//! attachment, a detachment, a snapshot taken of a source, a new alarm, a grant
//! and its revocation, a registration with a load balancer), the kinds of the two
//! resources (an instance, a disk, a snapshot, a reserved address, an alarm, a
//! bucket, a load balancer), whether each of them is held by one Availability
//! Zone or by the Region, and whether the work is finished when the call returns
//! or the clock still owes it its terminal status.

use serde_json::{json, Value};

// The harness and the fixtures this test target already exposes: a sibling suite
// drives the service through the same front door rather than standing up a
// second one.
use crate::disk_attachment::{create_available_disk, create_running_instance, wait_for_instance_state};
use crate::instance_lifecycle::{is_uuid_shaped, Emulator};
use crate::load_balancer_instance_attachment::{create_load_balancer, wait_for_load_balancer_state};

/// The zone every zonal resource in this suite is created in.
const ZONE: &str = "us-west-2a";

/// The Region [`ZONE`] is a zone of: every call of this suite is made there.
const REGION: &str = "us-west-2";

/// The `availabilityZone` a record of a resource no single zone holds reports:
/// every zone of its Region (`crate::state::AVAILABILITY_ZONE_ALL`).
const EVERY_ZONE: &str = "all";

/// The smallest disk the service accepts
/// (`crate::state::MIN_DISK_SIZE_IN_GB`): the size selects nothing about how
/// many records a call publishes.
const DISK_SIZE_IN_GB: i64 = 8;

/// The device path a disk of this suite is exposed at.
const DISK_PATH: &str = "/dev/xvdf";

/// The smallest bucket plan: it selects nothing about the records a call
/// publishes.
const BUCKET_BUNDLE: &str = "small_1_0";

/// The instance port a load balancer of this suite serves on.
const INSTANCE_PORT: i64 = 80;

/// The detail a record whose call acted with no second party reports
/// (`crate::state::OPERATION_DETAILS_NONE`).
const NO_DETAIL: &str = "";

/// One record a row expects, in the order the call must publish them.
#[derive(Debug)]
struct Expected {
    /// The modelled `ResourceType` value of the resource this record is keyed
    /// to.
    resource_type: &'static str,
    /// The name of that resource.
    resource_name: String,
    /// What the record details beside the resource it names.
    details: String,
    /// The `availabilityZone` the record reports: the one zone that holds its
    /// resource, [`EVERY_ZONE`] where the Region as a whole does, or the Region
    /// itself where the work belongs to the Region and to no set of its zones.
    zone: String,
    /// Whether the work the record describes was already finished when the call
    /// returned.
    terminal: bool,
}

impl Expected {
    /// A record keyed to the zonal resource `name`, detailing `details`.
    fn zonal(resource_type: &'static str, name: &str, details: &str, terminal: bool) -> Self {
        Self {
            resource_type,
            resource_name: name.to_string(),
            details: details.to_string(),
            zone: ZONE.to_string(),
            terminal,
        }
    }

    /// A record keyed to the resource `name` that the Region as a whole holds.
    fn regional(resource_type: &'static str, name: &str, details: &str, terminal: bool) -> Self {
        Self {
            resource_type,
            resource_name: name.to_string(),
            details: details.to_string(),
            zone: EVERY_ZONE.to_string(),
            terminal,
        }
    }

    /// A record of work that belongs to the Region itself: the bucket plane
    /// acting, in no one zone and across no set of them.
    fn region_scoped(resource_type: &'static str, name: &str, details: &str) -> Self {
        Self {
            resource_type,
            resource_name: name.to_string(),
            details: details.to_string(),
            zone: REGION.to_string(),
            terminal: true,
        }
    }
}

/// Which call a row makes, and so which resources it changes.
#[derive(Clone, Copy, Debug)]
enum Call {
    /// A disk exposed to an instance: both the disk and the instance change.
    AttachDisk,
    /// The same disk taken off that instance again.
    DetachDisk,
    /// A reserved public address pinned to an instance: the reservation is held
    /// by the Region, the instance by one zone.
    AttachStaticIp,
    /// The same address released from the instance.
    DetachStaticIp,
    /// A snapshot taken OF a disk: the snapshot and its source change.
    SnapshotOfDisk,
    /// A snapshot taken of an INSTANCE's system volume.
    SnapshotOfInstance,
    /// An alarm put on an instance for the first time: the alarm is created and
    /// the instance comes under a watch it was not under before.
    PutNewAlarm,
    /// An instance granted access to a bucket.
    GrantBucketAccess,
    /// That grant taken away again.
    RevokeBucketAccess,
    /// An instance registered with a load balancer.
    AttachToLoadBalancer,
    /// That instance deregistered again.
    DetachFromLoadBalancer,
    /// A second put of an alarm that already exists: it overwrites the alarm's
    /// own configuration and binds the watched resource to nothing new, so only
    /// the alarm changes.
    PutExistingAlarm,
    /// An instance stopped: one resource changes.
    StopInstance,
}

impl Call {
    /// The operation every record this call publishes reports as its
    /// `operationType`.
    fn operation(self) -> &'static str {
        match self {
            Self::AttachDisk => "AttachDisk",
            Self::DetachDisk => "DetachDisk",
            Self::AttachStaticIp => "AttachStaticIp",
            Self::DetachStaticIp => "DetachStaticIp",
            Self::SnapshotOfDisk | Self::SnapshotOfInstance => "CreateDiskSnapshot",
            Self::PutNewAlarm | Self::PutExistingAlarm => "PutAlarm",
            Self::GrantBucketAccess | Self::RevokeBucketAccess => "SetResourceAccessForBucket",
            Self::AttachToLoadBalancer => "AttachInstancesToLoadBalancer",
            Self::DetachFromLoadBalancer => "DetachInstancesFromLoadBalancer",
            Self::StopInstance => "StopInstance",
        }
    }
}

/// One row: the call under test and the names its fixture uses.
#[derive(Debug)]
struct Row {
    case: &'static str,
    call: Call,
}

/// The table. Every row stands its own fixture up on its own emulator, so no row
/// depends on what another left behind.
const ROWS: &[Row] = &[
    Row {
        case: "a disk attached to an instance",
        call: Call::AttachDisk,
    },
    Row {
        case: "a disk taken off a stopped instance",
        call: Call::DetachDisk,
    },
    Row {
        case: "a reserved address pinned to an instance",
        call: Call::AttachStaticIp,
    },
    Row {
        case: "a reserved address released from an instance",
        call: Call::DetachStaticIp,
    },
    Row {
        case: "a snapshot taken of a block storage disk",
        call: Call::SnapshotOfDisk,
    },
    Row {
        case: "a snapshot taken of an instance's system volume",
        call: Call::SnapshotOfInstance,
    },
    Row {
        case: "an alarm put on an instance for the first time",
        call: Call::PutNewAlarm,
    },
    Row {
        case: "an instance granted access to a bucket",
        call: Call::GrantBucketAccess,
    },
    Row {
        case: "an instance's access to a bucket taken away",
        call: Call::RevokeBucketAccess,
    },
    Row {
        case: "an instance registered with a load balancer",
        call: Call::AttachToLoadBalancer,
    },
    Row {
        case: "an instance deregistered from a load balancer",
        call: Call::DetachFromLoadBalancer,
    },
    Row {
        case: "a second put of an alarm that already exists",
        call: Call::PutExistingAlarm,
    },
    Row {
        case: "an instance stopped",
        call: Call::StopInstance,
    },
];

/// The names one row's fixture uses.
const INSTANCE: &str = "pair-host";
const DISK: &str = "pair-disk";
const SNAPSHOT: &str = "pair-snapshot";
const ADDRESS: &str = "pair-address";
const ALARM: &str = "pair-alarm";
const BUCKET: &str = "pair-bucket";
const BALANCER: &str = "pair-balancer";

/// Stand `row`'s fixture up, make its call, and answer the response beside the
/// records the call must have published.
async fn run(emulator: &Emulator, row: &Row) -> (Value, Vec<Expected>) {
    match row.call {
        Call::AttachDisk => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            create_available_disk(emulator, DISK, ZONE, DISK_SIZE_IN_GB).await;
            let answered = attach_disk(emulator).await;
            (
                answered,
                vec![
                    Expected::zonal("Disk", DISK, INSTANCE, false),
                    Expected::zonal("Instance", INSTANCE, DISK, false),
                ],
            )
        }
        Call::DetachDisk => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            create_available_disk(emulator, DISK, ZONE, DISK_SIZE_IN_GB).await;
            attach_disk(emulator).await;
            // A disk comes off a STOPPED instance, so the detach is reached
            // through the stop.
            emulator
                .ok("StopInstance", json!({"instanceName": INSTANCE}))
                .await;
            wait_for_instance_state(emulator, INSTANCE, "stopped").await;
            let answered = emulator.ok("DetachDisk", json!({"diskName": DISK})).await;
            (
                answered,
                vec![
                    Expected::zonal("Disk", DISK, INSTANCE, false),
                    Expected::zonal("Instance", INSTANCE, DISK, false),
                ],
            )
        }
        Call::AttachStaticIp => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            allocate(emulator).await;
            let answered = attach_static_ip(emulator).await;
            (
                answered,
                vec![
                    Expected::regional("StaticIp", ADDRESS, INSTANCE, true),
                    Expected::zonal("Instance", INSTANCE, ADDRESS, true),
                ],
            )
        }
        Call::DetachStaticIp => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            allocate(emulator).await;
            attach_static_ip(emulator).await;
            let answered = detach_static_ip(emulator).await;
            (
                answered,
                vec![
                    Expected::regional("StaticIp", ADDRESS, INSTANCE, true),
                    Expected::zonal("Instance", INSTANCE, ADDRESS, true),
                ],
            )
        }
        Call::SnapshotOfDisk => {
            create_available_disk(emulator, DISK, ZONE, DISK_SIZE_IN_GB).await;
            let answered = emulator
                .ok(
                    "CreateDiskSnapshot",
                    json!({"diskSnapshotName": SNAPSHOT, "diskName": DISK}),
                )
                .await;
            (
                answered,
                vec![
                    // A snapshot is not pinned to a zone; the source it was
                    // taken of is.
                    Expected::regional("DiskSnapshot", SNAPSHOT, DISK, false),
                    Expected::zonal("Disk", DISK, SNAPSHOT, false),
                ],
            )
        }
        Call::SnapshotOfInstance => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            let answered = emulator
                .ok(
                    "CreateDiskSnapshot",
                    json!({"diskSnapshotName": SNAPSHOT, "instanceName": INSTANCE}),
                )
                .await;
            (
                answered,
                vec![
                    Expected::regional("DiskSnapshot", SNAPSHOT, INSTANCE, false),
                    Expected::zonal("Instance", INSTANCE, SNAPSHOT, false),
                ],
            )
        }
        Call::PutNewAlarm => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            let answered = put_alarm(emulator).await;
            (
                answered,
                vec![
                    // An alarm watches a metric of its Region, pinned to no zone
                    // of it; the resource it watches runs in one.
                    Expected::regional("Alarm", ALARM, INSTANCE, true),
                    Expected::zonal("Instance", INSTANCE, ALARM, true),
                ],
            )
        }
        Call::PutExistingAlarm => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            put_alarm(emulator).await;
            let answered = put_alarm(emulator).await;
            (
                answered,
                vec![Expected::regional("Alarm", ALARM, INSTANCE, true)],
            )
        }
        Call::GrantBucketAccess => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            let store = create_bucket(emulator).await;
            let answered = set_bucket_access(emulator, "allow").await;
            (
                answered,
                vec![
                    // The bucket is the resource the call is about — "sets the
                    // Lightsail resources that can access the specified bucket"
                    // — so its own entry comes first and the instance whose
                    // access was set is the mirror.
                    Expected::region_scoped("Bucket", BUCKET, &store),
                    Expected::region_scoped("Instance", INSTANCE, &store),
                ],
            )
        }
        Call::RevokeBucketAccess => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            let store = create_bucket(emulator).await;
            set_bucket_access(emulator, "allow").await;
            let answered = set_bucket_access(emulator, "deny").await;
            (
                answered,
                vec![
                    Expected::region_scoped("Bucket", BUCKET, &store),
                    Expected::region_scoped("Instance", INSTANCE, &store),
                ],
            )
        }
        Call::AttachToLoadBalancer => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            create_load_balancer(emulator, REGION, BALANCER, INSTANCE_PORT).await;
            wait_for_load_balancer_state(emulator, REGION, BALANCER, "active").await;
            let answered = register(emulator, "AttachInstancesToLoadBalancer").await;
            (
                answered,
                vec![
                    // A load balancer is spread across the zones of its Region,
                    // and the work of registering with it is the Region's.
                    Expected::regional("LoadBalancer", BALANCER, INSTANCE, false),
                    Expected::regional("Instance", INSTANCE, BALANCER, false),
                ],
            )
        }
        Call::DetachFromLoadBalancer => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            create_load_balancer(emulator, REGION, BALANCER, INSTANCE_PORT).await;
            wait_for_load_balancer_state(emulator, REGION, BALANCER, "active").await;
            register(emulator, "AttachInstancesToLoadBalancer").await;
            let answered = register(emulator, "DetachInstancesFromLoadBalancer").await;
            (
                answered,
                vec![
                    Expected::regional("LoadBalancer", BALANCER, INSTANCE, false),
                    Expected::regional("Instance", INSTANCE, BALANCER, false),
                ],
            )
        }
        Call::StopInstance => {
            create_running_instance(emulator, INSTANCE, ZONE).await;
            let answered = emulator
                .ok("StopInstance", json!({"instanceName": INSTANCE}))
                .await;
            (
                answered,
                vec![Expected::zonal("Instance", INSTANCE, NO_DETAIL, false)],
            )
        }
    }
}

/// Expose this suite's disk to its instance.
async fn attach_disk(emulator: &Emulator) -> Value {
    emulator
        .ok(
            "AttachDisk",
            json!({"diskName": DISK, "instanceName": INSTANCE, "diskPath": DISK_PATH}),
        )
        .await
}

/// Reserve this suite's public address in [`REGION`].
async fn allocate(emulator: &Emulator) {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "AllocateStaticIp",
            json!({"staticIpName": ADDRESS}),
        )
        .await;
}

/// Pin the reserved address to this suite's instance.
async fn attach_static_ip(emulator: &Emulator) -> Value {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "AttachStaticIp",
            json!({"staticIpName": ADDRESS, "instanceName": INSTANCE}),
        )
        .await
}

/// Release the reserved address.
async fn detach_static_ip(emulator: &Emulator) -> Value {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "DetachStaticIp",
            json!({"staticIpName": ADDRESS}),
        )
        .await
}

/// Put this suite's alarm on its instance.
async fn put_alarm(emulator: &Emulator) -> Value {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "PutAlarm",
            json!({
                "alarmName": ALARM,
                "monitoredResourceName": INSTANCE,
                "metricName": "CPUUtilization",
                "comparisonOperator": "GreaterThanThreshold",
                "threshold": 10.0,
                "evaluationPeriods": 2,
            }),
        )
        .await
}

/// Create this suite's bucket in [`REGION`], answering the store the
/// object-storage plane serves it from — the handle it minted for the bucket's
/// record, which is what the entries of that plane's calls detail.
async fn create_bucket(emulator: &Emulator) -> String {
    let created = emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateBucket",
            json!({"bucketName": BUCKET, "bundleId": BUCKET_BUNDLE}),
        )
        .await;
    crate::bucket_store_identity::bucket_store_handle(&created["bucket"]).unwrap_or_else(|| {
        panic!("expected a bucket record to read the store handle off, got {created:?}")
    })
}

/// Set this suite's instance's access to its bucket to `access`.
async fn set_bucket_access(emulator: &Emulator, access: &str) -> Value {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "SetResourceAccessForBucket",
            json!({"bucketName": BUCKET, "resourceName": INSTANCE, "access": access}),
        )
        .await
}

/// Register this suite's instance with its load balancer, or deregister it.
async fn register(emulator: &Emulator, operation: &str) -> Value {
    emulator
        .ok_at(
            None,
            Some(REGION),
            operation,
            json!({"loadBalancerName": BALANCER, "instanceNames": [INSTANCE]}),
        )
        .await
}

/// The `operations` list of `answered`.
fn operations(case: &str, answered: &Value) -> Vec<Value> {
    answered["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an operations list, got {answered:?}"))
        .clone()
}

/// The operation-log entries `GetOperationsForResource` reports for `name`.
async fn history(emulator: &Emulator, name: &str) -> Vec<Value> {
    emulator
        .ok(
            "GetOperationsForResource",
            json!({"resourceName": name}),
        )
        .await["operations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: a call answers ONE operation-log record per resource its work changed —
/// the resource it acts on first, then the mirror record keyed to the counterpart
/// — each keyed to its own resource, located at that resource's own scope,
/// detailing the counterpart, and carrying the call's own operation type and
/// status. A call that changed one resource answers the one record for it.
#[tokio::test]
async fn a_call_publishes_one_operation_record_per_changed_resource() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        let (answered, expected) = run(&emulator, row).await;
        let records = operations(case, &answered);
        assert_eq!(
            records.len(),
            expected.len(),
            "case {case}: expected one record per changed resource ({expected:?}), got \
             {records:?}"
        );

        let mut ids: Vec<String> = Vec::new();
        for (record, want) in records.iter().zip(&expected) {
            assert_eq!(
                (
                    record["operationType"].as_str(),
                    record["resourceType"].as_str(),
                    record["resourceName"].as_str(),
                    record["operationDetails"].as_str(),
                    record["location"]["availabilityZone"].as_str(),
                    record["location"]["regionName"].as_str(),
                    record["isTerminal"].as_bool(),
                    record["status"].as_str(),
                ),
                (
                    Some(row.call.operation()),
                    Some(want.resource_type),
                    Some(want.resource_name.as_str()),
                    Some(want.details.as_str()),
                    Some(want.zone.as_str()),
                    Some(REGION),
                    Some(want.terminal),
                    Some(if want.terminal {
                        "Succeeded"
                    } else {
                        "Started"
                    }),
                ),
                "case {case}: expected the record {want:?}, got {record:?}"
            );
            let id = record["id"].as_str().unwrap_or_default().to_string();
            assert!(
                is_uuid_shaped(&id) && !ids.contains(&id),
                "case {case}: every record is its own, with a uuid-shaped id; got {id:?} \
                 after {ids:?}"
            );
            ids.push(id);
        }

        // Every record the call answered is a record the LOG holds: read back by
        // its id, and found in the operation history of the resource it is keyed
        // to — which is how a client watching the counterpart learns the change
        // happened at all.
        for (id, want) in ids.iter().zip(&expected) {
            let read_back = emulator
                .ok("GetOperation", json!({"operationId": id}))
                .await["operation"]
                .clone();
            assert_eq!(
                (
                    read_back["resourceName"].as_str(),
                    read_back["resourceType"].as_str(),
                    read_back["operationDetails"].as_str(),
                    read_back["operationType"].as_str(),
                ),
                (
                    Some(want.resource_name.as_str()),
                    Some(want.resource_type),
                    Some(want.details.as_str()),
                    Some(row.call.operation()),
                ),
                "case {case}: expected the log to hold the record {want:?}, got {read_back:?}"
            );
            let history = history(&emulator, &want.resource_name).await;
            assert!(
                history
                    .iter()
                    .any(|entry| entry["id"].as_str() == Some(id.as_str())),
                "case {case}: expected {id} in the operation history of \
                 {}, got {history:?}",
                want.resource_name
            );
        }
    }
}
