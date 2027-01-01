// SPDX-License-Identifier: CC0-1.0

//! The volume type a launch's ROOT device may be of, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: "Throughput Optimized HDD (st1) and Cold HDD (sc1) volumes can't be
//! used as boot volumes" (`CreateVolumeRequest$VolumeType`). A `RunInstances` whose ROOT device
//! would be a volume of one of those types names an instance that could never come up, so it is
//! refused `BootForVolumeTypeUnsupported` and creates neither an instance nor a volume; the
//! same type on any OTHER device is served, a volume nothing boots from being free to be of any
//! type.
//!
//! The refusal is raised while the launch is VALIDATED — before the `DryRun` verdict, so a
//! probe of such a launch is told what is wrong with it rather than that it would have
//! succeeded — and it holds wherever the mapping comes from, because the rule is about the
//! device the launch would really create: the request's own `BlockDeviceMappings`, the mapping
//! an AMI was REGISTERED with, and the mapping a LAUNCH TEMPLATE version holds. Neither
//! `RegisterImage` nor `CreateLaunchTemplate` refuses the mapping itself — storing a mapping is
//! not booting from it — which is why each of those rows registers or stores it and then
//! launches.
//!
//! The rows span what the rule generalises over rather than one recorded launch: the volume
//! type (both HDD types, and the SSD and magnetic types a boot volume may be of), the device the
//! type is named on (the AMI's own root device and a data device beside it), where the mapping
//! came from (the request, the AMI, the launch template version), and whether the launch is a
//! probe.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::launch_root_block_device::{
    held_counts, launch, mapping, root_device_of_a_launch, UNHELD_AMI,
};
use super::wire::Param;

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The code EC2 refuses an unbootable root volume type with. Spelled out here rather than
/// imported from the service: a suite reading the implementation's own constant would pass by
/// agreeing with itself.
const BOOT_FOR_VOLUME_TYPE_UNSUPPORTED: &str = "BootForVolumeTypeUnsupported";

/// The size the HDD rows ask for: "st1 and sc1: 125 - 16,384 GiB"
/// (`CreateVolumeRequest$Size`), so a row is refused for the TYPE rather than for a size that
/// type does not take.
const HDD_SIZE: &str = "125";

/// A data device beside the AMI's own root one.
const DATA_DEVICE: &str = "/dev/sdf";

/// The whole sentence EC2 states for the refusal: fixed text apart from the type the request
/// asked for, and the catalog of the types a boot volume may be of — the modelled `VolumeType`
/// enum (`smithy_query(query="shape",shape="VolumeType")`: standard, io1, io2, gp2, sc1, st1,
/// gp3, gp3a, io2a) less the two HDD types the documentation above excludes, in the order EC2
/// lists them.
fn unbootable(volume_type: &str) -> String {
    format!(
        "The {volume_type} volume type cannot be used for boot volumes. \
         Please use a supported boot volume type: standard,io1,gp2,io2,gp3,gp3a,io2a."
    )
}

fn p(name: &str, value: &str) -> Param {
    (name.to_string(), value.to_string())
}

/// One call that must be served, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert that `status`/`body` is the refusal an unbootable root volume type earns, and that
/// the account holds exactly what it held before.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    volume_type: &str,
    before: (usize, usize),
    status: u16,
    body: &str,
) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, BOOT_FOR_VOLUME_TYPE_UNSUPPORTED),
        "case {case:?}: expected 400 {BOOT_FOR_VOLUME_TYPE_UNSUPPORTED}, got {status} with \
         body {body}"
    );
    assert_eq!(
        error_message(body),
        unbootable(volume_type),
        "case {case:?}: expected the whole sentence, got {:?}",
        error_message(body)
    );
    assert_eq!(
        held_counts(router, case).await,
        before,
        "case {case:?}: a refused launch must create neither an instance nor a volume"
    );
}

/// RULE: the HDD volume types cannot be a launch's ROOT device, whichever device of the launch
/// names them and whether or not the launch is only a probe.
#[tokio::test]
async fn an_hdd_volume_type_on_the_root_device_cannot_boot() {
    let (router, _engine) = super::ec2_query::emulator();
    let root_device = root_device_of_a_launch(&router, "the probe launch", UNHELD_AMI).await;

    /// One row: the device the type is named on, the type, whether the launch is a probe, and
    /// the type the launch must be refused for (`None` where it must be served).
    struct Row<'r> {
        case: &'static str,
        device: &'r str,
        volume_type: &'static str,
        size: &'static str,
        probe: bool,
        refused_for: Option<&'static str>,
    }
    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "a cold HDD root volume",
            device: root_device.as_str(),
            volume_type: "sc1",
            size: HDD_SIZE,
            probe: false,
            refused_for: Some("sc1"),
        },
        Row {
            case: "a throughput optimized HDD root volume",
            device: root_device.as_str(),
            volume_type: "st1",
            size: HDD_SIZE,
            probe: false,
            refused_for: Some("st1"),
        },
        Row {
            case: "a cold HDD root volume behind a DryRun, which is validated all the same",
            device: root_device.as_str(),
            volume_type: "sc1",
            size: HDD_SIZE,
            probe: true,
            refused_for: Some("sc1"),
        },
        Row {
            case: "a cold HDD DATA volume, which nothing boots from",
            device: DATA_DEVICE,
            volume_type: "sc1",
            size: HDD_SIZE,
            probe: false,
            refused_for: None,
        },
        Row {
            case: "a throughput optimized HDD DATA volume",
            device: DATA_DEVICE,
            volume_type: "st1",
            size: HDD_SIZE,
            probe: false,
            refused_for: None,
        },
        Row {
            case: "a general purpose SSD root volume",
            device: root_device.as_str(),
            volume_type: "gp3",
            size: "40",
            probe: false,
            refused_for: None,
        },
        Row {
            case: "a magnetic root volume",
            device: root_device.as_str(),
            volume_type: "standard",
            size: "40",
            probe: false,
            refused_for: None,
        },
        Row {
            case: "a provisioned IOPS SSD root volume",
            device: root_device.as_str(),
            volume_type: "io2",
            size: "40",
            probe: false,
            refused_for: None,
        },
    ];

    for row in rows {
        let Row {
            case,
            device,
            volume_type,
            size,
            probe,
            refused_for,
        } = row;
        let before = held_counts(&router, case).await;
        let mut fields = mapping(device, &[("VolumeType", volume_type), ("VolumeSize", size)]);
        if probe {
            fields.push(p("DryRun", "true"));
        }
        let (status, body) = launch(&router, UNHELD_AMI, &fields).await;

        match refused_for {
            Some(volume_type) => {
                assert_refused(&router, case, volume_type, before, status, &body).await;
            }
            None if probe => unreachable!("every probe row of this table is refused"),
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the launch must be served, got {status} with body {body}"
                );
                assert!(
                    element(&body, "instanceId").is_some(),
                    "case {case:?}: the served launch must report its instance, got {body}"
                );
            }
        }
    }
}

