// SPDX-License-Identifier: CC0-1.0

//! Cover for WHICH DOCUMENTATION SET the service-owned workload catalogue publishes an
//! entry's document in, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! RULE: the document a catalogue entry publishes sits in the documentation set that
//! entry's own row names, and that set is one the team which PUBLISHES the entry serves —
//! Launch Wizard's own guides for an application Launch Wizard deploys itself (its general
//! user guide, and the guide it publishes for one application of its own), and the
//! solution's own implementation guide in the AWS Solutions Library for a solution entry it
//! deploys for its owner — never a documentation set no publisher of this catalogue serves.
//! A document outside the set its entry is documented in answers 200 and still deep-links
//! every client that renders the catalogue to a page that publisher does not serve.
//!
//! Which page inside the set an entry is documented at is `tests/all/
//! catalogue_published_documents.rs` (the address published with each entry, verbatim);
//! this suite is about the SET that address resolves inside, over every entry the
//! catalogue publishes rather than the one entry a report cites: the rows span both kinds
//! of publisher, the four applications Launch Wizard documents in guides of its own (in
//! two different sets, whose page names follow no one template) and the three solutions
//! documented in guides of their own, one of them addressed at its guide's root rather
//! than at a page inside it.

use serde_json::{json, Value};

use crate::harness::Harness;

/// The routes the model binds the two workload views to.
const WORKLOAD_PATH: &str = "/getWorkload";
/// See [`WORKLOAD_PATH`].
const WORKLOADS_PATH: &str = "/listWorkloads";

/// The host every publisher of this catalogue serves its documentation on.
const DOCUMENTATION_HOST: &str = "https://docs.aws.amazon.com/";

/// The documentation set Launch Wizard publishes most of the applications it deploys
/// ITSELF in: its general user guide.
const USER_GUIDE: &str = "https://docs.aws.amazon.com/launchwizard/latest/userguide/";

/// The other documentation set Launch Wizard serves an application entry's guide in: the
/// guide it publishes for ONE application of its own, beside [`USER_GUIDE`]. Which set an
/// entry is documented in is data of that entry, not of its publisher.
const APPLICATION_GUIDE: &str = "https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/";

/// The documentation set the AWS Solutions Library publishes a solution's own
/// implementation guide in: one guide per solution under this root.
const SOLUTIONS_LIBRARY: &str = "https://docs.aws.amazon.com/solutions/latest/";

/// Who publishes a catalogue entry, which is what decides the documentation set its
/// document sits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Publisher {
    /// Launch Wizard itself, which documents the applications it deploys in [`USER_GUIDE`].
    LaunchWizard,
    /// The team that owns an AWS Solutions Library solution Launch Wizard deploys as a
    /// workload of its own, which documents it in a guide under [`SOLUTIONS_LIBRARY`].
    SolutionsLibrary,
}

impl Publisher {
    /// The documentation sets this publisher serves its guides in.
    fn documentation_sets(self) -> &'static [&'static str] {
        match self {
            Self::LaunchWizard => &[USER_GUIDE, APPLICATION_GUIDE],
            Self::SolutionsLibrary => &[SOLUTIONS_LIBRARY],
        }
    }
}

/// Every documentation set a publisher of this catalogue serves, which is where every
/// published document must resolve.
fn served_sets() -> Vec<&'static str> {
    [Publisher::LaunchWizard, Publisher::SolutionsLibrary]
        .into_iter()
        .flat_map(|publisher| publisher.documentation_sets().iter().copied())
        .collect()
}

/// Which documentation set each entry of the catalogue this service answers from is
/// documented in, beside the publisher that serves that set.
///
/// Source: the entries `state::CATALOGUE` publishes — the applications Launch Wizard
/// deploys itself, documented in a guide of its own (its general user guide, or the guide
/// it publishes for that one application), and the AWS Solutions Library solutions it
/// deploys as workloads of their own, each documented in that solution's own
/// implementation guide. The SET is stated per ENTRY, not per publisher: an entry
/// documented in the wrong one of its publisher's sets is refused here. Every published
/// entry must appear, so an entry added to the catalogue names the set it is documented in
/// rather than slipping through with a document in a set nobody serves.
const DOCUMENTED_IN: &[(&str, Publisher, &str)] = &[
    (
        "MicrosoftActiveDirectory",
        Publisher::LaunchWizard,
        USER_GUIDE,
    ),
    ("SAP", Publisher::LaunchWizard, APPLICATION_GUIDE),
    ("SQL", Publisher::LaunchWizard, USER_GUIDE),
    ("RDGW", Publisher::LaunchWizard, USER_GUIDE),
    ("SO0023", Publisher::SolutionsLibrary, SOLUTIONS_LIBRARY),
    ("SO0062", Publisher::SolutionsLibrary, SOLUTIONS_LIBRARY),
    ("SO0310", Publisher::SolutionsLibrary, SOLUTIONS_LIBRARY),
];

