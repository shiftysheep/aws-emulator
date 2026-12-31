// SPDX-License-Identifier: CC0-1.0

//! The Kubernetes versions AWS Batch supports on Amazon EKS, and how it answers a compute
//! environment created outside that window.
//!
//! # The rule
//!
//! Batch drives the node bootstrap of the pods it places, so it supports a BOUNDED window of
//! Kubernetes versions rather than every version Amazon EKS can run. A create that asks for a
//! version outside the window — the cluster's own version, or the version the AMI selection its
//! `computeResources.ec2Configuration` carries asks for — describes an environment that could
//! never launch a node, so it is refused before anything is stored, and the two ways a version
//! falls outside are DISTINCT refusals:
//!
//! * a version at or below the window that Batch itself once OFFERED is one it has since
//!   retired, so the refusal tells the caller to upgrade and where the published versions are
//!   listed;
//! * any other version outside it — one older than the first release Batch ever offered, one
//!   past the newest release it has caught up with, one of another major line, one that is no
//!   Kubernetes version at all — is simply not one Batch offers.
//!
//! A caller keying on the refusal can therefore tell "upgrade your cluster" from "that version
//! does not exist here", which is the distinction the Batch troubleshooting guidance for an
//! invalid Amazon EKS compute environment rests on.
//!
//! The sentences are recorded behaviour, not model text: `Ec2Configuration$imageKubernetesVersion`
//! targets a plain `KubernetesVersion` string (`@length(1, 256)`, no enum), so the model states
//! no value set at all.

use super::*;

use crate::ops::types::Ec2Configuration;

/// The Kubernetes MAJOR version every version Batch supports is of.
///
/// The window Batch publishes for Batch on Amazon EKS is a `<major>.<minor>` pair of the one
/// Kubernetes major line (see [`MIN_KUBERNETES_MINOR_VERSION`] for why the window is not read
/// from the model).
const KUBERNETES_MAJOR_VERSION: u32 = 1;

/// The oldest Kubernetes MINOR version Batch supports on Amazon EKS, and
/// [`MAX_KUBERNETES_MINOR_VERSION`] the newest.
///
/// The window is the one Batch publishes for Batch on Amazon EKS compute environments: it
/// starts at the oldest minor version Amazon EKS still offers a control plane for — a version
/// Amazon EKS no longer runs is one Batch cannot place a pod on — and ends at the version a
/// cluster created without naming one lands on, because Batch catches up with a Kubernetes
/// release after Amazon EKS has published it.
const MIN_KUBERNETES_MINOR_VERSION: u32 = 32;

/// The newest Kubernetes minor version Batch supports; see
/// [`MIN_KUBERNETES_MINOR_VERSION`].
const MAX_KUBERNETES_MINOR_VERSION: u32 = 36;

/// The oldest Kubernetes MINOR version AWS Batch has ever OFFERED on Amazon EKS: the oldest
/// version of the window Batch published when it first placed jobs on Amazon EKS clusters.
///
/// It is what separates the two refusals: a version from this one up to the supported window is
/// one Batch once placed pods on and has since retired — DEPRECATED — while anything below it
/// is a version Batch never offered at all, and so is simply not supported, exactly as a version
/// ahead of the window or of another major line is.
///
/// Where the value comes from: the model states no value set for `imageKubernetesVersion`, so
/// the boundary is read off the refusals themselves — a create asking for `1.<this minor>` is
/// recorded taking the DEPRECATION sentence, while one a decimal order of magnitude below it
/// takes the not-supported sentence. It is the boundary, not a value any one call carries.
const FIRST_OFFERED_KUBERNETES_MINOR_VERSION: u32 = 20;

/// Where AWS publishes the Kubernetes versions a cluster can be moved to, which the
/// deprecation refusals point the caller at.
const KUBERNETES_VERSIONS_DOCUMENTATION: &str =
    "https://docs.aws.amazon.com/eks/latest/userguide/kubernetes-versions.html";

/// How one Kubernetes version stands to the window Batch supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KubernetesVersionSupport {
    /// Inside the window: Batch places pods on it.
    Supported,
    /// At or below the window, and once published: Batch has retired it.
    Deprecated,
    /// Outside the window and never retired from it — ahead of the window, of another major
    /// line, or no Kubernetes version at all.
    NotSupported,
}

