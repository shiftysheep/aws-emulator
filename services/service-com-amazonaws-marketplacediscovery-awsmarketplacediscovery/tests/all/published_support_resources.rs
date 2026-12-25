// SPDX-License-Identifier: CC0-1.0

//! What a record reports for the SUPPORT and INSTRUCTION resources it carries, down to the
//! optional label on each one.
//!
//! The rules under test:
//!
//! * A `Resource` member is reported only where the stored resource holds it.
//!   `Resource$displayName` is "[a]n optional human-readable label for the resource" while
//!   `resourceType`, `contentType` and `value` are `@required`
//!   (`smithy_query(query="shape",shape="Resource")`) — so a resource its seller published
//!   under a label carries that label and a resource it published bare carries NO
//!   `displayName` member at all, which is a different case to a typed client than a label
//!   the catalog filled the member in with. Whether a resource is labelled therefore follows
//!   the stored resource, not the format its content is in: the catalog publishes text
//!   resources of both kinds.
//! * A record reports EVERY resource its seller publishes, each classified as the resource IS.
//!   `ResourceType` declares `MANUFACTURER_SUPPORT` ("Support information from the seller")
//!   and `MANUFACTURER_INSTRUCTIONS` ("Usage instructions from the seller")
//!   (`smithy_query(query="shape",shape="ResourceType")`), and `ResourceContentType` the four
//!   formats a value can be in — so support information may reach a buyer in several formats
//!   at once, a record carries as many support resources as its seller publishes, and a
//!   support resource may stand anywhere in the list. A client that renders the seller's
//!   support section by filtering `resourceType == MANUFACTURER_SUPPORT` therefore sees every
//!   support channel the record holds, whatever its position or format.
//!
//! [`crate::record_carried_content`] pins that the two required enums are read off the stored
//! resource, and [`crate::seller_published_channels`] that the set a record reports is its own
//! seller's. What neither covers is the optional label and the composition of the support
//! entries, which is what a dropped or re-classified resource shows up in.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end, over `SearchListings` -> `GetListing` ->
//! `GetProduct` (the walk [`crate::catalog_drilldown::every_record`] makes). The batch reader
//! is covered by [`crate::batch_reads`], which holds `BatchGetProduct` to exactly what
//! `GetProduct` reports for the same record.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::catalog_drilldown::{array, every_record, ok, router, text};

/// One resource as a record reports it: its classification, the format its value is in, and
/// the label the record carries for it — `None` where the record reports no `displayName`
/// member at all, as against `Some("")` for a member present and blank.
type Reported = (String, String, Option<String>);

/// The resources `record` reports, in the order it reports them.
fn reported(record: &Value) -> Vec<Reported> {
    array(record, "resources")
        .iter()
        .map(|resource| {
            (
                text(resource, "resourceType"),
                text(resource, "contentType"),
                resource
                    .get("displayName")
                    .map(|label| label.as_str().unwrap_or_default().to_string()),
            )
        })
        .collect()
}

/// RULE: a record reports a resource's `displayName` only where the stored resource holds a
/// label — a present, non-blank label there, and NO member at all for a resource its seller
/// published bare — so the label is a property of the stored resource rather than of the
/// format its content is in or of its position in the list.
///
/// Rows: every record of the catalog, read as a listing and as a product; they differ along
/// what the rule generalises over — the seller that published the resource, the format the
/// value is in (all four are covered), the classification, and the position of the resource
/// in the record's list.
#[tokio::test]
async fn a_resource_is_labelled_only_where_the_record_holds_a_label() {
    let router = router();
    let records = every_record(&router).await;

    // Which `(contentType, labelled?)` combinations the catalog's records report: a label the
    // projection derived from the format would leave one of the two cases unreachable for
    // every format.
    let mut labelling: BTreeSet<(String, bool)> = BTreeSet::new();
    let mut labelled = 0_usize;
    let mut unlabelled = 0_usize;
    for (case, record) in &records {
        for (index, (resource_type, content_type, label)) in reported(record).iter().enumerate() {
            match label {
                Some(label) => {
                    assert!(
                        !label.trim().is_empty(),
                        "case {case} / resources[{index}] {resource_type} {content_type}: a \
                         resource the record labels reports a non-blank label, got {label:?}"
                    );
                    labelled += 1;
                }
                None => unlabelled += 1,
            }
            labelling.insert((content_type.clone(), label.is_some()));
        }
    }

    assert!(
        labelled > 0 && unlabelled > 0,
        "case the whole catalog: `displayName` is optional, so its records must report \
         resources carrying a label and resources carrying none, got {labelled} labelled and \
         {unlabelled} unlabelled"
    );
    for labelled in [true, false] {
        assert!(
            labelling.contains(&("OTHER".to_string(), labelled)),
            "case (OTHER, labelled={labelled}): whether a resource is labelled follows the \
             stored resource and not its format, so the catalog must report a text resource \
             carrying a label and one carrying none, got {labelling:?}"
        );
    }

    // The label is HELD, not composed per call: a second read of the same record restates it,
    // absences included.
    for (case, record) in records.iter().step_by((records.len() / 5).max(1)) {
        let (operation, input) = match record.get("productId") {
            Some(product_id) => ("getProduct", json!({ "productId": product_id })),
            None => (
                "getListing",
                json!({ "listingId": text(record, "listingId") }),
            ),
        };
        let again = ok(&router, operation, &input).await;
        assert_eq!(
            reported(&again),
            reported(record),
            "case {case}: a second read must restate the resources the record holds"
        );
    }
}

