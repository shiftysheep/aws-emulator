// SPDX-License-Identifier: CC0-1.0

//! `ListControlMappings` and `GetControl`: a control whose published mapping set the
//! catalog records is reachable by the ARN the catalog publishes it under.
//!
//! The rule these tests pin is one sentence: the Control Catalog publishes a control under
//! the opaque identifier IT assigns the control, and publishes that control's mapping rows
//! under that same ARN — so a `Filter.ControlArns` naming a published control resolves to
//! that control's published rows, never to an empty set, and the same ARN reads back the
//! control's own record through `GetControl`. A control whose published identifier the
//! catalog serves is therefore reachable by the ARN a client holds between sessions, which
//! is the whole point of an identifier the catalog assigns rather than one derived locally.
//!
//! The table below is one row per control the catalog records a published mapping set for,
//! spanning the two implementing surfaces those controls come from (an AWS Config managed
//! rule and a Security Hub control) and the kinds of mapping a set carries. The rows are
//! compared against the published identifiers and designators the catalog assigns, so a
//! control served under a locally minted identifier — the way an unpublished ARN resolves
//! to nothing and its filter answers an empty set — fails its row.
//!
//! The harness (`Emulator`, `drain`) is the one `control_catalog.rs` already drives the
//! service through, and `MAPPINGS_PATH` / `MAPPINGS_KEY` / `MAPPING_TYPES` are
//! `control_mappings.rs`' declarations of the route and of the modelled enum.

use std::collections::BTreeSet;

use serde_json::Value;
use service_com_amazonaws_controlcatalog_controlcatalog::state::{
    published_mapping_control_arns, ComAmazonawsControlcatalogControlcatalogState as Catalog,
};

use crate::control_catalog::{catalog_arn, drain, strings, Emulator};
use crate::control_mappings::{MAPPINGS_KEY, MAPPINGS_PATH, MAPPING_TYPES};

/// One control the catalog records a published mapping set for.
#[derive(Debug)]
struct PublishedControl {
    /// The opaque identifier the catalog publishes the control's ARN under.
    identifier: &'static str,
    /// The catalog designator the control is published under, which `GetControl` reports
    /// as one of its `Aliases`.
    designator: &'static str,
    /// The identifier the surface implementing the control publishes for it
    /// (`Implementation.Identifier`): an AWS Config managed rule identifier, or a Security
    /// Hub control identifier. `None` for a control deployed AS the artefact that enforces
    /// it, which no implementing service assigns an identifier of its own.
    implementation_identifier: Option<&'static str>,
    /// The identifier the catalog publishes the common control this control's set names it
    /// against under.
    ///
    /// Which common control a control is published against is published content, and a row
    /// names its target by the identifier the CATALOG assigns it — whether or not this
    /// emulator also holds that common control's own entry of the published ontology, which
    /// is what the last two rows of the table below cover.
    common_control: &'static str,
}

/// Every control the catalog records a published mapping set for, by the identity the
/// catalog publishes for it.
///
/// Source: the Control Catalog's own published control list — the ARN identifier, the
/// designator and the implementing surface's identifier it publishes for each of these
/// controls. The rows span the surfaces the catalog publishes controls over (three AWS
/// Config managed rules, one Security Hub control and one control deployed as a
/// CloudFormation hook, which publishes no implementation identifier of its own) and the
/// services they govern, so a resolution that only works for one shape of identifier fails
/// a row.
const PUBLISHED_CONTROLS: &[PublishedControl] = &[
    PublishedControl {
        identifier: "1038h7d21e6g8i10g6v3xsssi",
        designator: "CONFIG.COGNITO-IDP.DT.1",
        implementation_identifier: Some("COGNITO_USER_POOL_ADVANCED_SECURITY_ENABLED"),
        common_control: "8vtkbmh266wkjbvuxcy20tfa2",
    },
    PublishedControl {
        identifier: "1ks6hwrtiiia8t2djn1iys62x",
        designator: "SH.REDSHIFT-SERVERLESS.DT.3",
        implementation_identifier: Some("RedshiftServerless.3"),
        common_control: "1d01qjgc798y7qvapb22amb3a",
    },
    PublishedControl {
        identifier: "27lgd3oknluio5kzcl324kr0d",
        designator: "CONFIG.EC2.DT.1",
        implementation_identifier: Some("EC2_INSTANCE_DETAILED_MONITORING_ENABLED"),
        common_control: "be13otgkbmy60qc52qmdvq7ko",
    },
    PublishedControl {
        identifier: "45du52gha9l59sznumimptmcj",
        designator: "CONFIG.KINESIS.DT.1",
        implementation_identifier: Some("KINESIS_STREAM_BACKUP_RETENTION_CHECK"),
        common_control: "cka0tukunopu3vqts04wqfq2z",
    },
    PublishedControl {
        identifier: "39o509cq5imkyls30q7qc6ynd",
        designator: "CT.EC2.PR.4",
        implementation_identifier: None,
        common_control: "9vdb29o7zzu3aiwpqh5m35gvq",
    },
];