/// The `workloadName`s the catalogue listing publishes, with the `documentationUrl` each
/// summary carries (`None` for an entry that publishes no document).
async fn published_documents(harness: &Harness) -> Vec<(String, Option<String>)> {
    let body = harness.ok("listWorkloads", WORKLOADS_PATH, json!({})).await;
    body["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list, got {body}"))
        .iter()
        .map(|summary| {
            let name = summary["workloadName"]
                .as_str()
                .unwrap_or_else(|| panic!("a catalogue entry must carry workloadName: {summary}"))
                .to_string();
            let document = summary
                .get("documentationUrl")
                .and_then(Value::as_str)
                .map(str::to_string);
            (name, document)
        })
        .collect()
}

/// The `documentationUrl` of the record `GetWorkload` reports for `name`.
async fn document_of_entry(harness: &Harness, name: &str) -> Option<String> {
    let body = harness
        .ok(name, WORKLOAD_PATH, json!({"workloadName": name}))
        .await;
    body["workload"]
        .get("documentationUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[tokio::test]
async fn every_entry_is_documented_in_the_documentation_set_its_own_row_names() {
    let harness = Harness::new();
    let listed = published_documents(&harness).await;
    assert!(
        listed.len() >= 2,
        "the catalogue must publish more than one entry for these rows to span both kinds of \
         publisher, got {listed:?}"
    );

    let mut per_publisher: Vec<(String, Publisher)> = Vec::new();
    for (workload, listed_document) in &listed {
        let case = workload.as_str();
        let (publisher, expected_set) = DOCUMENTED_IN
            .iter()
            .find(|(name, _, _)| name == workload)
            .map(|(_, publisher, set)| (*publisher, *set))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a published entry must name the set it is documented in, \
                     got {listed:?}"
                )
            });
        // The set an entry names is one its publisher serves, so the two statements cannot
        // drift apart: an entry documented in a set no publisher of this catalogue serves
        // fails here before a document is even read.
        assert!(
            publisher.documentation_sets().contains(&expected_set),
            "case {case:?}: expected a set the {publisher:?} publisher serves ({:?}), got \
             {expected_set:?}",
            publisher.documentation_sets()
        );

        // Both views read the one record, so the set is judged on the address a client
        // gets from either of them.
        let read_document = document_of_entry(&harness, workload).await;
        assert_eq!(
            read_document, *listed_document,
            "case {case:?}: the entry read and the listing must report one document, got \
             {read_document:?} and {listed_document:?}"
        );
        let Some(document) = read_document else {
            // An entry the catalogue publishes no document for has no address to place in
            // a set, and reports the member by leaving it out.
            continue;
        };

        assert!(
            document.starts_with(expected_set),
            "case {case:?}: expected the document to resolve in the set this entry is \
             documented in {expected_set:?}, got {document:?}"
        );

        // And the address names a guide of that set rather than the set's own root: a page
        // inside a guide, or the root of one guide of the Solutions Library.
        let inside_set = &document[expected_set.len()..];
        assert!(
            !inside_set.is_empty() && !inside_set.starts_with('/'),
            "case {case:?}: expected a document addressed inside {expected_set:?}, got \
             {document:?}"
        );
        per_publisher.push((workload.clone(), publisher));
    }

    // The rows span both publishers, so the rule is asserted about a SET per publisher and
    // not about one set the whole catalogue happens to share.
    for publisher in [Publisher::LaunchWizard, Publisher::SolutionsLibrary] {
        assert!(
            per_publisher
                .iter()
                .any(|(_, published_by)| *published_by == publisher),
            "the rows must cover {publisher:?}, got {per_publisher:?}"
        );
    }
}

#[tokio::test]
async fn no_entry_is_documented_outside_the_sets_this_catalogues_publishers_serve() {
    let harness = Harness::new();
    let served = served_sets();

    // Every document the catalogue publishes resolves in one of the sets its publishers
    // serve — read off the listing itself, so an entry added to the catalogue is covered
    // here without this suite being edited. A set no publisher of this catalogue serves is
    // therefore refused by this assertion even though it is served on the same host.
    for (workload, document) in published_documents(&harness).await {
        let case = workload.as_str();
        let Some(document) = document else {
            continue;
        };
        assert!(
            document.starts_with(DOCUMENTATION_HOST),
            "case {case:?}: a published document must be absolute on {DOCUMENTATION_HOST:?}, \
             got {document:?}"
        );
        assert!(
            served.iter().any(|set| document.starts_with(set)),
            "case {case:?}: expected the document to resolve in a documentation set one of \
             this catalogue's publishers serves ({served:?}), got {document:?}"
        );
    }

    // And the sets are not one set the whole catalogue shares: the entries differ in which
    // of them documents them, so the set is read off the entry rather than assumed.
    let sets: std::collections::BTreeSet<&&str> = published_documents(&harness)
        .await
        .iter()
        .filter_map(|(_, document)| document.clone())
        .filter_map(|document| served.iter().find(|set| document.starts_with(**set)))
        .collect();
    assert!(
        sets.len() >= 2,
        "the published catalogue must span more than one documentation set for this rule to \
         be about a set per entry, got {sets:?}"
    );
}
