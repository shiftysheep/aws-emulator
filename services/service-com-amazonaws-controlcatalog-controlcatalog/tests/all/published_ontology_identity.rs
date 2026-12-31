// SPDX-License-Identifier: CC0-1.0

//! Every entry of the catalog's ontology is reported under the identifier the catalog
//! PUBLISHES for it, and nothing else is reported at all.
//!
//! The Control Catalog is a read-only publication: the opaque identifier an entry's ARN
//! carries is assigned by Amazon Web Services and is derivable from nothing in the
//! request, so it can only be reported where this project holds it. A subject the library
//! covers whose published identifier this project does NOT hold is therefore not a
//! published entry: `ListDomains`, `ListObjectives` and `ListCommonControls` do not report
//! it, nothing they report names it, and no control mapping names it either — an entry
//! served under an identifier derived here would hand a client an ARN the real catalog
//! never issued, which resolves to nothing on the service the client joins its own records
//! against, which no real `ObjectiveFilter` or `CommonControlFilter` accepts, and which
//! takes the place of the entry the library really publishes for that subject.
//!
//! The tables below span the three kinds the ontology publishes, both sides of the rule
//! (a subject served under its published identifier, and a subject not served at all) and
//! both surfaces that can name an entry (the listings and `ListControlMappings`). The
//! population checks are generated from what the service serves, so the rule holds over
//! every entry rather than the rows named by hand.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::control_catalog::{at_path, catalog_kind_arn, drain, Emulator};

/// One entry the library publishes that this project holds the published identity of:
/// `(kind, the identifier its published ARN carries, its published name)`.
///
/// Source: the Control Catalog's own published ontology, as
/// `src/state/published_ontology.rs` records it (that module's header carries the
/// provenance of the table and of every identifier in it). One row per kind the ontology
/// publishes, each from a different branch of the library.
const SERVED_UNDER_A_PUBLISHED_IDENTIFIER: &[(&str, &str, &str)] = &[
    ("domain", "acslzu9jr992jv4hjejegjnf0", "Incident management"),
    ("objective", "14qj3s9axkdma059lhktc14dx", "Change management"),
    ("objective", "3frxxgl64u9kzttiuheywykf7", "Asset maintenance"),
    ("common-control", "6t8w2wjlti9bo06g9ouomz7al", "Key rotation"),
    ("common-control", "gr180qll01cux9k41amnf002", "Asset labeling"),
];

/// One subject the library covers whose published identifier this project does NOT hold:
/// `(kind, the name the ontology table carries for the subject)`.
///
/// Source: the subjects `src/state/published_ontology.rs` carries as the cross-walk a
/// control's row names, with no entry in that module's published-identifier table. They
/// span five of the library's domains, both kinds an ontology entry below a domain can be,
/// and the two subjects the published control table names most often as the common control
/// its rows implement — so a regression that re-admits derived identifiers shows up here
/// however it is reintroduced.
const NOT_SERVED_AT_ALL: &[(&str, &str)] = &[
    ("objective", "Asset handling"),
    ("objective", "Data loss prevention"),
    ("objective", "Limit exposure"),
    ("objective", "Manage logs"),
    ("objective", "Code review and testing"),
    ("objective", "Compliance management"),
    ("common-control", "Removable media handling"),
    ("common-control", "Restrict public access"),
    ("common-control", "Enable centralized logging"),
    ("common-control", "Sensitive data discovery"),
];

/// The listing that reports entries of `kind`, as `(route, items key)`.
fn listing(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "domain" => ("/domains", "Domains"),
        "objective" => ("/objectives", "Objectives"),
        "common-control" => ("/common-controls", "CommonControls"),
        other => panic!("case {other}: the ontology publishes no entry of this kind"),
    }
}

/// Everything the listing for `kind` reports, drained across pages.
async fn served(emulator: &Emulator, kind: &str) -> Vec<Value> {
    let (route, items_key) = listing(kind);
    drain(emulator, route, items_key, None, "{}").await
}