/// How Batch stands to `version`.
///
/// Anything that is not a `<major>.<minor>` pair of decimal numbers is no Kubernetes version at
/// all, so it is not one Batch supports and never one it retired; neither is one of a version
/// line Batch never offered.
pub fn kubernetes_version_support(version: &str) -> KubernetesVersionSupport {
    let Some((major, minor)) = version.split_once('.') else {
        return KubernetesVersionSupport::NotSupported;
    };
    let (Ok(major), Ok(minor)) = (major.parse::<u32>(), minor.parse::<u32>()) else {
        return KubernetesVersionSupport::NotSupported;
    };
    if major != KUBERNETES_MAJOR_VERSION {
        return KubernetesVersionSupport::NotSupported;
    }
    if (MIN_KUBERNETES_MINOR_VERSION..=MAX_KUBERNETES_MINOR_VERSION).contains(&minor) {
        return KubernetesVersionSupport::Supported;
    }
    if (FIRST_OFFERED_KUBERNETES_MINOR_VERSION..MIN_KUBERNETES_MINOR_VERSION).contains(&minor) {
        return KubernetesVersionSupport::Deprecated;
    }
    KubernetesVersionSupport::NotSupported
}

/// Whether `version` is a Kubernetes version Batch supports.
pub fn is_supported_image_kubernetes_version(version: &str) -> bool {
    kubernetes_version_support(version) == KubernetesVersionSupport::Supported
}

/// What AWS Batch answers a create whose `ec2Configuration` asks for a Kubernetes version it
/// does not offer.
///
/// The sentence names the member and the structure it arrived on and nothing of the value, so
/// one caller naming a version of another major line and another naming one ahead of the window
/// read the same one. Recorded for `CreateComputeEnvironment`, answered BEFORE the Amazon EKS
/// cluster the request names is resolved — a request whose version Batch supports gets past
/// this check and is refused for the cluster instead.
pub const UNSUPPORTED_IMAGE_KUBERNETES_VERSION: &str =
    "At least one imageKubernetesVersion in EC2Configuration is not supported.";

/// What AWS Batch answers a create whose `ec2Configuration` asks for a Kubernetes version it
/// has RETIRED, which is the other half of the same check.
///
/// Recorded for `CreateComputeEnvironment` naming a version below the supported window: the
/// sentence states what the caller has to do about it and where the versions it can move to are
/// published, and carries nothing of the value either.
pub fn deprecated_image_kubernetes_version_message() -> String {
    format!(
        "At least one imageKubernetesVersion specified in EC2Configuration is deprecated. \
         Please upgrade to a supported Kubernetes version by referring to the documentation \
         {KUBERNETES_VERSIONS_DOCUMENTATION}"
    )
}

/// The detail a create whose `computeResources.ec2Configuration` asks for a Kubernetes version
/// outside the supported window is refused with, and `None` when every entry that states one
/// asks for a version Batch supports.
///
/// An entry that states NO version asks for none: "if you don't specify a value, the latest
/// version that Batch supports is used", so it cannot be outside the window. Where several
/// entries are outside it, the FIRST one decides which of the two sentences the caller reads,
/// because the entries are checked in the order the request lists them.
pub fn unsupported_image_kubernetes_version_detail(
    resources: &ComputeResource,
) -> Option<String> {
    resources
        .ec2_configuration
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|configuration| configuration.image_kubernetes_version.as_deref())
        .map(kubernetes_version_support)
        .find(|support| *support != KubernetesVersionSupport::Supported)
        .map(|support| match support {
            KubernetesVersionSupport::Deprecated => deprecated_image_kubernetes_version_message(),
            _ => UNSUPPORTED_IMAGE_KUBERNETES_VERSION.to_string(),
        })
}

/// The versions Batch supports, as a refusal states them: the window's two ends.
fn supported_kubernetes_versions() -> String {
    format!(
        "{KUBERNETES_MAJOR_VERSION}.{MIN_KUBERNETES_MINOR_VERSION} to \
         {KUBERNETES_MAJOR_VERSION}.{MAX_KUBERNETES_MINOR_VERSION}"
    )
}

