// SPDX-License-Identifier: CC0-1.0

//! Cover for WHICH DOCUMENTATION SET the service-owned workload catalogue publishes an
//! entry's document in, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! RULE: the document a catalogue entry publishes sits in the documentation set of the
//! team that PUBLISHES that entry — a page of Launch Wizard's own user guide for an
//! application Launch Wizard deploys itself, and the solution's own implementation guide
//! in the AWS Solutions Library for a solution entry it deploys for its owner — never a
//! third documentation set keyed to the entry. A document outside its publisher's set
//! answers 200 and still deep-links every client that renders the catalogue to a page that
//! publisher does not serve.
//!
//! Which page inside the set an entry is documented at is `tests/all/
//! catalogue_published_documents.rs` (the address published with each entry, verbatim);
//! this suite is about the SET that address resolves inside, over every entry the
//! catalogue publishes rather than the one entry a report cites: the rows span both kinds
//! of publisher, the four applications Launch Wizard documents in its own guide (whose
//! page names follow no one template) and the three solutions documented in guides of
//! their own, one of them addressed at its guide's root rather than at a page inside it.

use serde_json::{json, Value};

use crate::harness::Harness;

/// The routes the model binds the two workload views to.
const WORKLOAD_PATH: &str = "/getWorkload";
/// See [`WORKLOAD_PATH`].
const WORKLOADS_PATH: &str = "/listWorkloads";

/// The host every publisher of this catalogue serves its documentation on.
const DOCUMENTATION_HOST: &str = "https://docs.aws.amazon.com/";

/// The documentation set Launch Wizard publishes the applications it deploys ITSELF in:
/// its own user guide.
const USER_GUIDE: &str = "https://docs.aws.amazon.com/launchwizard/latest/userguide/";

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
    /// The documentation set this publisher serves its guides in.
    fn documentation_set(self) -> &'static str {
        match self {
            Self::LaunchWizard => USER_GUIDE,
            Self::SolutionsLibrary => SOLUTIONS_LIBRARY,
        }
    }
}

/// Who publishes each entry of the catalogue this service answers from.
///
/// Source: the entries `state::CATALOGUE` publishes — the applications Launch Wizard
/// deploys itself (`GetWorkload`'s `documentationUrl` for each resolves inside Launch
/// Wizard's own user guide) and the AWS Solutions Library solutions it deploys as
/// workloads of their own, each documented in that solution's own implementation guide.
/// Every published entry must appear here, so an entry added to the catalogue names its
/// publisher rather than slipping through with a document in a set nobody serves.
const PUBLISHERS: &[(&str, Publisher)] = &[
    ("MicrosoftActiveDirectory", Publisher::LaunchWizard),
    ("SAP", Publisher::LaunchWizard),
    ("SQL", Publisher::LaunchWizard),
    ("RDGW", Publisher::LaunchWizard),
    ("SO0023", Publisher::SolutionsLibrary),
    ("SO0062", Publisher::SolutionsLibrary),
    ("SO0310", Publisher::SolutionsLibrary),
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
async fn every_entry_is_documented_in_the_documentation_set_of_the_team_that_publishes_it() {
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
        let publisher = PUBLISHERS
            .iter()
            .find(|(name, _)| name == workload)
            .map(|(_, publisher)| *publisher)
            .unwrap_or_else(|| {
                panic!("case {case:?}: a published entry must name who publishes it, got {listed:?}")
            });
        let expected_set = publisher.documentation_set();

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
            "case {case:?}: expected a document inside the {publisher:?} documentation set \
             {expected_set:?}, got {document:?}"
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
async fn no_entry_is_documented_in_a_documentation_set_keyed_to_the_entry() {
    let harness = Harness::new();

    // Every document the catalogue publishes resolves in one of the sets its publishers
    // serve — read off the listing itself, so an entry added to the catalogue is covered
    // here without this suite being edited. A set named after the entry (the service's own
    // set with the application appended, say) is therefore refused by this assertion even
    // though it is served on the same host.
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
        let set = document[DOCUMENTATION_HOST.len()..]
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        assert!(
            [USER_GUIDE, SOLUTIONS_LIBRARY].iter().any(|served| {
                served[DOCUMENTATION_HOST.len()..].split('/').next() == Some(set.as_str())
            }),
            "case {case:?}: expected the document to resolve in a documentation set its \
             publisher serves ({USER_GUIDE:?} or {SOLUTIONS_LIBRARY:?}), got the set {set:?} \
             in {document:?}"
        );
    }
}
