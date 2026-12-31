// SPDX-License-Identifier: CC0-1.0

//! How a LAUNCH overrides the launch parameters of the template it launches from.
//!
//! "Any parameters that you specify in the request override the same parameters in the launch
//! template" (`RunInstancesRequest$LaunchTemplate`): EC2 speaks `ec2Query`, whose request is a
//! flat list of `<parameter>=<value>` pairs, so a launch overrides the template PARAMETER BY
//! PARAMETER rather than structure by structure. Two consequences, both of which this module
//! holds for every caller of the overlay:
//!
//! * a launch that names ONE member of a nested settings structure keeps the template's values
//!   for the members it did not name (applied per structure by the overlay itself, in
//!   `crate::ops::run_instances`);
//! * a launch that names ONE ENTRY of a keyed list — a tag specification for a resource type,
//!   a block device mapping for a device — replaces the template's entry for THAT key and
//!   keeps the template's other entries ([`merged_tag_specifications`],
//!   [`merged_block_device_mappings`]).
//!
//! A list whose entries are NOT keyed by anything (the security groups, the license
//! configurations, the network interfaces) is not merged entry by entry: those name a set
//! rather than a keyed collection, so a launch that names any of them names the whole set, and
//! that reading stays with the overlay in `crate::ops::run_instances`.

use crate::ops::types::{BlockDeviceMapping, Tag, TagSpecification};

/// The tag specifications a launch makes, from the ones it NAMED and the ones its template
/// holds, merged by the key each tag is named under.
///
/// "The tags to apply to the resources that are created during instance launch"
/// (`RequestLaunchTemplateData$TagSpecifications`) is the same member a launch carries, and a
/// tag is named by its KEY within one resource type — "a tag key must be unique for a resource"
/// — so three things follow, and are what this does:
///
/// * a resource type the launch says nothing about keeps the template's tags for it;
/// * a tag key the launch names takes the launch's value, whatever the template said;
/// * a tag key only the template names is still applied.
///
/// The order is the template's entries first, each with the template's keys first, so a
/// launch's own tags are appended where they are new — the order a client reads the tags of the
/// launched resource back in.
#[must_use]
pub fn merged_tag_specifications(
    launched: &[TagSpecification],
    template: &[TagSpecification],
) -> Vec<TagSpecification> {
    let mut merged: Vec<TagSpecification> = template.to_vec();
    for specification in launched {
        let resource_type = specification.resource_type.as_deref();
        match merged
            .iter_mut()
            .find(|held| held.resource_type.as_deref() == resource_type)
        {
            Some(held) => {
                let tags = merged_tags(
                    specification.tags.as_deref().unwrap_or_default(),
                    held.tags.as_deref().unwrap_or_default(),
                );
                held.tags = Some(tags);
            }
            None => merged.push(specification.clone()),
        }
    }
    merged
}

/// The tags of one resource type, merged by key: the template's tags in their own order, each
/// replaced by the launch's tag of that key, then the launch's own keys the template did not
/// name.
fn merged_tags(launched: &[Tag], template: &[Tag]) -> Vec<Tag> {
    let mut merged: Vec<Tag> = template
        .iter()
        .map(|held| {
            launched
                .iter()
                .find(|tag| tag.key == held.key)
                .cloned()
                .unwrap_or_else(|| held.clone())
        })
        .collect();
    for tag in launched {
        if !template.iter().any(|held| held.key == tag.key) {
            merged.push(tag.clone());
        }
    }
    merged
}