/// RULE: a record reports every resource its seller publishes, each classified as the resource
/// IS — so the number of `MANUFACTURER_SUPPORT` entries follows the record, support
/// information reaches a buyer in whatever formats the seller publishes it in (several at
/// once, where it does), and a support resource keeps its classification wherever it stands in
/// the list.
///
/// Rows: every record of the catalog, spanning sellers that answer support on a contact, on a
/// page they publish and in text; sellers that publish usage instructions and sellers that
/// publish none; and records whose support entries lead the list and records whose support
/// entries follow an instruction resource.
#[tokio::test]
async fn a_record_reports_every_support_resource_it_holds() {
    let router = router();
    let records = every_record(&router).await;

    // How many support resources each record reports, the format sets they come in, and
    // whether any record classifies a resource as support AFTER an instruction resource.
    let mut support_counts: BTreeSet<usize> = BTreeSet::new();
    let mut support_formats: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut several_formats = 0_usize;
    let mut support_after_instructions = 0_usize;
    for (case, record) in &records {
        let resources = reported(record);
        let support: Vec<&Reported> = resources
            .iter()
            .filter(|(resource_type, _, _)| resource_type == "MANUFACTURER_SUPPORT")
            .collect();
        let formats: BTreeSet<String> = support
            .iter()
            .map(|(_, content_type, _)| content_type.clone())
            .collect();
        assert_eq!(
            formats.len(),
            support.len(),
            "case {case}: a seller publishes each support channel once, got {support:?}"
        );
        if formats.len() > 1 {
            several_formats += 1;
        }
        let first_instruction = resources
            .iter()
            .position(|(resource_type, _, _)| resource_type == "MANUFACTURER_INSTRUCTIONS");
        let last_support = resources
            .iter()
            .rposition(|(resource_type, _, _)| resource_type == "MANUFACTURER_SUPPORT");
        if let (Some(instruction), Some(support)) = (first_instruction, last_support) {
            if support > instruction {
                support_after_instructions += 1;
            }
        }
        support_counts.insert(support.len());
        support_formats.insert(formats.into_iter().collect());
    }

    assert!(
        support_counts.len() > 2,
        "case the whole catalog: the number of support resources follows the record, so its \
         records must report differing counts, got {support_counts:?}"
    );
    assert!(
        support_counts.contains(&0),
        "case the whole catalog: a record whose seller publishes no support contact reports \
         none, got {support_counts:?}"
    );
    assert!(
        several_formats > 0,
        "case the whole catalog: support information may reach a buyer in several formats at \
         once, so some record must report support in more than one, got {support_formats:?}"
    );
    assert!(
        support_after_instructions > 0,
        "case the whole catalog: a resource is classified as what it IS and not by its \
         position, so some record must report a support resource standing after an \
         instruction resource, got none of {} records",
        records.len()
    );
    assert!(
        support_formats.len() > 2,
        "case the whole catalog: its sellers must publish support in differing sets of \
         formats, got {support_formats:?}"
    );
}
