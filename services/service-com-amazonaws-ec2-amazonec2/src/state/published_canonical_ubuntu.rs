// SPDX-License-Identifier: CC0-1.0

//! The Ubuntu Server images Canonical publishes, and the public Systems Manager parameter
//! each one's id is published under.
//!
//! ONE ROW PER PUBLISHED BUILD. "The images available to you include public images"
//! (`DescribeImages`), and the public images a fresh account sees are not only Amazon's own
//! distribution: AWS publishes the Ubuntu Server builds Canonical curates under the same
//! `amazon` owner alias as the enterprise Linux distributions beside them
//! ([`super::published_distributions`]), and the current build of each supported LTS release is
//! published in Parameter Store under Canonical's own `/aws/service/canonical/ubuntu/…`
//! hierarchy, the way Amazon publishes its own families under
//! `/aws/service/ami-amazon-linux-latest/` ([`super::published_amazon_linux`]).
//!
//! That hierarchy is how a client launches an Ubuntu node without hardcoding a per-Region id,
//! which is what an estate of mixed-platform managed nodes does: the SSM Agent is published
//! for Amazon Linux, Windows Server and Ubuntu alike, so a template that declares one node per
//! platform resolves its Ubuntu image through this hierarchy. A release with no row here is a
//! name that resolves to NOTHING, and an `ImageId` that resolved to nothing is no AMI at all —
//! so the launch is refused and, for a stack, the resource fails and the deployment rolls back.
//!
//! WHICH releases, builds and dates are published is service-published data that no model
//! describes: recorded behaviour, so the table carries what is published rather than anything
//! derived. The name and parameter forms are Canonical's own:
//!
//! ```text
//! ubuntu/images/hvm-ssd[-gp3]/ubuntu-<codename>-<release>-<architecture>-server-<build date>
//! /aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/ebs-<volume type>/ami-id
//! ```
//!
//! and the same parameter is published under the release's CODENAME as well as its number
//! ([`UBUNTU_PUBLIC_SSM_PARAMETER_ALIASES`]), which is a second name for the one image rather
//! than a second image.//!
//! No id and no owner is written here: a row is an [`ImageSpec`] of the published catalog
//! ([`super::published_image_specs`]) like every other, so the ids these images report are
//! minted by the one writer ([`super::ComAmazonawsEc2Amazonec2State::insert_image`]) and are
//! AMIs the account can really describe and launch.

use super::images_and_zone_facts::published_amazon_image;
use super::published_amazon_linux::hvm_boot_mode;
use super::{ImageSpec, IMAGE_ROOT_DEVICE_TYPE_EBS};

/// The level of the public `aws/service/` namespace Canonical publishes its Ubuntu AMI
/// hierarchy at.
pub const UBUNTU_ALIAS_NAMESPACE: &str = "/aws/service/canonical/ubuntu";

/// The product the published hierarchy names the full Server build under — the one this
/// catalog holds, Ubuntu Server being what a managed node runs.
const UBUNTU_PRODUCT_SERVER: &str = "server";

/// The leaf of the hierarchy that carries the AMI's id, as Canonical publishes it.
const AMI_ID_LEAF: &str = "ami-id";

/// The root device name a published Ubuntu image reports (`Image$RootDeviceName`): Canonical's
/// builds boot from `/dev/sda1`, where Amazon's Linux families report `/dev/xvda`
/// ([`super::LINUX_ROOT_DEVICE_NAME`]).
const UBUNTU_ROOT_DEVICE_NAME: &str = "/dev/sda1";

/// The 64-bit x86 architecture, as a published Ubuntu name spells it — Debian's own word for
/// it, which is not the `Image$Architecture` value (`x86_64`).
const NAME_ARCHITECTURE_AMD64: &str = "amd64";

/// The 64-bit Arm architecture, spelled the same way in a published name and in
/// `Image$Architecture`.
const NAME_ARCHITECTURE_ARM64: &str = "arm64";

/// One published Ubuntu Server build.
struct UbuntuBuild {
    /// The release as the published name and the parameter hierarchy spell it (`22.04`).
    release: &'static str,
    /// The release's codename, which its name carries and which the hierarchy publishes the
    /// same parameter under (`jammy`).
    codename: &'static str,
    /// `Image$Architecture`.
    architecture: &'static str,
    /// The architecture as the published name and the hierarchy spell it.
    name_architecture: &'static str,
    /// The EBS volume type the build's root volume is created as, which its name and its
    /// parameter path both carry (`gp2`, `gp3`).
    volume_type: &'static str,
    /// The `YYYYMMDD` build date the published name carries.
    build: &'static str,
    /// `Image$CreationDate`, carrying that same build date so the two cannot name two
    /// different builds.
    creation_date: &'static str,
}