/// The block device mappings a launch makes, from the ones it NAMED and the ones its template
/// holds, merged by the device each is mapped at.
///
/// A mapping is named by its `DeviceName` — "the device name (for example, /dev/sdh or xvdh)"
/// (`BlockDeviceMapping$DeviceName`), which is where the volume is attached — so a launch that
/// maps a device replaces the template's mapping for THAT device and leaves the template's
/// other devices mapped, exactly as a tag key does. A launch entry naming a device the template
/// does not map is appended, so the instance carries both.
///
/// A mapping that names NO device at all cannot be matched against a template entry by
/// anything, so it is appended rather than replacing one.
#[must_use]
pub fn merged_block_device_mappings(
    launched: &[BlockDeviceMapping],
    template: &[BlockDeviceMapping],
) -> Vec<BlockDeviceMapping> {
    let mut merged: Vec<BlockDeviceMapping> = template
        .iter()
        .map(|held| {
            launched
                .iter()
                .find(|mapping| {
                    mapping.device_name.is_some() && mapping.device_name == held.device_name
                })
                .cloned()
                .unwrap_or_else(|| held.clone())
        })
        .collect();
    for mapping in launched {
        let replaced_one = mapping.device_name.is_some()
            && template
                .iter()
                .any(|held| held.device_name == mapping.device_name);
        if !replaced_one {
            merged.push(mapping.clone());
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the tag table: what the row is a case of, the launch's own specifications,
    /// and the `(resource type, tags)` pairs the merge must report.
    type TagRow = (
        &'static str,
        Vec<TagSpecification>,
        Vec<(&'static str, Vec<(&'static str, &'static str)>)>,
    );

    /// One row of the mapping table: what the row is a case of, the launch's own mappings, and
    /// the `(device name, source)` pairs the merge must report.
    type MappingRow = (
        &'static str,
        Vec<BlockDeviceMapping>,
        Vec<(&'static str, &'static str)>,
    );

    /// One tag, as a request names it.
    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: Some(key.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// One tag specification for `resource_type`.
    fn specification(resource_type: &str, tags: &[(&str, &str)]) -> TagSpecification {
        TagSpecification {
            resource_type: Some(resource_type.to_string()),
            tags: Some(tags.iter().map(|(key, value)| tag(key, value)).collect()),
        }
    }

    /// The `(key, value)` pairs one merged specification carries, for assertions.
    fn pairs(specification: &TagSpecification) -> Vec<(String, String)> {
        specification
            .tags
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|tag| {
                (
                    tag.key.clone().unwrap_or_default(),
                    tag.value.clone().unwrap_or_default(),
                )
            })
            .collect()
    }

    /// One block device mapping at `device_name`, carrying `virtual_name` so two mappings of
    /// one device can be told apart.
    fn mapping(device_name: Option<&str>, virtual_name: &str) -> BlockDeviceMapping {
        BlockDeviceMapping {
            device_name: device_name.map(str::to_string),
            virtual_name: Some(virtual_name.to_string()),
            ..BlockDeviceMapping::default()
        }
    }

    #[test]
    fn tag_specifications_merge_by_resource_type_and_key() {
        // The rows differ along what the rule generalises over: a key both sides name, a key
        // only one of them names, a resource type only one of them names, and a launch that
        // names no tags at all.
        let template = vec![
            specification("instance", &[("Name", "from-template"), ("Tier", "edge")]),
            specification("volume", &[("Name", "template-volume")]),
        ];
        let cases: Vec<TagRow> = vec![
            (
                "a launch naming no tags keeps the template's",
                Vec::new(),
                vec![
                    (
                        "instance",
                        vec![("Name", "from-template"), ("Tier", "edge")],
                    ),
                    ("volume", vec![("Name", "template-volume")]),
                ],
            ),
            (
                "a launch naming one key replaces that key only",
                vec![specification("instance", &[("Name", "from-launch")])],
                vec![
                    ("instance", vec![("Name", "from-launch"), ("Tier", "edge")]),
                    ("volume", vec![("Name", "template-volume")]),
                ],
            ),
            (
                "a launch naming a new key keeps both",
                vec![specification("instance", &[("Owner", "TeamA")])],
                vec![
                    (
                        "instance",
                        vec![("Name", "from-template"), ("Tier", "edge"), ("Owner", "TeamA")],
                    ),
                    ("volume", vec![("Name", "template-volume")]),
                ],
            ),
            (
                "a launch naming another resource type adds it",
                vec![specification("network-interface", &[("Name", "eni")])],
                vec![
                    (
                        "instance",
                        vec![("Name", "from-template"), ("Tier", "edge")],
                    ),
                    ("volume", vec![("Name", "template-volume")]),
                    ("network-interface", vec![("Name", "eni")]),
                ],
            ),
        ];

        for (case, launched, expected) in cases {
            let merged = merged_tag_specifications(&launched, &template);
            let reported: Vec<(String, Vec<(String, String)>)> = merged
                .iter()
                .map(|specification| {
                    (
                        specification.resource_type.clone().unwrap_or_default(),
                        pairs(specification),
                    )
                })
                .collect();
            let wanted: Vec<(String, Vec<(String, String)>)> = expected
                .iter()
                .map(|(resource_type, tags)| {
                    (
                        (*resource_type).to_string(),
                        tags.iter()
                            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                            .collect(),
                    )
                })
                .collect();
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {wanted:?}, got {reported:?}"
            );
        }
    }

    #[test]
    fn block_device_mappings_merge_by_device_name() {
        let template = vec![
            mapping(Some("/dev/xvda"), "template-root"),
            mapping(Some("/dev/sdb"), "template-data"),
        ];
        // (case, the launch's own mappings, the device names and sources the merge must report)
        let cases: Vec<MappingRow> = vec![
            (
                "a launch mapping no device keeps the template's",
                Vec::new(),
                vec![
                    ("/dev/xvda", "template-root"),
                    ("/dev/sdb", "template-data"),
                ],
            ),
            (
                "a launch mapping one device replaces that device only",
                vec![mapping(Some("/dev/sdb"), "launch-data")],
                vec![("/dev/xvda", "template-root"), ("/dev/sdb", "launch-data")],
            ),
            (
                "a launch mapping a device the template does not map keeps both",
                vec![mapping(Some("/dev/sdc"), "launch-extra")],
                vec![
                    ("/dev/xvda", "template-root"),
                    ("/dev/sdb", "template-data"),
                    ("/dev/sdc", "launch-extra"),
                ],
            ),
            (
                "a launch mapping with no device name is added rather than matched",
                vec![mapping(None, "launch-nameless")],
                vec![
                    ("/dev/xvda", "template-root"),
                    ("/dev/sdb", "template-data"),
                    ("", "launch-nameless"),
                ],
            ),
        ];

        for (case, launched, expected) in cases {
            let merged = merged_block_device_mappings(&launched, &template);
            let reported: Vec<(String, String)> = merged
                .iter()
                .map(|mapping| {
                    (
                        mapping.device_name.clone().unwrap_or_default(),
                        mapping.virtual_name.clone().unwrap_or_default(),
                    )
                })
                .collect();
            let wanted: Vec<(String, String)> = expected
                .iter()
                .map(|(device, source)| ((*device).to_string(), (*source).to_string()))
                .collect();
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {wanted:?}, got {reported:?}"
            );
        }
    }
}
