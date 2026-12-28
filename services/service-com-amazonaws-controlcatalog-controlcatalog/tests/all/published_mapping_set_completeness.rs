// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings`: a control's answer is the mapping set the catalog PUBLISHES for
//! that control's ARN, whole.
//!
//! The rule these tests pin is one sentence: the response for a `Filter.ControlArns` naming
//! a control the Control Catalog publishes a mapping set for carries every row of that
//! publication — each FRAMEWORK row naming a framework by the designator of the EDITION the
//! catalog cross-walks the control at, so an edition that restates a requirement is a row of
//! its own beside the edition it restates, and each COMMON_CONTROL or RELATED_CONTROL row
//! naming its target by the identifier the CATALOG publishes that target under, whether or
//! not this emulator also holds the target's own record.
//!
//! So the set is not narrowed by how far this crate's other tables reach: a published row is
//! dropped neither because its framework edition is a maintenance revision of another, nor
//! because the common control or control it names is one `ListCommonControls` and
//! `ListControls` do not reach. `published_mapping_rows.rs` and
//! `mapping_sets_without_a_control_record.rs` pin the full published sequences row for row;
//! this suite is the rule those sequences are instances of, written as tables over what it
//! generalises over — the framework editions a requirement is restated at, the two ways a
//! COMMON_CONTROL target is named, and a control whose whole published content is its set.
//!
//! The harness (`Emulator`, `drain`, `at_path`) is the one `control_catalog.rs` already
//! drives the service through, and `MAPPINGS_PATH` / `MAPPINGS_KEY` are
//! `control_mappings.rs`' declarations of the route.

use std::collections::BTreeSet;

use serde_json::Value;
use service_com_amazonaws_controlcatalog_controlcatalog::state::{
    mapping_only_common_control_arns, PUBLISHED_FRAMEWORKS,
};

use crate::control_catalog::{at_path, catalog_arn, catalog_kind_arn, drain, Emulator};
use crate::control_mappings::{MAPPINGS_KEY, MAPPINGS_PATH};

/// The resource segment a common control's ARN carries, as the modeled `CommonControlArn`
/// pattern spells it.
const COMMON_CONTROL: &str = "common-control";

/// One compliance requirement a control satisfies, and every framework designator the
/// catalog publishes that requirement under for it.
///
/// Source: the Control Catalog's own published control-mapping table — the FRAMEWORK rows
/// `ListControlMappings` answers for each of these control ARNs. A framework issues editions
/// and the catalog cross-walks a control at each edition it publishes the control against,
/// so one requirement number appears once per designator that states it: PCI DSS 4.0.1 is a
/// maintenance revision of 4.0 and keeps its numbering, which is why the same item is
/// published under both designators, while the 3.2.1 edition numbers its own requirements.
struct RestatedRequirement {
    /// The identifier the catalog publishes the control's ARN under.
    control: &'static str,
    /// What the control is published against, for the failure message.
    about: &'static str,
    /// That framework's own identifier for the requirement.
    item: &'static str,
    /// Every designator the catalog publishes the item under for this control.
    designators: &'static [&'static str],
}

/// The requirements the catalog publishes for one control at more than one edition.
const RESTATED_REQUIREMENTS: &[RestatedRequirement] = &[
    RestatedRequirement {
        control: "1038h7d21e6g8i10g6v3xsssi",
        about: "advanced security on a user pool",
        item: "8.2.5",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v4.0.1"],
    },
    RestatedRequirement {
        control: "1038h7d21e6g8i10g6v3xsssi",
        about: "advanced security on a user pool",
        item: "8.3.3",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v4.0.1"],
    },
    RestatedRequirement {
        control: "1038h7d21e6g8i10g6v3xsssi",
        about: "advanced security on a user pool",
        item: "8.2.1",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v4.0.1"],
    },
    RestatedRequirement {
        control: "27lgd3oknluio5kzcl324kr0d",
        about: "detailed monitoring of an instance",
        item: "10.4.2",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v4.0.1"],
    },
    RestatedRequirement {
        control: "45du52gha9l59sznumimptmcj",
        about: "the retention a data stream is configured with",
        item: "3.2.1",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v4.0.1"],
    },
    // An item this suite's own class reaches beyond the controls above: the inventory
    // requirement two editions number alike, published for a control whose published record
    // this emulator does not hold.
    RestatedRequirement {
        control: "8s5b7drmv03d0viy7kzxzzy0y",
        about: "the inventory kept of system components",
        item: "12.5.1",
        designators: &["PCI-DSS-v4.0", "PCI-DSS-v3.2.1"],
    },
    // A control enhancement each publication writes in its own spelling: the item is that
    // publication's identifier for the requirement, so the two rows are not one row.
    RestatedRequirement {
        control: "6m6ffltyr8ddio6ocdabw8xak",
        about: "data backup",
        item: "CP-10 (2)",
        designators: &["FedRAMP-r4", "FedRAMP-r5"],
    },
];

