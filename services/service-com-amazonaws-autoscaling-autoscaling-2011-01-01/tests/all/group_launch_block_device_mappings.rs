// SPDX-License-Identifier: CC0-1.0

//! The Amazon EBS devices an instance an Auto Scaling group launched holds, which are the ones
//! the launch-template version it was launched from maps.
//!
//! RULE under test: "the block device mapping, which defines the EBS volumes […] to attach to
//! the instance at launch" (`RequestLaunchTemplateData$BlockDeviceMappings`) applies to EVERY
//! launch made from that version, whoever makes it — so an instance a capacity change launches
//! holds a volume at EACH device the version maps, not only at the AMI's root device, and each
//! carries the `DeleteOnTermination` that mapping states ("indicates whether the EBS volume is
//! deleted on instance termination", `EbsBlockDevice$DeleteOnTermination`, whose default for a
//! volume created at launch is to delete it). The flag is answered when the instance's
//! termination completes: a volume marked to go is GONE from the account, and one marked
//! otherwise outlives the instance and is no longer attached to anything.
//!
//! The rows span what the rule generalises over: HOW MANY devices the version maps beside the
//! root one, and what each says about termination — `true`, `false`, and the member left out
//! altogether, which is the documented default.
//!
//! Both services are mounted on ONE engine and driven over their own wire protocols — awsQuery
//! for Auto Scaling, ec2Query for Amazon EC2 — so every assertion is made where a client makes
//! it. Every wait looks again until the condition holds, never for a fixed span.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_query, element_body, emulator, p, query, tag_value, tag_values,
    SEEDED_IMAGE_ID, SEEDED_INSTANCE_TYPE,
};

/// How long a case keeps looking for a condition the clock owes before calling it a failure —
/// generous on purpose, so a loaded host is never the reason a case fails.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look waits before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// One device the version maps beside the AMI's root one: the device name, the size the
/// mapping states, and what it says about termination — `None` for a mapping that leaves the
/// member out.
struct Device {
    device_name: &'static str,
    volume_size: &'static str,
    delete_on_termination: Option<bool>,
}

/// The devices every group in this suite maps: one kept past termination, one deleted with the
/// instance, and one that states nothing about it.
const DEVICES: &[Device] = &[
    Device {
        device_name: "/dev/xvdf",
        volume_size: "10",
        delete_on_termination: Some(true),
    },
    Device {
        device_name: "/dev/xvdg",
        volume_size: "12",
        delete_on_termination: Some(false),
    },
    Device {
        device_name: "/dev/xvdh",
        volume_size: "14",
        delete_on_termination: None,
    },
];

impl Device {
    /// Whether the volume this mapping creates goes with the instance: the flag it states, or
    /// the documented default for a volume a launch creates where it states none.
    fn deleted_with_the_instance(&self) -> bool {
        self.delete_on_termination.unwrap_or(true)
    }
}

/// Create the launch template every group here launches from: the image and instance type the
/// harness uses, plus one mapping per [`DEVICES`] entry.
async fn create_template(router: &MultiServiceRouter, name: &str) {
    let mut params = vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", SEEDED_IMAGE_ID),
        p("LaunchTemplateData.InstanceType", SEEDED_INSTANCE_TYPE),
    ];
    for (index, device) in DEVICES.iter().enumerate() {
        let prefix = format!("LaunchTemplateData.BlockDeviceMapping.{}", index + 1);
        params.push(p(&format!("{prefix}.DeviceName"), device.device_name));
        params.push(p(&format!("{prefix}.Ebs.VolumeSize"), device.volume_size));
        if let Some(flag) = device.delete_on_termination {
            params.push(p(
                &format!("{prefix}.Ebs.DeleteOnTermination"),
                flag.to_string(),
            ));
        }
    }
    let (status, body) = ec2_query(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplate for {name:?} expected 200, got {status}: {body}"
    );
}