/// Every entry the three listings report carries the identifier the catalog publishes for
/// it: a subject whose published identifier this project holds is reported under exactly
/// that ARN, and a subject whose published identifier it does not hold is not reported at
/// all — under a derived ARN or under any other.
#[tokio::test]
async fn an_ontology_entry_is_reported_only_under_its_published_identifier() {
    let emulator = Emulator::new();

    for (kind, identifier, name) in SERVED_UNDER_A_PUBLISHED_IDENTIFIER {
        let case = format!("{kind} {identifier}");
        let entries = served(&emulator, kind).await;
        let arn = catalog_kind_arn(kind, identifier);
        let named: Vec<&Value> = entries
            .iter()
            .filter(|entry| at_path(entry, &["Name"]) == Some(*name))
            .collect();
        assert_eq!(
            named.len(),
            1,
            "case {case}: the published subject {name:?} must be reported exactly once, got \
             {} entries",
            named.len()
        );
        assert_eq!(
            at_path(named[0], &["Arn"]),
            Some(arn.as_str()),
            "case {case}: expected the published ARN {arn}, got {:?}",
            named[0]["Arn"]
        );
    }

    for (kind, name) in NOT_SERVED_AT_ALL {
        let case = format!("{kind} {name:?}");
        let entries = served(&emulator, kind).await;
        let reported: Vec<&Value> = entries
            .iter()
            .filter(|entry| at_path(entry, &["Name"]) == Some(*name))
            .collect();
        assert!(
            reported.is_empty(),
            "case {case}: this project holds no identifier the catalog publishes this \
             subject under, so no listing may report it, got {reported:?}"
        );
    }
}

/// Nothing the catalog reports names an ontology entry the catalog does not serve: every
/// objective reports a domain `ListDomains` serves, every common control reports an
/// objective and a domain the listings serve, and every COMMON_CONTROL control mapping
/// names a common control `ListCommonControls` serves.
///
/// This is the other half of the rule — an entry reported only under its published
/// identifier is worth nothing if a neighbouring surface still hands the client a
/// reference to an entry that does not exist — and it is generated from the whole served
/// population rather than from the rows above.
#[tokio::test]
async fn nothing_the_catalog_reports_names_an_entry_it_does_not_serve() {
    let emulator = Emulator::new();

    let arns = |entries: &[Value]| -> BTreeSet<String> {
        entries
            .iter()
            .filter_map(|entry| at_path(entry, &["Arn"]).map(str::to_string))
            .collect()
    };
    let domains = served(&emulator, "domain").await;
    let objectives = served(&emulator, "objective").await;
    let common_controls = served(&emulator, "common-control").await;
    let domain_arns = arns(&domains);
    let objective_arns = arns(&objectives);
    let common_control_arns = arns(&common_controls);

    assert!(
        !objective_arns.is_empty() && !common_control_arns.is_empty(),
        "case catalog: the published library must be served for this rule to have rows, got \
         {} objectives and {} common controls",
        objective_arns.len(),
        common_control_arns.len()
    );

    for objective in &objectives {
        let case = format!("objective {:?}", objective["Arn"]);
        let domain = at_path(objective, &["Domain", "Arn"]).unwrap_or_default();
        assert!(
            domain_arns.contains(domain),
            "case {case}: reports the domain {domain:?}, which ListDomains does not serve"
        );
    }
    for common_control in &common_controls {
        let case = format!("common control {:?}", common_control["Arn"]);
        let objective = at_path(common_control, &["Objective", "Arn"]).unwrap_or_default();
        let domain = at_path(common_control, &["Domain", "Arn"]).unwrap_or_default();
        assert!(
            objective_arns.contains(objective),
            "case {case}: reports the objective {objective:?}, which ListObjectives does not \
             serve"
        );
        assert!(
            domain_arns.contains(domain),
            "case {case}: reports the domain {domain:?}, which ListDomains does not serve"
        );
    }

    // Every COMMON_CONTROL row of every control's mapping set, over the whole collection.
    let mappings = drain(
        &emulator,
        crate::control_mappings::MAPPINGS_PATH,
        crate::control_mappings::MAPPINGS_KEY,
        None,
        "{}",
    )
    .await;
    let mut rows = 0usize;
    for mapping in &mappings {
        let Some(named) = at_path(mapping, &["Mapping", "CommonControl", "CommonControlArn"])
        else {
            continue;
        };
        rows += 1;
        assert!(
            common_control_arns.contains(named)
                || service_com_amazonaws_controlcatalog_controlcatalog::state::
                    mapping_only_common_control_arns()
                    .iter()
                    .any(|recorded| recorded == named),
            "case mapping {mapping:?}: names the common control {named:?}, which neither \
             ListCommonControls serves nor the published mapping table records an identifier \
             for"
        );
    }
    assert!(
        rows > 0,
        "case catalog: the catalog must report COMMON_CONTROL mappings for this rule to \
         have rows, got {} mappings in total",
        mappings.len()
    );
}
