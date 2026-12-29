// SPDX-License-Identifier: CC0-1.0

//! The NODE images Amazon EKS publishes a metadata hierarchy about: the EKS-optimized Amazon
//! Linux 2023 builds a cluster's node group resolves its AMI from.
//!
//! A service that recommends an image for its own workload publishes a HIERARCHY about it
//! rather than one alias ([`super::published_image_metadata`], which holds the rows of the
//! services that publish a container-host image and the machinery every such hierarchy is
//! projected through). Amazon EKS publishes one per node-image VARIANT it recommends —
//! `/aws/service/eks/optimized-ami/<Kubernetes minor>/amazon-linux-2023/<architecture>/<accelerator
//! variant>/recommended` — whose `image_id` leaf names the AMI, whose `image_name` and
//! `release_version` leaves carry the build beside it, and whose path itself resolves to the
//! JSON manifest of those very leaves (Amazon EKS User Guide, "Retrieve recommended Amazon
//! Linux AMI IDs": a client reads `.../recommended/image_id`, or the `recommended` path and
//! then its `image_id` member). That is how a managed node group, a launch template or a
//! node-group module picks a node image without naming a per-Region id.
//!
//! ONE ROW PER PUBLISHED VARIANT, as in the module beside this one: the rows below are the
//! population of the namespace, so a variant with no row is a path a client reading the
//! namespace never sees. The grid is (Kubernetes minor, architecture, accelerator variant) —
//! the three choices a node group makes — over the Kubernetes minors this catalog publishes a
//! node image for ([`PUBLISHED_KUBERNETES_MINORS`]), which is the SAME set the Bottlerocket
//! node-image rows of the module beside this one publish, since a cluster of a given minor
//! resolves its node image from either namespace.
//!
//! WHICH minors those are is decided by the cluster versions Amazon EKS offers: a node image
//! is published for a Kubernetes minor that service still serves a cluster at, so every
//! version its own version catalogue reports — the default one a cluster created without a
//! version lands on included — resolves a node image, and a minor it never offered resolves
//! none. Amazon EKS's release calendar lives in that service's state and this crate cannot
//! read it (that edge is a package cycle: the EKS crate depends on this one), so the set is
//! written here and the agreement between the two is pinned, over both services mounted on one
//! engine, by
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/eks_offered_node_image_parameters.rs`.
//!
//! One source of truth, as for every other published image: the `image_id` leaf is the
//! `Image$PublicSsmParameterName` of an image of the published catalog
//! ([`super::published_image_metadata_specs`] builds the row), so the id a read reports names
//! an AMI `DescribeImages` reports and an account can launch, and `image_name` is that image's
//! own `Image$Name`. Only the facts no image attribute holds are written here, and they are
//! service-published data that no model describes.

use super::published_image_metadata::{
    ImageMetadataHierarchy, PublishedImage, PUBLISHED_METADATA_SCHEMA_VERSION,
    SCHEMA_VERSION_LEAF,
};
use super::{BOOT_MODE_UEFI, BOOT_MODE_UEFI_PREFERRED};

/// The Kubernetes minor versions this catalog publishes a node image for.
///
/// A cluster resolves its node image by minor, so the minors a node-image namespace publishes
/// are what decides which clusters can be given nodes at all: the set is the minors Amazon EKS
/// still offers a cluster at — the rows of its release calendar that are in standard or
/// extended support at the instant this catalog was taken, the default version among them —
/// and both node-image namespaces publish it: the EKS-optimized rows below and the
/// Bottlerocket `aws-k8s-<minor>` rows of [`super::published_image_metadata`].
///
/// The containment is one-way as the clock advances, deliberately: the offered set SHRINKS
/// when a row of that calendar passes its own end of extended support, while a build already
/// published stays published, so this set can come to hold a minor Amazon EKS no longer offers.
/// That direction is the harmless one — a name resolves for a version no cluster is created at
/// any more, exactly as AWS leaves a retired minor's last build published — while the other
/// direction, an offered version with no node image, is the defect this set is sized to prevent.
pub const PUBLISHED_KUBERNETES_MINORS: &[&str] =
    &["1.32", "1.33", "1.34", "1.35", "1.36", "1.37"];

/// The leaf a node image's release version is published under — the build of the AMI, which is
/// what a node group records as the version it is running.
const RELEASE_VERSION_LEAF: &str = "release_version";

/// The `CreationDate` of every EKS-optimized build this catalog publishes: one publication of
/// the recommended builds, so two hierarchies cannot report two different publication
/// instants. It is the instant this whole published catalogue was taken — the one its
/// container-host rows carry too — and the day [`PUBLISHED_EKS_NODE_IMAGE_METADATA`]'s build
/// token names, which `every_build_carries_the_publications_own_day` pins.
const EKS_NODE_CREATION_DATE: &str = "2025-11-04T09:12:37.000Z";

/// One row of [`PUBLISHED_EKS_NODE_IMAGE_METADATA`]: the hierarchy published for the
/// `$variant` build of Kubernetes `$minor` on `$architecture`, from the build published on
/// `$build` running Kubernetes `$minor.$patch` with containerd `$containerd`.
///
/// The path, the image's name and the release version are composed from the SAME tokens — the
/// minor, the architecture, the accelerator variant and the day the build was published —
/// because a build's name carries exactly what the path it is published under names
/// (`amazon-eks-node-al2023-<architecture>-<variant>-<minor>-v<build date>`) and its release
/// version names the Kubernetes patch level it runs and that same day
/// (`<minor>.<patch>-<build date>`), so none of the three can drift apart. Everything one
/// publication fixes is written once here: the instant it was published, and that every build
/// requires IMDSv2 and publishes both its own name and its manifest.
macro_rules! eks_node_image {
    (
        $minor:literal,
        $architecture:literal,
        $variant:literal,
        $patch:literal,
        $containerd:literal,
        $build:literal,
        $boot_mode:expr
    ) => {
        ImageMetadataHierarchy {
            path: concat!(
                "/aws/service/eks/optimized-ami/",
                $minor,
                "/amazon-linux-2023/",
                $architecture,
                "/",
                $variant,
                "/recommended"
            ),
            image: PublishedImage {
                name: concat!(
                    "amazon-eks-node-al2023-",
                    $architecture,
                    "-",
                    $variant,
                    "-",
                    $minor,
                    "-v",
                    $build
                ),
                // The facts no leaf of the hierarchy publishes: the Kubernetes patch level the
                // build runs and the container runtime it ships.
                description: concat!(
                    "EKS Kubernetes Worker AMI with AmazonLinux2023 image, (k8s: ",
                    $minor,
                    ".",
                    $patch,
                    ", containerd: ",
                    $containerd,
                    ")"
                ),
                architecture: $architecture,
                creation_date: EKS_NODE_CREATION_DATE,
                boot_mode: $boot_mode,
                requires_imdsv2: true,
            },
            publishes_image_name: true,
            publishes_manifest: true,
            facts: &[
                (
                    RELEASE_VERSION_LEAF,
                    concat!($minor, ".", $patch, "-", $build),
                ),
                (SCHEMA_VERSION_LEAF, PUBLISHED_METADATA_SCHEMA_VERSION),
            ],
        }
    };
}

/// Every EKS node-image hierarchy of the publication `$build`, one per (Kubernetes minor,
/// architecture, accelerator variant): the grid of a minor's row, written once rather than
/// per minor, so a minor the catalog publishes carries the WHOLE grid or none of it.
///
/// The variants are the accelerator builds Amazon EKS publishes a node image of — the standard
/// build of both architectures, the NVIDIA build of both, and the AWS Neuron build, which that
/// accelerator's instances are 64-bit x86 hosts of — and the boot mode of each is the one its
/// architecture's Amazon Linux 2023 build carries, as the container-host rows beside these
/// carry it.
macro_rules! eks_node_images {
    (
        build: $build:literal,
        minors: [$(($minor:literal, $patch:literal, $containerd:literal)),+ $(,)?] $(,)?
    ) => {
        &[$(
            eks_node_image!(
                $minor,
                "x86_64",
                "standard",
                $patch,
                $containerd,
                $build,
                BOOT_MODE_UEFI_PREFERRED
            ),
            eks_node_image!(
                $minor,
                "arm64",
                "standard",
                $patch,
                $containerd,
                $build,
                BOOT_MODE_UEFI
            ),
            eks_node_image!(
                $minor,
                "x86_64",
                "nvidia",
                $patch,
                $containerd,
                $build,
                BOOT_MODE_UEFI_PREFERRED
            ),
            eks_node_image!(
                $minor,
                "arm64",
                "nvidia",
                $patch,
                $containerd,
                $build,
                BOOT_MODE_UEFI
            ),
            eks_node_image!(
                $minor,
                "x86_64",
                "neuron",
                $patch,
                $containerd,
                $build,
                BOOT_MODE_UEFI_PREFERRED
            ),
        )+]
    };
}

/// Every EKS node-image hierarchy this catalog publishes: the grid above over every Kubernetes
/// minor of [`PUBLISHED_KUBERNETES_MINORS`], each with the Kubernetes patch level its
/// recommended build runs and the container runtime that build ships — the older the minor,
/// the further its patch line has run by the day this publication was made.
pub(super) const PUBLISHED_EKS_NODE_IMAGE_METADATA: &[ImageMetadataHierarchy] = eks_node_images! {
    build: "20251104",
    minors: [
        ("1.32", "11", "1.7.27"),
        ("1.33", "7", "2.0.5"),
        ("1.34", "3", "2.0.5"),
        ("1.35", "2", "2.1.4"),
        ("1.36", "1", "2.1.6"),
        ("1.37", "0", "2.2.0"),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The levels of a published path: `/aws/service/eks/optimized-ami/<minor>/amazon-linux-2023/
    /// <architecture>/<variant>/recommended`.
    fn path_levels(path: &str) -> Vec<&str> {
        path.trim_start_matches('/').split('/').collect()
    }

    /// The `(minor, architecture, variant)` a published path names.
    fn published_grid_entry(path: &str) -> (&str, &str, &str) {
        let levels = path_levels(path);
        (levels[4], levels[6], levels[7])
    }

    /// RULE: both node-image namespaces publish a node image for every Kubernetes minor this
    /// catalog carries, so a cluster of that minor resolves one from either of them.
    ///
    /// The rows are the minors themselves, read from [`PUBLISHED_KUBERNETES_MINORS`] rather
    /// than written out again, and each is checked in both namespaces: the EKS-optimized
    /// hierarchy of the standard build of each architecture, and the Bottlerocket hierarchy of
    /// the same minor.
    #[test]
    fn every_published_kubernetes_minor_has_a_node_image_in_both_namespaces() {
        let eks: Vec<String> = PUBLISHED_EKS_NODE_IMAGE_METADATA
            .iter()
            .map(|hierarchy| hierarchy.image_id_parameter())
            .collect();
        let bottlerocket: Vec<String> =
            super::super::published_image_metadata::published_image_metadata_hierarchies()
                .map(|hierarchy| hierarchy.image_id_parameter())
                .filter(|name| name.starts_with("/aws/service/bottlerocket/aws-k8s-"))
                .collect();

        for minor in PUBLISHED_KUBERNETES_MINORS {
            for architecture in ["x86_64", "arm64"] {
                let wanted = format!(
                    "/aws/service/eks/optimized-ami/{minor}/amazon-linux-2023/{architecture}/\
                     standard/recommended/image_id"
                );
                assert!(
                    eks.contains(&wanted),
                    "case {minor} on {architecture}: expected the EKS-optimized namespace to \
                     publish {wanted}, got {eks:?}"
                );
            }
            let wanted = format!("/aws/service/bottlerocket/aws-k8s-{minor}/x86_64/latest/image_id");
            assert!(
                bottlerocket.contains(&wanted),
                "case {minor}: expected the Bottlerocket namespace to publish {wanted}, got \
                 {bottlerocket:?}"
            );
        }
    }

    /// RULE: the namespace's population is the WHOLE grid of the minors it publishes — every
    /// (Kubernetes minor, architecture, accelerator variant) a node group can ask for, and no
    /// path outside it — so a minor is published with every variant of it or with none.
    ///
    /// The grid is read off the rows themselves and compared with the one
    /// [`PUBLISHED_KUBERNETES_MINORS`] declares, so a minor added to the declared set without
    /// its rows (or the other way round) fails here rather than at a client's read.
    #[test]
    fn the_published_paths_are_the_whole_grid_of_the_published_minors() {
        // The variants of a node-image row, as the grid above publishes them: the standard and
        // NVIDIA builds of both architectures, and the Neuron build of 64-bit x86 alone.
        let grid: [(&str, &str); 5] = [
            ("x86_64", "standard"),
            ("arm64", "standard"),
            ("x86_64", "nvidia"),
            ("arm64", "nvidia"),
            ("x86_64", "neuron"),
        ];
        let mut expected: Vec<(&str, &str, &str)> = Vec::new();
        for minor in PUBLISHED_KUBERNETES_MINORS.iter().copied() {
            for (architecture, variant) in grid {
                expected.push((minor, architecture, variant));
            }
        }
        expected.sort_unstable();

        let mut published: Vec<(&str, &str, &str)> = PUBLISHED_EKS_NODE_IMAGE_METADATA
            .iter()
            .map(|hierarchy| published_grid_entry(hierarchy.path))
            .collect();
        published.sort_unstable();

        assert_eq!(
            published, expected,
            "case \"the published grid\": expected one hierarchy per (minor, architecture, \
             variant) of the published minors, got {published:?}"
        );
    }

    /// RULE: a published name is the name of the image it names — the path and the build's own
    /// name carry the same minor, architecture and accelerator variant.
    #[test]
    fn each_hierarchy_names_the_build_its_path_describes() {
        for hierarchy in PUBLISHED_EKS_NODE_IMAGE_METADATA {
            let path = hierarchy.path;
            let name = hierarchy.image.name;
            let (minor, architecture, variant) = published_grid_entry(path);
            let day = publication_day(hierarchy.image.creation_date);
            assert_eq!(
                name,
                format!("amazon-eks-node-al2023-{architecture}-{variant}-{minor}-v{day}"),
                "case {path}: expected the build's name to carry the path's own tokens, got \
                 {name}"
            );
            assert_eq!(
                hierarchy.image.architecture, architecture,
                "case {path}: expected an {architecture} image, got {}",
                hierarchy.image.architecture
            );
        }
    }

    /// The `YYYYMMDD` day an RFC-3339 `CreationDate` falls on — the token a build's name and
    /// its release version carry.
    fn publication_day(creation_date: &str) -> String {
        creation_date
            .chars()
            .take_while(|character| *character != 'T')
            .filter(char::is_ascii_digit)
            .collect()
    }

    /// RULE: every build of one publication carries that publication's own day — in the name
    /// it is published under and in the release version published beside it — and runs the
    /// Kubernetes minor its path names, so no read can report a build of another day or of
    /// another Kubernetes version than the one asked for.
    #[test]
    fn every_build_carries_the_publications_own_day() {
        for hierarchy in PUBLISHED_EKS_NODE_IMAGE_METADATA {
            let path = hierarchy.path;
            let (minor, _architecture, _variant) = published_grid_entry(path);
            let day = publication_day(hierarchy.image.creation_date);
            assert_eq!(
                day.len(),
                "YYYYMMDD".len(),
                "case {path}: expected a YYYYMMDD publication day, got {day:?} from {:?}",
                hierarchy.image.creation_date
            );
            let release_version = hierarchy
                .facts
                .iter()
                .find(|(leaf, _value)| *leaf == RELEASE_VERSION_LEAF)
                .map(|(_leaf, value)| *value)
                .unwrap_or_else(|| panic!("case {path}: a node image publishes its release"));
            assert!(
                release_version.starts_with(&format!("{minor}."))
                    && release_version.ends_with(&format!("-{day}")),
                "case {path}: expected a <{minor}.patch>-{day} release version, got \
                 {release_version:?}"
            );
            assert!(
                hierarchy.image.name.ends_with(&format!("-v{day}")),
                "case {path}: expected the build's name to end with -v{day}, got {:?}",
                hierarchy.image.name
            );
            assert!(
                hierarchy
                    .image
                    .description
                    .contains(&format!("(k8s: {minor}.")),
                "case {path}: expected the description to name the Kubernetes version the \
                 build runs, got {:?}",
                hierarchy.image.description
            );
        }
    }
}
