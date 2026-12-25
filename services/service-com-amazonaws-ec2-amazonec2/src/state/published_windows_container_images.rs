// SPDX-License-Identifier: CC0-1.0

//! The CONTAINER-HOST Windows builds of the published Windows AMI namespace: the
//! ECS-optimized and EKS-optimized families, which publish a metadata DOCUMENT rather than a
//! bare alias.
//!
//! A service that recommends a Windows build for its own workload publishes it inside the
//! Windows AMI alias namespace ([`super::published_windows_server::WINDOWS_ALIAS_NAMESPACE`])
//! rather than in a namespace of its own — "retrieve the Windows ECS-optimized AMI metadata"
//! reads `/aws/service/ami-windows-latest/<family>` for the JSON document and
//! `/aws/service/ami-windows-latest/<family>/image_id` for the id alone (Amazon ECS Developer
//! Guide), and Amazon EKS publishes its Windows node images the same way, one family per
//! Kubernetes minor it supports (Amazon EKS User Guide, "Retrieve recommended Windows AMI
//! IDs").
//!
//! So a family of this table publishes exactly TWO names: the family's own name, resolving to
//! the document, and the `image_id` leaf under it, resolving to the AMI the document names.
//! The per-leaf hierarchy of the Linux container-host namespaces
//! ([`super::published_image_metadata`]) is that publisher's own layout and not this one's.
//!
//! ONE ROW PER PUBLISHED FAMILY, as in the table beside this one: the grids below are the
//! population, so a family with no row is a name a client reading the namespace never sees.
//! One source of truth for the id: the `image_id` leaf is the
//! `Image$PublicSsmParameterName` of an image of the published catalog
//! ([`published_windows_container_image_specs`] builds the row), so a read reports the id of
//! an AMI `DescribeImages` reports and an account can launch, and the document is rendered
//! from that very image rather than written beside it.

use std::collections::BTreeMap;

use super::images_and_zone_facts::published_amazon_image;
use super::published_image_metadata::{
    manifest, PublicSsmParameterValue, ECS_AGENT_VERSION, ECS_AGENT_VERSION_LEAF,
    ECS_RUNTIME_VERSION, ECS_RUNTIME_VERSION_LEAF, IMAGE_ID_LEAF, IMAGE_NAME_LEAF, OS_LEAF,
    PUBLISHED_METADATA_SCHEMA_VERSION, SCHEMA_VERSION_LEAF,
};
use super::published_windows_server::{
    published_time_of_day, windows_image_name, windows_parameter_name, WINDOWS_BUILD_DATE,
    WINDOWS_BUILD_DAY,
};
use super::{
    ComAmazonawsEc2Amazonec2State, ImageSpec, BOOT_MODE_UEFI_PREFERRED, IMAGE_PLATFORM_WINDOWS,
    PLATFORM_DETAILS_WINDOWS, USAGE_OPERATION_WINDOWS, WINDOWS_ROOT_DEVICE_NAME,
    WINDOWS_ROOT_VOLUME_SIZE,
};

/// The edition token the ECS-optimized family of a release carries.
const ECS_OPTIMIZED: &str = "ECS_Optimized";

/// The edition token an EKS-optimized family carries, before the Kubernetes minor it is
/// published for.
const EKS_OPTIMIZED: &str = "EKS_Optimized";

/// The leaf the RELEASE of the node image is published under — the Kubernetes minor and the
/// build date, which is what a node group records as the version it is running.
const RELEASE_VERSION_LEAF: &str = "release_version";

/// The localization every container-host build of the namespace is published in: Amazon
/// recommends one build per release and installation option, in English.
const WINDOWS_CONTAINER_LOCALE: &str = "English";

/// The installation option of a build that carries the Desktop Experience.
const OPTION_FULL: &str = "Full";

/// The installation option of a build with no desktop.
const OPTION_CORE: &str = "Core";

/// Both installation options, for a release Amazon recommends a build of in each.
const BOTH_OPTIONS: &[&str] = &[OPTION_FULL, OPTION_CORE];

/// The second of the build day the container-host publication opens at — 03:00:00, before the
/// window the rest of the alias namespace is published in and before the instants its base
/// families carry, so the newest build matching a release's name pattern stays that release's
/// base build and no container-host build can come to carry another family's instant.
const CONTAINER_WINDOW_SECONDS: u32 = 3 * 60 * 60;

/// How many seconds apart the container-host builds are published, which is what makes each
/// of them carry an instant of its own.
const CONTAINER_STEP_SECONDS: u32 = 23;

/// The workload a published container-host family is recommended for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workload {
    /// Amazon ECS, whose family publishes the agent, the runtime and the operating system the
    /// build is made on beside the image.
    Ecs,
    /// Amazon EKS, whose family is published per Kubernetes minor and publishes the release
    /// of the node image beside it.
    Eks(&'static str),
}

