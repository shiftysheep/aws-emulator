// SPDX-License-Identifier: CC0-1.0

//! Instance-specific sections in a RabbitMQ configuration document, driven over the wire.
//!
//! RULE: a RabbitMQ Cuttlefish document may carry instance-specific sections — a marker
//! line `{{<instanceType>.<mode>}}` opens and closes one — and the service parses such a
//! document: a marker naming one of the resource-limit modes Amazon MQ publishes
//! (`state::INSTANCE_SECTION_MODES`) is a statement the document may carry, so the write
//! is accepted and lands as the next revision, while a marker naming any other mode names
//! a section the service does not have and the write is refused with the modelled
//! `BadRequestException` — HTTP 400, `errorAttribute` naming `data`, and the unparsable
//! sentence whose reason names the marker's own contents and the 1-based line it stands
//! on. A refused write leaves the revision chain exactly as it was.
//!
//! The tables span what the rule generalises over: each published mode, several modes
//! outside the set (and a marker carrying no mode at all), the instance type the marker
//! names (both families, several sizes), where the marker stands in the document (its
//! first line, a later one, after comments and blank lines), and what the section
//! encloses (one assignment, several, a comment).
//!
//! The wire harness and the configuration helpers are shared with
//! [`crate::broker_lifecycle`] and [`crate::configuration_wire_form`], so every call goes
//! through `MultiServiceRouter::dispatch`.

use serde_json::Value;

use service_com_amazonaws_mq_mq::state::{
    ENGINE_TYPE_RABBITMQ, FIRST_CONFIGURATION_REVISION, INSTANCE_SECTION_MODES,
};

use crate::broker_lifecycle::{string_at, Mq};
use crate::configuration_document_syntax::configuration_of;
use crate::configuration_wire_form::base64_data;

/// Amazon MQ's whole sentence for a `Data` whose document it could not parse: fixed text
/// whose only variable part is the parser's reason.
fn unparsable_message(reason: &str) -> String {
    format!(
        "The specified configuration data could not be parsed for reason [{reason}]. \
         Check your syntax."
    )
}

/// The reason a parse reports for a marker naming a section the service does not have.
fn invalid_section(section: &str, line: usize) -> String {
    format!("invalid section [{section}] at line {line}")
}

/// A document whose body is `before`, then a section opened and closed by the marker for
/// `instance_type` in `mode`, enclosing `settings`.
fn document_with_section(
    before: &str,
    instance_type: &str,
    mode: &str,
    settings: &str,
) -> String {
    format!("{before}{{{{{instance_type}.{mode}}}}}\n{settings}{{{{{instance_type}.{mode}}}}}\n")
}

/// The 1-based line the marker of [`document_with_section`] stands on.
fn marker_line(before: &str) -> usize {
    before.lines().count() + 1
}

/// One shape of document the table builds a section into: what stands before the marker
/// and what the section encloses.
struct Shape {
    what: &'static str,
    before: &'static str,
    settings: &'static str,
}

/// Rows differing along where the marker stands and what the section holds.
const SHAPES: &[Shape] = &[
    Shape {
        what: "a section on the document's first line, holding one assignment",
        before: "",
        settings: "connection_max = 2000\n",
    },
    Shape {
        what: "a section after a setting and a blank line",
        before: "connection_max = 1000\n\n",
        settings: "connection_max = 2000\n",
    },
    Shape {
        what: "a section after comments and settings, holding several statements",
        before: "# resource limits\nconnection_max = 1000\nchannel_max = 200\n",
        settings: "# raised for the larger instance\nconnection_max = 2000\nchannel_max = 400\n",
    },
    Shape {
        what: "a section holding only a comment",
        before: "connection_max = 1000\n",
        settings: "# nothing raised yet\n",
    },
];

/// The instance types the markers name — both families and several sizes, written the
/// way a marker writes them (the host instance type without the `mq.` prefix).
const MARKER_INSTANCE_TYPES: &[&str] = &["m7g.large", "m7g.8xlarge", "m5.xlarge"];

/// The configuration's latest revision number, read back through its own describe.
async fn latest_revision(mq: &Mq, case: &str, id: &str) -> i64 {
    let (status, code, described) = mq.describe_configuration(id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the configuration to read back, got {status} {code:?} \
         {described:?}"
    );
    described
        .pointer("/latestRevision/revision")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: no latestRevision.revision in {described:?}"))
}

/// How many revisions the chain holds, through the listing.
async fn revisions_held(mq: &Mq, case: &str, id: &str) -> usize {
    let (status, code, listed) = mq.list_configuration_revisions(id, "maxResults=100").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} {code:?} {listed:?}"
    );
    listed
        .pointer("/revisions")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE, accepted half: a document carrying a section in a published mode is parsed and