/// RULE, through the two other places a launch's root mapping comes from: an AMI registered
/// with that mapping, and a launch template version holding it. Both are STORED without
/// complaint and the launch from either is refused.
#[tokio::test]
async fn a_stored_unbootable_root_mapping_is_refused_at_launch() {
    let (router, _engine) = super::ec2_query::emulator();
    let root_device = root_device_of_a_launch(&router, "the probe launch", UNHELD_AMI).await;

    // The AMI-sourced mapping: `RegisterImage` stores the root device as a cold HDD volume and
    // reports the image it minted.
    let case = "an AMI registered with a cold HDD root device";
    let registered = ok(
        &router,
        case,
        "RegisterImage",
        &[
            p("Name", "cold-hdd-root"),
            p("RootDeviceName", &root_device),
            p("BlockDeviceMapping.1.DeviceName", &root_device),
            p("BlockDeviceMapping.1.Ebs.VolumeType", "sc1"),
            p("BlockDeviceMapping.1.Ebs.VolumeSize", HDD_SIZE),
        ],
    )
    .await;
    let image_id = element(&registered, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the register must mint an AMI: {registered}"));
    // The image really carries that mapping, read back through the describe rather than
    // assumed: it is what the launch below is refused for.
    let described = ok(
        &router,
        case,
        "DescribeImages",
        &super::ec2_query::indexed("ImageId", &[&image_id]),
    )
    .await;
    assert!(
        described.contains("sc1"),
        "case {case:?}: the registered AMI must report its cold HDD root device, got {described}"
    );

    let before = held_counts(&router, case).await;
    // The launch names NO mapping of its own: the type comes from the AMI the launch resolved.
    let (status, body) = launch(&router, &image_id, &[]).await;
    assert_refused(&router, case, "sc1", before, status, &body).await;

    // The launch-template-sourced mapping: the version stores it, and a launch naming that
    // version is refused.
    let case = "a launch template version holding a cold HDD root device";
    let template = ok(
        &router,
        case,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", "cold-hdd-root-template"),
            p("LaunchTemplateData.ImageId", UNHELD_AMI),
            p(
                "LaunchTemplateData.BlockDeviceMapping.1.DeviceName",
                &root_device,
            ),
            p("LaunchTemplateData.BlockDeviceMapping.1.Ebs.VolumeType", "sc1"),
            p(
                "LaunchTemplateData.BlockDeviceMapping.1.Ebs.VolumeSize",
                HDD_SIZE,
            ),
        ],
    )
    .await;
    let template_id = element(&template, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a template: {template}"));

    let before = held_counts(&router, case).await;
    let (status, body) = call(
        &router,
        REGION,
        "RunInstances",
        &[
            p("LaunchTemplate.LaunchTemplateId", &template_id),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_refused(&router, case, "sc1", before, status, &body).await;
}

/// The catalog the refusal names is the modelled `VolumeType` enum less the two HDD types, so
/// the sentence cannot fall behind the model: every type the service publishes is either one a
/// boot volume may be of or one of the two the documentation excludes.
#[test]
fn the_supported_boot_catalog_is_the_modelled_one_less_the_hdd_types() {
    let sentence = unbootable("sc1");
    let (_clause, listed) = sentence
        .rsplit_once(": ")
        .expect("the sentence lists the supported types after a colon");
    let mut named: Vec<&str> = listed.trim_end_matches('.').split(',').collect();
    let mut expected: Vec<&str> = ec2::ops::types::VOLUME_TYPE_VALUES
        .iter()
        .copied()
        .filter(|volume_type| !["sc1", "st1"].contains(volume_type))
        .collect();
    named.sort_unstable();
    expected.sort_unstable();
    assert_eq!(
        named, expected,
        "case 'the supported-boot catalog': expected the modelled volume types less the HDD \
         ones, got {named:?} out of {sentence:?}"
    );
}