/// The detail a create against an Amazon EKS cluster whose OWN Kubernetes version is outside
/// the supported window is refused with, and `None` for a cluster running a version Batch
/// supports.
///
/// The same two-way reading as the AMI selection's, about the version the cluster reports: a
/// retired version is one the caller upgrades, and any other version outside the window is one
/// Batch does not offer — stated with the version read off the cluster and the window Batch
/// publishes, so neither sentence carries a value of one call.
pub fn unsupported_cluster_kubernetes_version_detail(version: &str) -> Option<String> {
    match kubernetes_version_support(version) {
        KubernetesVersionSupport::Supported => None,
        KubernetesVersionSupport::Deprecated => Some(format!(
            "Kubernetes version {version} of the Amazon EKS cluster is deprecated. Please \
             upgrade to a supported Kubernetes version by referring to the documentation \
             {KUBERNETES_VERSIONS_DOCUMENTATION}"
        )),
        KubernetesVersionSupport::NotSupported => Some(format!(
            "Kubernetes version {version} of the Amazon EKS cluster is not supported. Batch \
             supports Kubernetes versions {}.",
            supported_kubernetes_versions()
        )),
    }
}

/// The image type an Amazon EKS compute environment that named no AMI selection is created with.
///
/// `Ec2Configuration`'s own doc: "If `Ec2Configuration` isn't specified, the default is
/// `ECS_AL2023` … for EC2 (ECS) compute environments and `EKS_AL2023` (Amazon EKS-optimized
/// Amazon Linux 2023 AMI) for EKS compute environments" — so an environment Batch orchestrates
/// with Amazon EKS that states none is created with this one, and `DescribeComputeEnvironments`
/// reports it.
pub const EKS_DEFAULT_IMAGE_TYPE: &str = "EKS_AL2023";

/// The newest Kubernetes version Batch supports, as a `<major>.<minor>` pair: what an AMI
/// selection that states no `imageKubernetesVersion` falls back to where nothing else answers
/// for one ("if you don't specify a value, the latest version that Batch supports is used",
/// `Ec2Configuration$imageKubernetesVersion`).
pub fn latest_supported_kubernetes_version() -> String {
    format!("{KUBERNETES_MAJOR_VERSION}.{MAX_KUBERNETES_MINOR_VERSION}")
}

/// The AMI selection an Amazon EKS compute environment created with NONE carries, for a cluster
/// whose control plane runs `cluster_version`.
///
/// The image type is the EKS default ([`EKS_DEFAULT_IMAGE_TYPE`]), and the Kubernetes version is
/// the CLUSTER's own: the AMI boots a node that joins that control plane, so the version it is
/// selected for is the version that plane runs — read off Amazon EKS's answer about the cluster
/// ([`EksClusterFacts::version`]) rather than invented here, and falling back to the newest
/// version Batch supports where no cluster answered.
pub fn default_eks_ec2_configuration(cluster_version: Option<&str>) -> Vec<Ec2Configuration> {
    vec![Ec2Configuration {
        image_type: EKS_DEFAULT_IMAGE_TYPE.to_string(),
        image_kubernetes_version: Some(
            cluster_version
                .map(str::to_string)
                .unwrap_or_else(latest_supported_kubernetes_version),
        ),
        ..Ec2Configuration::default()
    }]
}

#[cfg(test)]
mod tests {
    use crate::ops::types::Ec2Configuration;

    use super::*;

    /// The compute resources a create carries, with nothing else stated.
    fn resources() -> ComputeResource {
        ComputeResource {
            r#type: "EC2".to_string(),
            maxv_cpus: 16,
            ..ComputeResource::default()
        }
    }