/// Every Ubuntu Server build the catalog publishes: the LTS releases Canonical publishes a
/// current build of, in each architecture it builds them for, and in the root-volume type it
/// publishes that release under — the gp2 builds of the older releases and the gp3 builds
/// Canonical publishes the newest one as.
///
/// ONE ROOT-VOLUME TYPE PER RELEASE: Canonical republishes a release's hierarchy under the
/// volume type its current builds are made with, so a release is published under `ebs-gp2`
/// or under `ebs-gp3` and not under both — a name in the other form is a name that resolves
/// to nothing (RECORDED BEHAVIOUR: corpus `simparity-wire-aws-v1`, fixture
/// `ssm-catalog-get-parameters-by-path-os-images`, whose read of the 22.04 hierarchy
/// enumerates its `ebs-gp2` names and no `ebs-gp3` one).
///
/// One release's builds carry one build date and are published minutes apart, which is what
/// their times of day carry — so "the newest `CreationDate` of the images matching a name
/// pattern" picks the same build on every run.
const UBUNTU_BUILDS: &[UbuntuBuild] = &[
    UbuntuBuild {
        release: "24.04",
        codename: "noble",
        architecture: "x86_64",
        name_architecture: NAME_ARCHITECTURE_AMD64,
        volume_type: "gp3",
        build: "20250620",
        creation_date: "2025-06-20T07:42:18.000Z",
    },
    UbuntuBuild {
        release: "24.04",
        codename: "noble",
        architecture: "arm64",
        name_architecture: NAME_ARCHITECTURE_ARM64,
        volume_type: "gp3",
        build: "20250620",
        creation_date: "2025-06-20T07:39:52.000Z",
    },
    UbuntuBuild {
        release: "22.04",
        codename: "jammy",
        architecture: "x86_64",
        name_architecture: NAME_ARCHITECTURE_AMD64,
        volume_type: "gp2",
        build: "20250610",
        creation_date: "2025-06-10T06:51:04.000Z",
    },
    UbuntuBuild {
        release: "22.04",
        codename: "jammy",
        architecture: "arm64",
        name_architecture: NAME_ARCHITECTURE_ARM64,
        volume_type: "gp2",
        build: "20250610",
        creation_date: "2025-06-10T06:48:37.000Z",
    },
    UbuntuBuild {
        release: "20.04",
        codename: "focal",
        architecture: "x86_64",
        name_architecture: NAME_ARCHITECTURE_AMD64,
        volume_type: "gp2",
        build: "20250530",
        creation_date: "2025-05-30T08:14:46.000Z",
    },
    UbuntuBuild {
        release: "20.04",
        codename: "focal",
        architecture: "arm64",
        name_architecture: NAME_ARCHITECTURE_ARM64,
        volume_type: "gp2",
        build: "20250530",
        creation_date: "2025-05-30T08:12:11.000Z",
    },
];

/// The segment of a published name that carries the root-device form: Canonical publishes its
/// gp2 builds under `hvm-ssd` and its gp3 builds under `hvm-ssd-gp3`.
fn name_form(volume_type: &str) -> String {
    if volume_type == "gp2" {
        "hvm-ssd".to_string()
    } else {
        format!("hvm-ssd-{volume_type}")
    }
}

/// The published name of one build:
/// `ubuntu/images/hvm-ssd[-gp3]/ubuntu-<codename>-<release>-<architecture>-server-<build date>`.
fn ubuntu_image_name(build: &UbuntuBuild) -> String {
    format!(
        "ubuntu/images/{}/ubuntu-{}-{}-{}-{UBUNTU_PRODUCT_SERVER}-{}",
        name_form(build.volume_type),
        build.codename,
        build.release,
        build.name_architecture,
        build.build
    )
}

/// The public parameter the current build of a release is published under, for the release
/// spelled either as its number or as its codename:
/// `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/ebs-<volume type>/ami-id`.
pub fn ubuntu_ami_parameter_name(
    release: &str,
    name_architecture: &str,
    volume_type: &str,
) -> String {
    format!(
        "{UBUNTU_ALIAS_NAMESPACE}/{UBUNTU_PRODUCT_SERVER}/{release}/stable/current/\
         {name_architecture}/hvm/ebs-{volume_type}/{AMI_ID_LEAF}"
    )
}

/// Every published Ubuntu Server build of the catalog, one per [`UBUNTU_BUILDS`] row.
///
/// Each is a public, Amazon-owned image like every other row of
/// [`super::published_image_specs`], and carries what a LAUNCH of it has to satisfy beside the
/// name: the root device Canonical's builds boot from, the root volume type the build is
/// published as, and the boot mode that architecture's build declares.
pub fn published_ubuntu_server_specs() -> Vec<ImageSpec> {
    UBUNTU_BUILDS
        .iter()
        .map(|build| ImageSpec {
            // Canonical's own published description, which names the publisher, the release,
            // the architecture, the codename and the day the build was made — the date part of
            // the build's own `CreationDate`, so the two cannot name two different days.
            description: format!(
                "Canonical, Ubuntu, {} LTS, {} {} image build on {}",
                build.release,
                build.name_architecture,
                build.codename,
                build.creation_date.split('T').next().unwrap_or_default()
            ),
            boot_mode: Some(hvm_boot_mode(build.architecture, build.release != "20.04")),
            root_device_name: UBUNTU_ROOT_DEVICE_NAME.to_string(),
            root_device_type: IMAGE_ROOT_DEVICE_TYPE_EBS.to_string(),
            root_volume_type: build.volume_type.to_string(),
            public_ssm_parameter_name: Some(ubuntu_ami_parameter_name(
                build.release,
                build.name_architecture,
                build.volume_type,
            )),
            ..published_amazon_image(
                &ubuntu_image_name(build),
                build.architecture,
                build.creation_date,
            )
        })
        .collect()
}