/// Create a group of capacity one from `template` and answer the id of the member it launched,
/// looked for again until the group reports it.
async fn launched_member(router: &MultiServiceRouter, group: &str, template: &str) -> String {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "1"),
        p("AvailabilityZones.member.1", "us-west-2a"),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup for {group:?} expected 200, got {status}: {body}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "DescribeAutoScalingGroups for {group:?} expected 200, got {status}: {body}"
        );
        let members = tag_values(&body, "InstanceId");
        if let Some(member) = members.first() {
            return member.clone();
        }
        assert!(
            Instant::now() < deadline,
            "the group {group:?} must launch its one member, got {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The block device mappings `DescribeInstances` reports for `instance_id`:
/// `(device name, volume id, DeleteOnTermination)` per entry, in the order the report lists
/// them.
async fn reported_mappings(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> Vec<(String, String, String)> {
    let (status, body) = ec2_query(
        router,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances for {instance_id} expected 200, got {status}: {body}"
    );
    let Some(mapping) = element_body(&body, "blockDeviceMapping") else {
        return Vec::new();
    };
    mapping
        .split("<item>")
        .skip(1)
        .filter_map(|block| block.split("</item>").next())
        .map(|item| {
            (
                tag_value(item, "deviceName"),
                tag_value(item, "volumeId"),
                tag_value(item, "deleteOnTermination"),
            )
        })
        .collect()
}

/// Look again at the instance until it reports a mapping for every device the version named
/// plus its root one, and answer what it then reports.
async fn settled_mappings(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> Vec<(String, String, String)> {
    let wanted = DEVICES.len() + 1;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mappings = reported_mappings(router, case, instance_id).await;
        if mappings.len() >= wanted {
            return mappings;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the instance {instance_id} must hold {wanted} device(s) — its root \
             device and every device the version maps — got {mappings:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Whether the account still holds the volume `volume_id`, and the state it reports.
async fn volume_state(router: &MultiServiceRouter, case: &str, volume_id: &str) -> Option<String> {
    let (status, body) = ec2_query(router, "DescribeVolumes", &[p("VolumeId.1", volume_id)]).await;
    if status == 400 {
        // The volume is gone, which `DescribeVolumes` answers as a volume it does not hold.
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeVolumes for {volume_id} expected 200 or 400, got {status}: {body}"
    );
    let reported = tag_value(&body, "volumeId");
    if reported.is_empty() {
        return None;
    }
    Some(tag_value(&body, "status"))
}

/// RULE: every device the version maps reaches the instance the group launches, with the
/// `DeleteOnTermination` the mapping states, and the group's termination deletes exactly the
/// volumes marked to go with the instance.
#[tokio::test]
async fn a_group_instance_holds_every_device_its_version_maps() {
    let case = "a version mapping three devices beside the AMI's root one";
    let (router, _engine) = emulator();
    let template = "lt-group-block-devices";
    create_template(&router, template).await;
    let group = "asg-group-block-devices";
    let instance_id = launched_member(&router, group, template).await;

    let mappings = settled_mappings(&router, case, &instance_id).await;
    let devices: Vec<String> = mappings
        .iter()
        .map(|(device, _, _)| device.clone())
        .collect();
    // The root device is whichever one the AMI contributed: the entry that is not one of the
    // devices the version named, read back rather than written out here.
    let root: Vec<&String> = devices
        .iter()
        .filter(|device| {
            !DEVICES
                .iter()
                .any(|mapped| mapped.device_name == device.as_str())
        })
        .collect();
    assert_eq!(
        root.len(),
        1,
        "case {case:?}: the instance must hold exactly one device beside the mapped ones — its \
         AMI's root device — got {mappings:?}"
    );
    for device in DEVICES {
        let held = mappings
            .iter()
            .find(|(name, _, _)| name == device.device_name)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the instance must hold a volume at {}, got {mappings:?}",
                    device.device_name
                )
            });
        assert_eq!(
            held.2,
            device.deleted_with_the_instance().to_string(),
            "case {case:?}: the device {} must report the DeleteOnTermination the version \
             states, got {held:?}",
            device.device_name
        );
        assert!(
            !held.1.is_empty(),
            "case {case:?}: the device {} must name the volume it holds, got {held:?}",
            device.device_name
        );
    }

    // The sizes each mapping states reach the volumes themselves, so the devices are volumes of
    // the account rather than entries in a report.
    for device in DEVICES {
        let volume_id = mappings
            .iter()
            .find(|(name, _, _)| name == device.device_name)
            .map(|(_, volume_id, _)| volume_id.clone())
            .unwrap_or_default();
        let (status, body) =
            ec2_query(&router, "DescribeVolumes", &[p("VolumeId.1", &volume_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeVolumes for {volume_id} expected 200, got {status}: {body}"
        );
        assert_eq!(
            tag_value(&body, "size"),
            device.volume_size,
            "case {case:?}: the volume at {} must be the size the version states, got {body}",
            device.device_name
        );
    }

    // And the termination answers each flag: the group terminates its member, and the volumes
    // marked to go with it are gone while the one marked otherwise is still held — no longer
    // attached to anything, which is what `available` reports.
    let kept: Vec<(&str, String)> = DEVICES
        .iter()
        .filter(|device| !device.deleted_with_the_instance())
        .map(|device| {
            let volume_id = mappings
                .iter()
                .find(|(name, _, _)| name == device.device_name)
                .map(|(_, volume_id, _)| volume_id.clone())
                .unwrap_or_default();
            (device.device_name, volume_id)
        })
        .collect();
    let doomed: Vec<(String, String)> = mappings
        .iter()
        .filter(|(name, _, _)| {
            DEVICES
                .iter()
                .find(|device| device.device_name == name.as_str())
                .is_none_or(Device::deleted_with_the_instance)
        })
        .map(|(name, volume_id, _)| (name.clone(), volume_id.clone()))
        .collect();

    let (status, body) = query(
        &router,
        "TerminateInstanceInAutoScalingGroup",
        &[
            ("InstanceId", instance_id.as_str()),
            ("ShouldDecrementDesiredCapacity", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must terminate its member, got {status}: {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut gone = true;
        for (device, volume_id) in &doomed {
            if volume_state(&router, case, volume_id).await.is_some() {
                gone = false;
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: the volume {volume_id} at {device} must be deleted with the \
                     instance"
                );
            }
        }
        if gone {
            break;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
    for (device, volume_id) in &kept {
        let state = volume_state(&router, case, volume_id).await;
        assert_eq!(
            state.as_deref(),
            Some("available"),
            "case {case:?}: the volume {volume_id} at {device} must outlive the instance, \
             attached to nothing"
        );
    }
}