    /// RULE: a Kubernetes version outside the window Batch supports is refused — with the
    /// deprecation sentence for one at or below the window that Batch itself once offered, and
    /// the not-supported sentence for every other version outside it, one below that floor
    /// included — while a version inside it, including each published bound, is accepted; and
    /// the same reading applies to the cluster's own version as to the AMI selection's.
    #[test]
    fn a_kubernetes_version_outside_the_window_is_refused_by_how_it_falls_outside() {
        let oldest = format!("{KUBERNETES_MAJOR_VERSION}.{MIN_KUBERNETES_MINOR_VERSION}");
        let newest = format!("{KUBERNETES_MAJOR_VERSION}.{MAX_KUBERNETES_MINOR_VERSION}");
        let inside = format!("{KUBERNETES_MAJOR_VERSION}.{}", MIN_KUBERNETES_MINOR_VERSION + 1);
        let below = format!("{KUBERNETES_MAJOR_VERSION}.{}", MIN_KUBERNETES_MINOR_VERSION - 1);
        let above = format!("{KUBERNETES_MAJOR_VERSION}.{}", MAX_KUBERNETES_MINOR_VERSION + 1);
        let first_offered =
            format!("{KUBERNETES_MAJOR_VERSION}.{FIRST_OFFERED_KUBERNETES_MINOR_VERSION}");
        let before_first_offered = format!(
            "{KUBERNETES_MAJOR_VERSION}.{}",
            FIRST_OFFERED_KUBERNETES_MINOR_VERSION - 1
        );
        let long_before_first_offered = format!(
            "{KUBERNETES_MAJOR_VERSION}.{}",
            FIRST_OFFERED_KUBERNETES_MINOR_VERSION / 2
        );

        // (case, the version, how Batch stands to it)
        let rows: Vec<(&str, String, KubernetesVersionSupport)> = vec![
            ("the oldest supported minor", oldest, KubernetesVersionSupport::Supported),
            ("a minor inside the window", inside, KubernetesVersionSupport::Supported),
            ("the newest supported minor", newest, KubernetesVersionSupport::Supported),
            ("one minor below the window", below, KubernetesVersionSupport::Deprecated),
            ("the oldest minor Batch ever offered", first_offered, KubernetesVersionSupport::Deprecated),
            (
                "a minor below the oldest ever offered",
                before_first_offered,
                KubernetesVersionSupport::NotSupported,
            ),
            (
                "a minor far below the oldest ever offered",
                long_before_first_offered,
                KubernetesVersionSupport::NotSupported,
            ),
            ("one minor above the window", above, KubernetesVersionSupport::NotSupported),
            ("another major line", "2.33".to_string(), KubernetesVersionSupport::NotSupported),
            ("a major-only version", "1".to_string(), KubernetesVersionSupport::NotSupported),
            ("a patch version", "1.33.4".to_string(), KubernetesVersionSupport::NotSupported),
            ("not a version at all", "latest".to_string(), KubernetesVersionSupport::NotSupported),
            ("the empty string", String::new(), KubernetesVersionSupport::NotSupported),
        ];

        for (case, version, expected) in rows {
            let built = kubernetes_version_support(&version);
            assert_eq!(
                built, expected,
                "case {case}: expected {expected:?} for {version:?}, got {built:?}"
            );
            assert_eq!(
                is_supported_image_kubernetes_version(&version),
                expected == KubernetesVersionSupport::Supported,
                "case {case}: expected supported: {} for {version:?}, got {}",
                expected == KubernetesVersionSupport::Supported,
                is_supported_image_kubernetes_version(&version)
            );

            let image = unsupported_image_kubernetes_version_detail(&ComputeResource {
                ec2_configuration: Some(vec![Ec2Configuration {
                    image_type: "EKS_AL2023".to_string(),
                    image_kubernetes_version: Some(version.clone()),
                    ..Ec2Configuration::default()
                }]),
                ..resources()
            });
            let expected_image = match expected {
                KubernetesVersionSupport::Supported => None,
                KubernetesVersionSupport::Deprecated => {
                    Some(deprecated_image_kubernetes_version_message())
                }
                KubernetesVersionSupport::NotSupported => {
                    Some(UNSUPPORTED_IMAGE_KUBERNETES_VERSION.to_string())
                }
            };
            assert_eq!(
                image, expected_image,
                "case {case}: expected the image refusal {expected_image:?}, got {image:?}"
            );

            let cluster = unsupported_cluster_kubernetes_version_detail(&version);
            assert_eq!(
                cluster.is_none(),
                expected == KubernetesVersionSupport::Supported,
                "case {case}: expected the cluster refused: {}, got {cluster:?}",
                expected != KubernetesVersionSupport::Supported
            );
            if let Some(detail) = cluster.as_deref() {
                assert!(
                    detail.contains(&version) || version.is_empty(),
                    "case {case}: expected the cluster refusal to name {version:?}, got {detail:?}"
                );
            }
        }

        // An entry that states no version asks for none, so it is never outside the window.
        let stated_none = unsupported_image_kubernetes_version_detail(&ComputeResource {
            ec2_configuration: Some(vec![Ec2Configuration {
                image_type: "EKS_AL2023".to_string(),
                ..Ec2Configuration::default()
            }]),
            ..resources()
        });
        assert_eq!(
            stated_none, None,
            "case an entry stating no version: expected no refusal, got {stated_none:?}"
        );
    }
}