/// The ECS-optimized Windows families the catalog publishes: `(release, the installation
/// options Amazon recommends a build of that release in)`.
const ECS_OPTIMIZED_RELEASES: &[(&str, &[&str])] = &[
    ("2025", BOTH_OPTIONS),
    ("2022", BOTH_OPTIONS),
    ("2019", BOTH_OPTIONS),
    ("2016", &[OPTION_FULL]),
];

/// The Kubernetes minors the older releases publish a node image for.
const EKS_MINORS: &[&str] = &["1.31", "1.32", "1.33", "1.34", "1.35", "1.36", "1.37"];

/// The minors the newest release publishes a node image for: a release is given node images
/// from the minor Amazon EKS first supported it in.
const EKS_MINORS_2025: &[&str] = &["1.35", "1.36", "1.37"];

/// The EKS-optimized Windows families the catalog publishes: `(release, the Kubernetes minors
/// it publishes a node image for)`. Each is published in both installation options.
const EKS_OPTIMIZED_RELEASES: &[(&str, &[&str])] = &[
    ("2025", EKS_MINORS_2025),
    ("2022", EKS_MINORS),
    ("2019", EKS_MINORS),
];

/// One published container-host family.
#[derive(Debug, Clone, Copy)]
struct ContainerFamily {
    /// The Windows Server release the build is of.
    release: &'static str,
    /// The installation option it is made with.
    option: &'static str,
    /// What it is recommended for.
    workload: Workload,
}

impl ContainerFamily {
    /// The family's name, which is the leaf of the alias namespace it is published under and
    /// the name of its build with the build date dropped out of it.
    fn family(&self) -> String {
        let edition = match self.workload {
            Workload::Ecs => ECS_OPTIMIZED.to_string(),
            Workload::Eks(minor) => format!("{EKS_OPTIMIZED}-{minor}"),
        };
        format!(
            "Windows_Server-{}-{WINDOWS_CONTAINER_LOCALE}-{}-{edition}",
            self.release, self.option
        )
    }

    /// The public parameter the document of this family is published at.
    fn document_parameter(&self) -> String {
        windows_parameter_name(&self.family())
    }

    /// The public parameter the family's image id is published under, which is that image's
    /// own `Image$PublicSsmParameterName`.
    fn image_id_parameter(&self) -> String {
        format!("{}/{IMAGE_ID_LEAF}", self.document_parameter())
    }

    /// "The description of the AMI" of this build: the operating system it is made on and
    /// what it is built to run.
    fn description(&self) -> String {
        match self.workload {
            Workload::Ecs => format!(
                "Microsoft Windows Server {} {} ECS-Optimized AMI provided by Amazon",
                self.release, self.option
            ),
            Workload::Eks(minor) => format!(
                "Microsoft Windows Server {} {} EKS-Optimized AMI for Kubernetes {minor} \
                 provided by Amazon",
                self.release, self.option
            ),
        }
    }

    /// The operating system the build is made on, as the metadata document publishes it.
    fn operating_system(&self) -> String {
        format!("Windows Server {} {}", self.release, self.option)
    }

    /// The facts the family's document publishes beside the image itself, as `(leaf, value)`:
    /// what the Amazon ECS metadata document names for a container host, and what the Amazon
    /// EKS one names for a node image.
    ///
    /// The agent, the runtime and the schema version are the ones every other container-host
    /// hierarchy of this endpoint publishes ([`super::published_image_metadata`]), read from
    /// there rather than restated, so the Linux and the Windows documents cannot come to name
    /// two different agents.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let mut facts = vec![(
            SCHEMA_VERSION_LEAF,
            PUBLISHED_METADATA_SCHEMA_VERSION.to_string(),
        )];
        match self.workload {
            Workload::Ecs => {
                facts.push((ECS_AGENT_VERSION_LEAF, ECS_AGENT_VERSION.to_string()));
                facts.push((ECS_RUNTIME_VERSION_LEAF, ECS_RUNTIME_VERSION.to_string()));
                facts.push((OS_LEAF, self.operating_system()));
            }
            Workload::Eks(minor) => facts.push((
                RELEASE_VERSION_LEAF,
                format!("{minor}-{WINDOWS_BUILD_DATE}"),
            )),
        }
        facts
    }
}

/// Every container-host family the namespace publishes, in the order the grids declare them.
fn published_families() -> Vec<ContainerFamily> {
    let mut families = Vec::new();
    for (release, options) in ECS_OPTIMIZED_RELEASES {
        for option in *options {
            families.push(ContainerFamily {
                release,
                option,
                workload: Workload::Ecs,
            });
        }
    }
    for (release, minors) in EKS_OPTIMIZED_RELEASES {
        for minor in *minors {
            for option in BOTH_OPTIONS {
                families.push(ContainerFamily {
                    release,
                    option,
                    workload: Workload::Eks(minor),
                });
            }
        }
    }
    families
}

