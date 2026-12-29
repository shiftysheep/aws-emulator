// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule about the text AWS's lens catalog publishes for a lens
//! Amazon Web Services publishes: wherever that text is reported, it is the SAME text, read
//! from the one catalog row the lens has — and a lens whose published text the catalog does
//! not hold is described by none of those surfaces rather than by a different stand-in on
//! each.
//!
//! `LensSummary$Description` targets `LensDescription`, `@length(min: 1, max: 1024)`, and
//! every member of the summary is optional (`smithy_query(query="shape",
//! shape="LensSummary")`), so the model fixes neither the text nor whether it is reported:
//! the rule pinned here is that one lens has ONE description, whichever surface a client
//! reaches it through.
//!
//! The rule pinned here, over the WHOLE AWS-official library:
//!
//! 1. For a lens whose published text its catalog row holds, the library page, a page
//!    narrowed by the `LensName` AWS publishes the lens under, and `GetLens` all report that
//!    one text, non-empty and within the modelled length.
//! 2. For a lens whose published text the catalog does not hold, none of those three reports
//!    a `Description` at all — not an empty string, and not a text spelled over the lens's
//!    own name, which is a description this emulator would be composing rather than
//!    reporting.
//!
//! The rows are every row of `state::OFFICIAL_LENS_CATALOG`, so the lenses differ along
//! everything the rule generalises over — whether the catalog holds the lens's published text
//! at all, and, where it does, the form of that text (a sentence of the lens's own, the
//! catalog's short form over the lens's subject, a paragraph, a short wording that is
//! neither, and a sentence AWS words about the workloads rather than the lens) — and the
//! lenses this issue did not cite are rows like any other. The literal published values are
//! pinned per lens by `super::official_lens_published_catalog`; what is pinned HERE is that
//! the surfaces cannot disagree about them.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use serde_json::Value;

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{encode_path_segment, Client};

/// The page `ListLenses` is asked for: `MaxResults`'s modelled ceiling
/// (`@range(min: 1, max: 50)`), which holds the whole AWS-official library at once.
const FULL_PAGE: usize = 50;

/// `LensDescription`'s modelled `@length(min: 1, max: 1024)`
/// (`smithy_query(query="shape", shape="LensSummary")`).
const DESCRIPTION_LENGTH: (usize, usize) = (1, 1024);

/// One string member of a JSON object, `None` when the object carries none.
fn text(value: &Value, name: &str) -> Option<String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The summaries `GET /lenses?<query>` answers with.
async fn summaries(client: &Client, query: &str, case: &str) -> Vec<Value> {
    let answer = client.send("GET", &format!("/lenses?{query}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListLenses 200, got {answer:?}"
    );
    answer
        .body
        .get("LensSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected LensSummaries, got {answer:?}"))
}

/// The summary of the lens `alias` names among `listed`.
fn summary_of(listed: &[Value], alias: &str, case: &str) -> Value {
    listed
        .iter()
        .find(|summary| text(summary, "LensAlias").as_deref() == Some(alias))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {alias:?} must be listed, got {listed:?}"))
}

/// Rules 1 and 2, over every row of the AWS-official catalog.
#[tokio::test]
async fn every_surface_describes_a_lens_with_the_one_text_its_catalog_row_holds() {
    let client = Client::new();
    let library = summaries(
        &client,
        &format!("LensType=AWS_OFFICIAL&MaxResults={FULL_PAGE}"),
        "library",
    )
    .await;
    assert_eq!(
        library.len(),
        state::OFFICIAL_LENS_CATALOG.len(),
        "case \"library\": expected one summary per catalog row, got {library:?}"
    );

    let mut described = 0usize;
    let mut undescribed = 0usize;
    for official in state::OFFICIAL_LENS_CATALOG {
        let case = official.alias;
        let listed = summary_of(&library, official.alias, case);
        let name = text(&listed, "LensName").unwrap_or_default();

        // The same lens, reached by the name AWS publishes it under...
        let by_name = summaries(
            &client,
            &format!("LensName={}", encode_path_segment(&name)),
            case,
        )
        .await;
        let narrowed = summary_of(&by_name, official.alias, case);

        // ...and read on its own.
        let answer = client
            .send(
                "GET",
                &format!("/lenses/{}", encode_path_segment(official.alias)),
                None,
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected GetLens 200, got {answer:?}"
        );
        let read = answer.body.get("Lens").cloned().unwrap_or(Value::Null);

        let reported = [
            ("ListLenses", text(&listed, "Description")),
            ("ListLenses?LensName", text(&narrowed, "Description")),
            ("GetLens", text(&read, "Description")),
        ];
        match official.description {
            // Rule 1: the lens's published text, the same on every surface.
            Some(published) => {
                described += 1;
                assert!(
                    (DESCRIPTION_LENGTH.0..=DESCRIPTION_LENGTH.1).contains(&published.len()),
                    "case {case:?}: Description is @length{DESCRIPTION_LENGTH:?}, got \
                     {published:?}"
                );
                for (surface, carried) in &reported {
                    assert_eq!(
                        carried.as_deref(),
                        Some(published),
                        "case {case:?}: {surface} must report the lens's published text, got \
                         {carried:?}"
                    );
                }
            }
            // Rule 2: nothing, on every surface — never an empty string, and never the
            // short form over the lens's own name.
            None => {
                undescribed += 1;
                let spelled_from_the_name = format!(
                    "{}{}{}",
                    state::CATALOG_DESCRIPTION_PREFIX,
                    name.strip_suffix(state::LENS_NAME_SUFFIX).unwrap_or(&name),
                    state::CATALOG_DESCRIPTION_SUFFIX
                );
                for (surface, carried) in &reported {
                    assert!(
                        carried.is_none(),
                        "case {case:?}: the catalog holds no published text for this lens, so \
                         {surface} reports no Description, got {carried:?}"
                    );
                    assert_ne!(
                        carried.as_deref(),
                        Some(spelled_from_the_name.as_str()),
                        "case {case:?}: {surface} must not describe the lens with a form \
                         spelled over its own name"
                    );
                }
            }
        }
    }

    // The library exercises both halves of the rule, so neither branch can pass vacuously.
    assert!(
        described > 0 && undescribed > 0,
        "case \"library\": expected lenses both with and without published text, got \
         {described} described and {undescribed} undescribed"
    );
}
