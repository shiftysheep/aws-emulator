// SPDX-License-Identifier: CC0-1.0

//! The Debian images the Debian project publishes, and the public Systems Manager parameter
//! each one's id is published under.
//!
//! ONE ROW PER PUBLISHED BUILD. "The images available to you include public images"
//! (`DescribeImages`), and the public images a fresh account sees are not only Amazon's own
//! distribution: Debian publishes a cloud build of each supported release for every
//! architecture it builds, and publishes the current build of each one in Parameter Store
//! under its own `/aws/service/debian/release/…` hierarchy — the way Canonical publishes
//! Ubuntu Server under `/aws/service/canonical/ubuntu/…`
//! ([`super::published_canonical_ubuntu`]) and Amazon its own families under
//! `/aws/service/ami-amazon-linux-latest/` ([`super::published_amazon_linux`]).
//!
//! That hierarchy is how a client launches a Debian node without hardcoding a per-Region id,
//! and how it discovers what is published at all: a client reads the release level of the tree
//! and takes the architecture it launches on. A release with no row here is a name that
//! resolves to NOTHING, and an `ImageId` that resolved to nothing is no AMI at all — so the
//! launch is refused and, for a stack, the resource fails and the deployment rolls back.
//!
//! WHICH releases, builds and dates are published is service-published data that no model
//! describes: recorded behaviour, so the table carries what is published rather than anything
//! derived. The name and parameter forms are Debian's own:
//!
//! ```text
//! debian-<release>-<architecture>-<build>
//! /aws/service/debian/release/<release>/latest/<architecture>
//! ```
//!
//! and the same parameter is published under the release's CODENAME as well as its number
//! ([`DEBIAN_PUBLIC_SSM_PARAMETER_ALIASES`]), which is a second name for the one image rather
//! than a second image.
//!
//! No id and no owner is written here: a row is an [`ImageSpec`] of the published catalog
//! ([`super::published_image_specs`]) like every other, so the ids these images report are
//! minted by the one writer ([`super::ComAmazonawsEc2Amazonec2State::insert_image`]) and are
//! AMIs the account can really describe and launch.

use super::images_and_zone_facts::published_amazon_image;
use super::published_amazon_linux::hvm_boot_mode;
use super::{ImageSpec, IMAGE_ROOT_DEVICE_TYPE_EBS};

/// The level of the public `aws/service/` namespace the Debian project publishes its release
/// hierarchy at.
pub const DEBIAN_RELEASE_NAMESPACE: &str = "/aws/service/debian/release";

/// The level of a release's hierarchy that carries its CURRENT build, which is the one this
/// catalog holds: Debian publishes each release's newest cloud build under it.
const LATEST_BUILD_LEVEL: &str = "latest";

/// The root device name a published Debian image reports (`Image$RootDeviceName`): Debian's
/// cloud builds boot from `/dev/xvda`.
const DEBIAN_ROOT_DEVICE_NAME: &str = "/dev/xvda";

/// The EBS volume type a published Debian build's root volume is created as.
const DEBIAN_ROOT_VOLUME_TYPE: &str = "gp3";

/// The 64-bit x86 architecture, as a published Debian name and parameter spell it — Debian's
/// own word for it, which is not the `Image$Architecture` value (`x86_64`).
const NAME_ARCHITECTURE_AMD64: &str = "amd64";

/// The 64-bit Arm architecture, spelled the same way in a published name and in
/// `Image$Architecture`.
const NAME_ARCHITECTURE_ARM64: &str = "arm64";

/// One published Debian cloud build.
struct DebianBuild {
    /// The release as the published name and the parameter hierarchy spell it (`12`).
    release: &'static str,
    /// The release's codename, which the hierarchy publishes the same parameter under
    /// (`bookworm`).
    codename: &'static str,
    /// `Image$Architecture`.
    architecture: &'static str,
    /// The architecture as the published name and the hierarchy spell it.
    name_architecture: &'static str,
    /// The `<YYYYMMDD>-<serial>` build the published name carries.
    build: &'static str,
    /// `Image$CreationDate`, carrying that same build date so the two cannot name two
    /// different builds.
    creation_date: &'static str,
}

/// Every Debian cloud build the catalog publishes: the current stable release and the
/// previous one — the choice a client resolving this family has to make being between
/// releases — in each architecture Debian builds them for.
///
/// One release's builds carry one build serial and are published minutes apart, which is what
/// their times of day carry, so "the newest `CreationDate` of the images matching a name
/// pattern" picks the same build on every run.
const DEBIAN_BUILDS: &[DebianBuild] = &[
    DebianBuild {
        release: "13",
        codename: "trixie",
        architecture: "x86_64",
        name_architecture: NAME_ARCHITECTURE_AMD64,
        build: "20250811-2204",
        creation_date: "2025-08-11T08:24:51.000Z",
    },
    DebianBuild {
        release: "13",
        codename: "trixie",
        architecture: "arm64",
        name_architecture: NAME_ARCHITECTURE_ARM64,
        build: "20250811-2204",
        creation_date: "2025-08-11T08:21:16.000Z",
    },
    DebianBuild {
        release: "12",
        codename: "bookworm",
        architecture: "x86_64",
        name_architecture: NAME_ARCHITECTURE_AMD64,
        build: "20250703-2162",
        creation_date: "2025-07-03T07:19:42.000Z",
    },
    DebianBuild {
        release: "12",
        codename: "bookworm",
        architecture: "arm64",
        name_architecture: NAME_ARCHITECTURE_ARM64,
        build: "20250703-2162",
        creation_date: "2025-07-03T07:16:08.000Z",
    },
];