/// One COMMON_CONTROL row the catalog publishes for a control.
///
/// Source: the Control Catalog's own published control-mapping table — the COMMON_CONTROL
/// rows `ListControlMappings` answers for each of these control ARNs, and the identifiers the
/// catalog publishes their targets under.
struct CommonControlRow {
    /// The identifier the catalog publishes the control's ARN under.
    control: &'static str,
    /// What the control is published against, for the failure message.
    about: &'static str,
    /// The identifier the catalog publishes the common control's ARN under.
    target: &'static str,
    /// Does this emulator also hold that common control's own published entry, so that
    /// `ListCommonControls` reaches it?
    in_the_taxonomy: bool,
}

/// The COMMON_CONTROL rows, spanning both ways a target is named.
const COMMON_CONTROL_ROWS: &[CommonControlRow] = &[
    CommonControlRow {
        control: "1038h7d21e6g8i10g6v3xsssi",
        about: "advanced security on a user pool",
        target: "8vtkbmh266wkjbvuxcy20tfa2",
        in_the_taxonomy: true,
    },
    CommonControlRow {
        control: "1ks6hwrtiiia8t2djn1iys62x",
        about: "public access to a workgroup",
        target: "1d01qjgc798y7qvapb22amb3a",
        in_the_taxonomy: false,
    },
    CommonControlRow {
        control: "27lgd3oknluio5kzcl324kr0d",
        about: "detailed monitoring of an instance",
        target: "be13otgkbmy60qc52qmdvq7ko",
        in_the_taxonomy: false,
    },
    CommonControlRow {
        control: "39o509cq5imkyls30q7qc6ynd",
        about: "a security group admitting remote administration traffic",
        target: "9vdb29o7zzu3aiwpqh5m35gvq",
        in_the_taxonomy: false,
    },
    CommonControlRow {
        control: "5w9ie29h0nydz0kiqjaw8f5wg",
        about: "configuration-setting enforcement",
        target: "30mf4xxk2johagsi97ynxz8ae",
        in_the_taxonomy: false,
    },
    CommonControlRow {
        control: "7e2vbhsghm8rh3nveq0kft19u",
        about: "failover capability",
        target: "23cq38u90eg87yoc8ctsc25qv",
        in_the_taxonomy: true,
    },
    CommonControlRow {
        control: "84nv76hw5unav96w8dhvnx5pw",
        about: "the recovery of a system from its backups",
        target: "69j1wukdrzz7wubby8863bwed",
        in_the_taxonomy: true,
    },
];

/// The mappings `ListControlMappings` answers for one control ARN, read over the wire.
async fn mappings_of(emulator: &Emulator, control: &str) -> Vec<Value> {
    let arn = catalog_arn(control);
    let body = format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#);
    drain(emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, &body).await
}

/// Every FRAMEWORK row of a control's set, as `(designator, item)`.
fn framework_rows(mappings: &[Value]) -> Vec<(&str, &str)> {
    mappings
        .iter()
        .filter(|mapping| at_path(mapping, &["MappingType"]) == Some("FRAMEWORK"))
        .filter_map(|mapping| {
            Some((
                at_path(mapping, &["Mapping", "Framework", "Name"])?,
                at_path(mapping, &["Mapping", "Framework", "Item"])?,
            ))
        })
        .collect()
}

/// A requirement the catalog publishes at more than one edition is served once per edition,
/// each row naming the designator of the edition it is read at.
///
/// This is what a set that kept one edition's row only fails: a client enumerating the
/// requirements a control satisfies under the edition it reports against sees the control as
/// unmapped to that edition, which is what a superseded or a missing designator does.
#[tokio::test]
async fn a_requirement_restated_by_an_edition_is_served_under_each_published_designator() {
    let emulator = Emulator::new();

    for requirement in RESTATED_REQUIREMENTS {
        let case = format!(
            "{} item {}",
            requirement.about, requirement.item
        );
        let mappings = mappings_of(&emulator, requirement.control).await;
        assert!(
            !mappings.is_empty(),
            "case {case}: a control the catalog publishes a mapping set for must not answer \
             an empty set"
        );
        let rows = framework_rows(&mappings);
        for designator in requirement.designators {
            assert!(
                rows.iter()
                    .any(|(name, item)| name == designator && item == &requirement.item),
                "case {case}: expected the row {designator} / {}, got {rows:?}",
                requirement.item
            );
        }
        // Every designator served for the control is one the catalog publishes, so a row is
        // never served under a designator of this emulator's own making.
        for (name, item) in &rows {
            assert!(
                PUBLISHED_FRAMEWORKS.contains(name),
                "case {case}: {name} / {item} names no framework the catalog publishes \
                 ({PUBLISHED_FRAMEWORKS:?})"
            );
        }
    }
}