/// The published PAIRS of public parameter names this catalog carries: `(the name an image's
/// member reports, the other name the same AMI is published under)`.
///
/// Canonical publishes each release's hierarchy under the release's NUMBER and under its
/// CODENAME, and the two resolve to the same AMI. The number is the name a build reports, since
/// it is the one the release is published as whatever name its codename gives it;
/// `Image$PublicSsmParameterName` carries one name per image, so the second name is recorded
/// here and resolved to the same id by
/// [`super::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`] — rather than as a
/// second image record, which would make one build resolve to two ids.
pub const UBUNTU_PUBLIC_SSM_PARAMETER_ALIASES: &[(&str, &str)] = &[
    (
        "/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id",
        "/aws/service/canonical/ubuntu/server/noble/stable/current/amd64/hvm/ebs-gp3/ami-id",
    ),
    (
        "/aws/service/canonical/ubuntu/server/24.04/stable/current/arm64/hvm/ebs-gp3/ami-id",
        "/aws/service/canonical/ubuntu/server/noble/stable/current/arm64/hvm/ebs-gp3/ami-id",
    ),
    (
        "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id",
        "/aws/service/canonical/ubuntu/server/jammy/stable/current/amd64/hvm/ebs-gp2/ami-id",
    ),
    (
        "/aws/service/canonical/ubuntu/server/22.04/stable/current/arm64/hvm/ebs-gp2/ami-id",
        "/aws/service/canonical/ubuntu/server/jammy/stable/current/arm64/hvm/ebs-gp2/ami-id",
    ),
    (
        "/aws/service/canonical/ubuntu/server/20.04/stable/current/amd64/hvm/ebs-gp2/ami-id",
        "/aws/service/canonical/ubuntu/server/focal/stable/current/amd64/hvm/ebs-gp2/ami-id",
    ),
    (
        "/aws/service/canonical/ubuntu/server/20.04/stable/current/arm64/hvm/ebs-gp2/ami-id",
        "/aws/service/canonical/ubuntu/server/focal/stable/current/arm64/hvm/ebs-gp2/ami-id",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row's published name, parameter and codename alias are built from the SAME
    /// release, architecture and volume type, so no name of the catalog can name a build its
    /// neighbours do not — and every codename alias names a parameter the catalog really
    /// publishes.
    #[test]
    fn every_published_build_names_itself_the_same_way_everywhere() {
        let specs = published_ubuntu_server_specs();
        assert_eq!(
            specs.len(),
            UBUNTU_BUILDS.len(),
            "expected one spec per published build, got {}",
            specs.len()
        );
        let published: Vec<String> = specs
            .iter()
            .filter_map(|spec| spec.public_ssm_parameter_name.clone())
            .collect();
        for (build, spec) in UBUNTU_BUILDS.iter().zip(&specs) {
            let case = format!(
                "{} {} {}",
                build.release, build.name_architecture, build.volume_type
            );
            assert!(
                spec.name.contains(build.codename) && spec.name.contains(build.release),
                "case {case:?}: expected the name to carry the release and its codename, got \
                 {:?}",
                spec.name
            );
            assert!(
                spec.name.ends_with(build.build),
                "case {case:?}: expected the name to end with its build date, got {:?}",
                spec.name
            );
            assert_eq!(
                spec.root_volume_type, build.volume_type,
                "case {case:?}: expected the root volume type its name carries, got {:?}",
                spec.root_volume_type
            );
            let expected = ubuntu_ami_parameter_name(
                build.release,
                build.name_architecture,
                build.volume_type,
            );
            assert_eq!(
                spec.public_ssm_parameter_name.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the parameter {expected:?}, got {:?}",
                spec.public_ssm_parameter_name
            );
        }
        for (reported, codename_name) in UBUNTU_PUBLIC_SSM_PARAMETER_ALIASES {
            assert!(
                published.iter().any(|name| name == reported),
                "the pair of {codename_name:?} names {reported:?}, which the catalog does not \
                 publish: {published:?}"
            );
            assert!(
                !published.iter().any(|name| name == codename_name),
                "the codename name {codename_name:?} is published as an image of its own as \
                 well"
            );
        }
    }
}