/// The published name of one build: `debian-<release>-<architecture>-<build>`.
fn debian_image_name(build: &DebianBuild) -> String {
    format!(
        "debian-{}-{}-{}",
        build.release, build.name_architecture, build.build
    )
}

/// The public parameter the current build of a release is published under, for the release
/// spelled either as its number or as its codename:
/// `/aws/service/debian/release/<release>/latest/<architecture>`.
pub fn debian_ami_parameter_name(release: &str, name_architecture: &str) -> String {
    format!("{DEBIAN_RELEASE_NAMESPACE}/{release}/{LATEST_BUILD_LEVEL}/{name_architecture}")
}

/// Every published Debian build of the catalog, one per [`DEBIAN_BUILDS`] row.
///
/// Each is a public, Amazon-alias image like every other row of
/// [`super::published_image_specs`], and carries what a LAUNCH of it has to satisfy beside the
/// name: the root device Debian's cloud builds boot from, the root volume type they are
/// published as, and the boot mode that architecture's build declares.
pub fn published_debian_specs() -> Vec<ImageSpec> {
    DEBIAN_BUILDS
        .iter()
        .map(|build| ImageSpec {
            // Debian's own published description, which names the publisher, the release, its
            // codename and the build the image is.
            description: format!(
                "Debian {} ({}) {} {}",
                build.release, build.codename, build.name_architecture, build.build
            ),
            boot_mode: Some(hvm_boot_mode(build.architecture, true)),
            root_device_name: DEBIAN_ROOT_DEVICE_NAME.to_string(),
            root_device_type: IMAGE_ROOT_DEVICE_TYPE_EBS.to_string(),
            root_volume_type: DEBIAN_ROOT_VOLUME_TYPE.to_string(),
            public_ssm_parameter_name: Some(debian_ami_parameter_name(
                build.release,
                build.name_architecture,
            )),
            ..published_amazon_image(
                &debian_image_name(build),
                build.architecture,
                build.creation_date,
            )
        })
        .collect()
}

/// The published PAIRS of public parameter names this catalog carries: `(the name an image's
/// member reports, the other name the same AMI is published under)`.
///
/// Debian publishes each release's hierarchy under the release's NUMBER and under its
/// CODENAME, and the two resolve to the same AMI. The number is the name a build reports,
/// since it is the one the release is published as whatever name its codename gives it;
/// `Image$PublicSsmParameterName` carries one name per image, so the second name is recorded
/// here and resolved to the same id by
/// [`super::ComAmazonawsEc2Amazonec2State::public_ssm_parameter_image_ids`] — rather than as a
/// second image record, which would make one build resolve to two ids.
pub const DEBIAN_PUBLIC_SSM_PARAMETER_ALIASES: &[(&str, &str)] = &[
    (
        "/aws/service/debian/release/13/latest/amd64",
        "/aws/service/debian/release/trixie/latest/amd64",
    ),
    (
        "/aws/service/debian/release/13/latest/arm64",
        "/aws/service/debian/release/trixie/latest/arm64",
    ),
    (
        "/aws/service/debian/release/12/latest/amd64",
        "/aws/service/debian/release/bookworm/latest/amd64",
    ),
    (
        "/aws/service/debian/release/12/latest/arm64",
        "/aws/service/debian/release/bookworm/latest/arm64",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row's published name and parameter are built from the SAME release and
    /// architecture, so no name of the catalog can name a build its neighbours do not — and
    /// every codename alias names a parameter the catalog really publishes, under a name no
    /// second image claims.
    #[test]
    fn every_published_build_names_itself_the_same_way_everywhere() {
        let specs = published_debian_specs();
        assert_eq!(
            specs.len(),
            DEBIAN_BUILDS.len(),
            "expected one spec per published build, got {}",
            specs.len()
        );
        let published: Vec<String> = specs
            .iter()
            .filter_map(|spec| spec.public_ssm_parameter_name.clone())
            .collect();
        for (build, spec) in DEBIAN_BUILDS.iter().zip(&specs) {
            let case = format!("{} {}", build.release, build.name_architecture);
            assert!(
                spec.name.contains(build.release) && spec.name.ends_with(build.build),
                "case {case:?}: expected the name to carry the release and its build, got {:?}",
                spec.name
            );
            let expected = debian_ami_parameter_name(build.release, build.name_architecture);
            assert_eq!(
                spec.public_ssm_parameter_name.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the parameter {expected:?}, got {:?}",
                spec.public_ssm_parameter_name
            );
        }
        for (reported, codename_name) in DEBIAN_PUBLIC_SSM_PARAMETER_ALIASES {
            assert!(
                published.iter().any(|name| name == reported),
                "the pair of {codename_name:?} names {reported:?}, which the catalog does not \
                 publish: {published:?}"
            );
            assert!(
                !published.iter().any(|name| name == codename_name),
                "the codename name {codename_name:?} is published as an image of its own as well"
            );
        }
    }
}