/// lands as the next revision, whatever the section encloses and wherever it stands —
/// and the revision reads back carrying that document.
#[tokio::test]
async fn a_section_in_a_published_mode_is_accepted_and_lands_as_the_next_revision() {
    let mq = Mq::new("us-east-1");
    let mut rows = 0usize;

    for (index, shape) in SHAPES.iter().enumerate() {
        for mode in INSTANCE_SECTION_MODES {
            for instance_type in MARKER_INSTANCE_TYPES {
                let case = format!("{} as {instance_type}.{mode}", shape.what);
                let id = configuration_of(
                    &mq,
                    &case,
                    &format!("section-ok-{index}-{mode}-{rows}"),
                    ENGINE_TYPE_RABBITMQ,
                )
                .await;
                let document =
                    document_with_section(shape.before, instance_type, mode, shape.settings);
                let data = base64_data(&document);

                let (status, code, updated) = mq
                    .update_configuration(&id, &data, Some("instance-specific limits"))
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the document to be accepted, got {status} \
                     {code:?} {updated:?}"
                );
                let next = i64::from(FIRST_CONFIGURATION_REVISION) + 1;
                assert_eq!(
                    updated
                        .pointer("/latestRevision/revision")
                        .and_then(Value::as_i64),
                    Some(next),
                    "case {case:?}: the accepted write takes the next revision number, \
                     got {updated:?}"
                );

                // The revision carries the document this write sent: a Cuttlefish
                // configuration has no element to rewrite, so it is stored as sent.
                let (status, code, read) = mq
                    .describe_configuration_revision(&id, &next.to_string())
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the revision to read back, got {status} {code:?} \
                     {read:?}"
                );
                assert_eq!(
                    read.pointer("/data").and_then(Value::as_str),
                    Some(data.as_str()),
                    "case {case:?}: expected the document this write sent, got {read:?}"
                );
                rows += 1;
            }
        }
    }

    assert_eq!(
        rows,
        SHAPES.len() * INSTANCE_SECTION_MODES.len() * MARKER_INSTANCE_TYPES.len(),
        "every shape must be exercised in every published mode on every instance type, \
         covered {rows}"
    );
}

/// RULE, refused half: a marker naming a mode outside the published set is refused with
/// the reason naming the marker's contents and its line, and the chain is untouched.
#[tokio::test]
async fn a_section_mode_outside_the_published_set_is_refused_naming_the_section() {
    let mq = Mq::new("eu-west-2");
    let mut rows = 0usize;

    // Modes outside the set, built from the published set rather than from one recorded
    // request: the mode between the published ones, one past the largest, zero, a
    // non-numeric mode, and a marker carrying no mode at all.
    let outside: Vec<String> = vec![
        "2".to_string(),
        "4".to_string(),
        "0".to_string(),
        "x".to_string(),
        String::new(),
    ];

    for (index, shape) in SHAPES.iter().enumerate() {
        for mode in &outside {
            let instance_type = MARKER_INSTANCE_TYPES[rows % MARKER_INSTANCE_TYPES.len()];
            let case = format!("{} as {instance_type}.{mode}", shape.what);
            let id = configuration_of(
                &mq,
                &case,
                &format!("section-refused-{index}-{rows}"),
                ENGINE_TYPE_RABBITMQ,
            )
            .await;
            let document = document_with_section(shape.before, instance_type, mode, shape.settings);

            let (status, code, answer) = mq
                .update_configuration(&id, &base64_data(&document), Some("a refused write"))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {code:?} {answer:?}"
            );
            assert_eq!(
                code, "BadRequestException",
                "case {case:?}: expected BadRequestException, got {code:?} {answer:?}"
            );
            assert_eq!(
                answer.pointer("/errorAttribute").and_then(Value::as_str),
                Some("data"),
                "case {case:?}: the refusal must name the member at fault, got {answer:?}"
            );
            assert_eq!(
                string_at(&answer, "/message"),
                unparsable_message(&invalid_section(
                    &format!("{instance_type}.{mode}"),
                    marker_line(shape.before)
                )),
                "case {case:?}: unexpected refusal sentence, got {answer:?}"
            );

            // Nothing was taken: the chain still holds only the create's revision.
            assert_eq!(
                latest_revision(&mq, &case, &id).await,
                i64::from(FIRST_CONFIGURATION_REVISION),
                "case {case:?}: a refused write must make no revision"
            );
            assert_eq!(
                revisions_held(&mq, &case, &id).await,
                1,
                "case {case:?}: the chain must still hold only the create's revision"
            );
            rows += 1;
        }
    }

    assert_eq!(
        rows,
        SHAPES.len() * outside.len(),
        "every shape must be exercised on every mode outside the set, covered {rows}"
    );
}

/// A refused mode does not poison the configuration: the accepted mode that follows it
/// takes the revision number the refused write did not take.
#[tokio::test]
async fn an_accepted_section_follows_a_refused_one_on_the_same_configuration() {
    let mq = Mq::new("us-east-1");
    let case = "a refused mode then a published one";
    let id = configuration_of(&mq, case, "section-after-refusal", ENGINE_TYPE_RABBITMQ).await;

    let refused = document_with_section(
        "connection_max = 1000\n\n",
        "m7g.large",
        "2",
        "connection_max = 2000\n",
    );
    let (status, code, answer) = mq
        .update_configuration(&id, &base64_data(&refused), None)
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the unpublished mode must be refused, got {status} {code:?} {answer:?}"
    );

    for (offset, mode) in INSTANCE_SECTION_MODES.iter().enumerate() {
        let accepted = document_with_section(
            "connection_max = 1000\n\n",
            "m7g.large",
            mode,
            "connection_max = 2000\n",
        );
        let (status, code, updated) = mq
            .update_configuration(&id, &base64_data(&accepted), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} mode {mode}: expected 200, got {status} {code:?} {updated:?}"
        );
        assert_eq!(
            updated
                .pointer("/latestRevision/revision")
                .and_then(Value::as_i64),
            Some(i64::from(FIRST_CONFIGURATION_REVISION) + offset as i64 + 1),
            "case {case:?} mode {mode}: the accepted write takes the number the refused one \
             did not, got {updated:?}"
        );
    }
}