/// Every control the catalog records a published mapping set for answers its set under the
/// ARN the catalog publishes it under, and reads back as that same control.
#[tokio::test]
async fn a_published_control_arn_resolves_to_its_mapping_set_and_to_its_record() {
    let emulator = Emulator::new();
    let catalog = Catalog::default();

    // The table and the catalog describe the same controls: a set recorded for a control
    // this table does not name would otherwise go unchecked here.
    let recorded = published_mapping_control_arns();
    assert_eq!(
        recorded.len(),
        PUBLISHED_CONTROLS.len(),
        "case catalog: the catalog records {} published mapping set(s) and this table names \
         {}",
        recorded.len(),
        PUBLISHED_CONTROLS.len()
    );

    for control in PUBLISHED_CONTROLS {
        let arn = catalog_arn(control.identifier);
        let case = control.designator;
        assert!(
            recorded.contains(&arn),
            "case {case}: expected the catalog to record a published mapping set under {arn}, \
             it records sets for {recorded:?}"
        );

        // The mapping set the ARN resolves to: every row names the control asked for, the
        // set is not empty, and it carries the compliance-framework requirements the
        // control satisfies, plus the common control it is published against where that
        // common control is one this catalog publishes — the relationships a caller builds
        // a cross-walk from.
        let body = format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#);
        let reported = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, None, &body).await;
        let expected = catalog
            .control_mappings
            .values()
            .filter(|record| record.control_arn == arn)
            .count();
        assert_eq!(
            reported.len(),
            expected,
            "case {case}: expected the {expected} mapping row(s) the catalog records for \
             {arn}, got {reported:?}"
        );
        assert!(
            !reported.is_empty(),
            "case {case}: a control the catalog publishes a mapping set for must not answer \
             an empty set"
        );
        for mapping in &reported {
            assert_eq!(
                mapping["ControlArn"].as_str(),
                Some(arn.as_str()),
                "case {case}: a reported row names the control it is published for, got \
                 {mapping:?}"
            );
            let kind = mapping["MappingType"].as_str().unwrap_or_default();
            assert!(
                MAPPING_TYPES.contains(&kind),
                "case {case}: {kind} is not a modelled MappingType {MAPPING_TYPES:?}"
            );
        }
        let kinds: BTreeSet<&str> = reported
            .iter()
            .filter_map(|mapping| mapping["MappingType"].as_str())
            .collect();
        assert!(
            kinds.contains("FRAMEWORK"),
            "case {case}: expected a FRAMEWORK row in the published set, got kinds \
             {kinds:?}"
        );
        assert!(
            kinds.contains("COMMON_CONTROL"),
            "case {case}: expected the COMMON_CONTROL row the catalog publishes for the \
             control, got kinds {kinds:?}"
        );
        let target = format!(
            "arn:aws:controlcatalog:::common-control/{}",
            control.common_control
        );
        assert!(
            reported.iter().any(|mapping| {
                mapping["MappingType"].as_str() == Some("COMMON_CONTROL")
                    && mapping["Mapping"]["CommonControl"]["CommonControlArn"].as_str()
                        == Some(target.as_str())
            }),
            "case {case}: expected a COMMON_CONTROL row naming {target}, got {reported:?}"
        );

        // The same ARN read through GetControl: the control the mapping rows name is the
        // control the catalog publishes under that identifier, so a caller that discovers
        // a row can read the control it is about.
        let record = emulator
            .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
            .await;
        assert_eq!(
            record["Arn"].as_str(),
            Some(arn.as_str()),
            "case {case}: expected GetControl to answer for {arn}, got {record:?}"
        );
        assert!(
            strings(&record, "Aliases").iter().any(|alias| alias == case),
            "case {case}: expected the published designator among the control's Aliases, got \
             {:?}",
            strings(&record, "Aliases")
        );
        assert_eq!(
            record["Implementation"]["Identifier"].as_str(),
            control.implementation_identifier,
            "case {case}: expected the implementing surface's identifier \
             {:?}, got {record:?}",
            control.implementation_identifier
        );
    }
}

/// Narrowing the same filter by `MappingTypes` partitions the published set, so each kind
/// of relationship is reachable on its own.
#[tokio::test]
async fn each_mapping_kind_of_a_published_set_is_reachable_on_its_own() {
    let emulator = Emulator::new();

    for control in PUBLISHED_CONTROLS {
        let arn = catalog_arn(control.identifier);
        let case = control.designator;
        let whole = drain(
            &emulator,
            MAPPINGS_PATH,
            MAPPINGS_KEY,
            None,
            &format!(r#"{{"Filter":{{"ControlArns":["{arn}"]}}}}"#),
        )
        .await;

        let mut covered: Vec<Value> = Vec::new();
        for kind in MAPPING_TYPES {
            let body = format!(
                r#"{{"Filter":{{"ControlArns":["{arn}"],"MappingTypes":["{kind}"]}}}}"#
            );
            let narrowed = drain(&emulator, MAPPINGS_PATH, MAPPINGS_KEY, Some(2), &body).await;
            for mapping in &narrowed {
                assert_eq!(
                    mapping["MappingType"].as_str(),
                    Some(kind),
                    "case {case} {kind}: the narrowed set carries only that kind, got \
                     {mapping:?}"
                );
            }
            covered.extend(narrowed);
        }
        assert_eq!(
            covered.len(),
            whole.len(),
            "case {case}: the per-kind filters must account for every row of the published \
             set, covered {} of {}",
            covered.len(),
            whole.len()
        );
    }
}