/// The builds those families recommend, as rows of the published catalog
/// ([`super::published_image_specs`]): each carries the `image_id` leaf of its own family as
/// its `Image$PublicSsmParameterName`, which is what makes the id a read reports an AMI of
/// this catalog, and each is a Windows image like every other row of the namespace.
pub fn published_windows_container_image_specs() -> Vec<ImageSpec> {
    published_families()
        .into_iter()
        .enumerate()
        .map(|(position, family)| ImageSpec {
            description: family.description(),
            platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
            platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
            usage_operation: USAGE_OPERATION_WINDOWS.to_string(),
            boot_mode: Some(BOOT_MODE_UEFI_PREFERRED.to_string()),
            root_device_name: WINDOWS_ROOT_DEVICE_NAME.to_string(),
            root_volume_size: WINDOWS_ROOT_VOLUME_SIZE,
            public_ssm_parameter_name: Some(family.image_id_parameter()),
            ..published_amazon_image(
                &windows_image_name(&family.family()),
                "x86_64",
                &container_creation_date(position),
            )
        })
        .collect()
}

/// The `CreationDate` of the `position`-th container-host build of the namespace: the build
/// day every row of this namespace is published on, at that build's own time of day inside
/// the container-host publication window.
fn container_creation_date(position: usize) -> String {
    format!(
        "{WINDOWS_BUILD_DAY}T{}.000Z",
        published_time_of_day(CONTAINER_WINDOW_SECONDS, position, CONTAINER_STEP_SECONDS)
    )
}

/// What each published family's own name resolves to: the JSON metadata document of the
/// image the family recommends, keyed by parameter name.
///
/// Rendered from the image the `image_id` leaf names, so no member of the document can
/// disagree with the parameter beside it — and a family whose image this account cannot see
/// resolves to nothing at all, the same way the alias of a deregistered image does.
pub(super) fn published_documents(
    state: &ComAmazonawsEc2Amazonec2State,
    ids: &BTreeMap<String, String>,
) -> BTreeMap<String, PublicSsmParameterValue> {
    let mut published = BTreeMap::new();
    for family in published_families() {
        let Some((image_id, image)) = ids
            .get(&family.image_id_parameter())
            .and_then(|image_id| state.images.get(image_id).map(|image| (image_id, image)))
        else {
            continue;
        };
        let mut leaves: BTreeMap<&str, String> = BTreeMap::new();
        leaves.insert(IMAGE_ID_LEAF, image_id.clone());
        if let Some(name) = image.name.clone() {
            leaves.insert(IMAGE_NAME_LEAF, name);
        }
        for (leaf, value) in family.facts() {
            leaves.insert(leaf, value);
        }
        published.insert(
            family.document_parameter(),
            PublicSsmParameterValue {
                value: manifest(&leaves),
                published_at: image.creation_date.clone(),
            },
        );
    }
    published
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every family publishes its document at its own name and its id under the `image_id`
    /// leaf of it, and no family is published twice — the two names a client reads a
    /// container-host family through.
    #[test]
    fn every_container_family_publishes_its_document_and_its_image_id() {
        let specs = published_windows_container_image_specs();
        let families = published_families();
        assert_eq!(
            specs.len(),
            families.len(),
            "expected one build per published family, got {} of {}",
            specs.len(),
            families.len()
        );
        let mut parameters: Vec<String> = Vec::new();
        for (family, spec) in families.iter().zip(&specs) {
            let case = family.family();
            assert_eq!(
                spec.public_ssm_parameter_name.as_deref(),
                Some(family.image_id_parameter().as_str()),
                "case {case:?}: expected the build to name the image_id leaf of its family, got \
                 {:?}",
                spec.public_ssm_parameter_name
            );
            assert!(
                spec.name.starts_with(&case),
                "case {case:?}: expected the build to be named for its family, got {:?}",
                spec.name
            );
            parameters.push(family.document_parameter());
        }
        let held = parameters.len();
        parameters.sort();
        parameters.dedup();
        assert_eq!(
            parameters.len(),
            held,
            "expected every published family to be distinct, got {} of {held}",
            parameters.len()
        );
    }

    /// The document of an EKS-optimized family publishes the release of its node image, and
    /// the document of an ECS-optimized one the agent, runtime and operating system its build
    /// ships — the facts no image attribute holds.
    #[test]
    fn a_familys_document_publishes_the_facts_of_its_workload() {
        for family in published_families() {
            let case = family.family();
            let leaves: Vec<&str> = family.facts().iter().map(|(leaf, _)| *leaf).collect();
            let expected: &[&str] = match family.workload {
                Workload::Ecs => &[
                    SCHEMA_VERSION_LEAF,
                    ECS_AGENT_VERSION_LEAF,
                    ECS_RUNTIME_VERSION_LEAF,
                    OS_LEAF,
                ],
                Workload::Eks(_) => &[SCHEMA_VERSION_LEAF, RELEASE_VERSION_LEAF],
            };
            assert_eq!(
                leaves, expected,
                "case {case:?}: expected the facts of its workload, got {leaves:?}"
            );
        }
    }
}