/// A COMMON_CONTROL row names its target by the identifier the CATALOG publishes it under,
/// whether or not this emulator also holds that common control's own published entry.
///
/// A row whose target the emulator holds the entry of joins to `ListCommonControls`; one
/// whose entry it does not hold still carries the catalog's identifier, because what a
/// control implements is published content about the control's ARN and dropping the row
/// reports the control as implementing no common control at all.
#[tokio::test]
async fn a_common_control_row_names_the_identifier_the_catalog_publishes_for_its_target() {
    let emulator = Emulator::new();

    let taxonomy: BTreeSet<String> = drain(&emulator, "/common-controls", "CommonControls", None, "{}")
        .await
        .iter()
        .filter_map(|entry| at_path(entry, &["Arn"]).map(str::to_string))
        .collect();
    assert!(
        !taxonomy.is_empty(),
        "case taxonomy: expected the catalog to publish common controls, got none"
    );
    let published_elsewhere: BTreeSet<String> =
        mapping_only_common_control_arns().into_iter().collect();

    for row in COMMON_CONTROL_ROWS {
        let case = row.about;
        let target = catalog_kind_arn(COMMON_CONTROL, row.target);
        let mappings = mappings_of(&emulator, row.control).await;
        assert!(
            mappings.iter().any(|mapping| {
                at_path(mapping, &["MappingType"]) == Some("COMMON_CONTROL")
                    && at_path(mapping, &["Mapping", "CommonControl", "CommonControlArn"])
                        == Some(target.as_str())
            }),
            "case {case}: expected the published COMMON_CONTROL row naming {target}, got \
             {mappings:?}"
        );
        assert_eq!(
            taxonomy.contains(&target),
            row.in_the_taxonomy,
            "case {case}: expected ListCommonControls to reach {target} = {}, got {}",
            row.in_the_taxonomy,
            taxonomy.contains(&target)
        );
        assert!(
            taxonomy.contains(&target) || published_elsewhere.contains(&target),
            "case {case}: {target} is named by no identifier the catalog publishes a common \
             control under"
        );
    }
}

/// A control whose published content is its mapping set alone answers that set, and every
/// RELATED_CONTROL row it carries is reported from the other side as well.
///
/// A relation is a fact about TWO control ARNs and the catalog publishes it from both, so a
/// client that discovers the row by filtering on either control reads the same relation.
#[tokio::test]
async fn a_set_published_without_a_control_record_is_answered_and_its_relations_hold_both_ways() {
    let emulator = Emulator::new();

    // The control whose whole published content is its mapping set: this emulator holds no
    // record describing it, which is no part of what `ListControlMappings` answers for the
    // ARN.
    let mappings = mappings_of(&emulator, "84nv76hw5unav96w8dhvnx5pw").await;
    let kinds: BTreeSet<&str> = mappings
        .iter()
        .filter_map(|mapping| at_path(mapping, &["MappingType"]))
        .collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["COMMON_CONTROL", "FRAMEWORK", "RELATED_CONTROL"]),
        "case the recovery of a system from its backups: expected the published set to carry \
         every kind of row the publication names, got {mappings:?}"
    );

    // Each RELATED_CONTROL row, read back from the control it names: the relation and the
    // control it points at are the same two facts the other way round.
    let arn = catalog_arn("84nv76hw5unav96w8dhvnx5pw");
    let mut relations = 0usize;
    for mapping in &mappings {
        if at_path(mapping, &["MappingType"]) != Some("RELATED_CONTROL") {
            continue;
        }
        relations += 1;
        let target = at_path(mapping, &["Mapping", "RelatedControl", "ControlArn"])
            .unwrap_or_else(|| panic!("case relation {mapping:?}: a row names the control"));
        let relation = at_path(mapping, &["Mapping", "RelatedControl", "RelationType"])
            .unwrap_or_else(|| panic!("case relation {mapping:?}: a row names the relation"));
        let identifier = target
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case relation {mapping:?}: {target} carries a resource"));
        let reverse = mappings_of(&emulator, identifier).await;
        assert!(
            reverse.iter().any(|row| {
                at_path(row, &["MappingType"]) == Some("RELATED_CONTROL")
                    && at_path(row, &["Mapping", "RelatedControl", "ControlArn"])
                        == Some(arn.as_str())
                    && at_path(row, &["Mapping", "RelatedControl", "RelationType"])
                        == Some(relation)
            }),
            "case relation to {identifier}: expected the {relation} relation back to {arn}, \
             got {reverse:?}"
        );
    }
    assert!(
        relations > 0,
        "case the recovery of a system from its backups: expected a RELATED_CONTROL row to \
         read back, got {mappings:?}"
    );
}
