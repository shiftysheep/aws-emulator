// SPDX-License-Identifier: CC0-1.0

//! What this data plane serves for a stream whose delete the Kinesis Video Streams control
//! plane has ACCEPTED, while that plane still holds the record.
//!
//! The rule under test, one level above any single recorded call:
//!
//! > A delete the control plane answers 200 makes the resource's data inaccessible from
//! > that moment: a data plane that resolves a stream through the control-plane registry
//! > serves nothing for a record marked for deletion — neither a read nor a write — rather
//! > than serving it until the clock gets round to removing the record. The record itself
//! > stays, and the control plane keeps reporting it, so the two planes differ exactly as
//! > `DeleteStream` documents: "marks the stream for deletion, and makes the data in the
//! > stream inaccessible immediately".
//!
//! The rows span what the rule generalises over: how much media the stream held when the
//! delete was accepted (none, one chunk, a log of several), both identifier forms, and the
//! start selectors that read from either end of a log or after a named fragment — plus the
//! producer side, which must no longer take media for such a stream either. Every read is
//! taken while the registry still holds the record in `DELETING`, which is the window the
//! issue recorded a served read in.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as control_plane;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, json, status, Harness, REGION};
use crate::refusal_message_fidelity::message;

/// The media this suite produces, of differing lengths and contents so a payload that
/// served the wrong stream's log cannot pass.
const MEDIA: &[&[u8]] = &[b"delete-probe-first", b"2", b"\x00\xff-delete-probe-third"];

/// Producer timestamp of the first produced fragment of each stream, in epoch milliseconds.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// How long the probe holds the accepted delete's window open for, so every assertion below
/// is taken while the registry still holds the record in `DELETING` however slowly the host
/// runs. The control plane fixed that instant itself
/// ([`control_plane::state::STREAM_DELETION_SPAN`]); moving it further out reads the state a
/// caller arriving inside the window sees, without racing the clock for it.
const HELD_DELETION_WINDOW: Duration = Duration::from_secs(300);

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// Hold the removal the accepted delete scheduled for `name` open, and answer nothing until
/// the registry really does hold the record as marked for deletion: the rule is about what
/// the data plane serves WHILE the control plane still holds the stream, so a window that
/// had already closed would assert nothing about it.
fn hold_the_deletion_window(harness: &Harness, name: &str) {
    let state =
        control_plane::state::service_state(&*harness.engine).expect("the control plane store");
    let mut store = state.lock();
    let stream = store
        .region_mut(REGION)
        .streams
        .get_mut(name)
        .unwrap_or_else(|| panic!("case {name:?}: the marked stream must still be registered"));
    assert_eq!(
        stream.status,
        control_plane::state::STATUS_DELETING,
        "case {name:?}: the accepted delete must have marked the record, got {:?}",
        stream.status
    );
    assert!(
        stream.deletes_at.is_some(),
        "case {name:?}: the accepted delete must have scheduled the removal"
    );
    stream.deletes_at = Some(std::time::Instant::now() + HELD_DELETION_WINDOW);
}

/// Produce one chunk to the stream the given identifier names, through this service's
/// producer entry point, and answer the fragment number it was stored under — `None` when
/// the registry serves no such stream, which is the producer side of
/// `ResourceNotFoundException`.
fn produce_one(
    harness: &Harness,
    stream_name: Option<&str>,
    stream_arn: Option<&str>,
    chunk: &[u8],
) -> Option<String> {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let mut store = state.lock();
    store.put_fragment(
        &*harness.engine,
        REGION,
        stream_name,
        stream_arn,
        chunk.to_vec(),
        at(BASE_MILLIS),
        at(BASE_MILLIS + 100),
    )
}

/// The `Status` the control plane reports for `name`.
async fn reported_status(harness: &Harness, name: &str) -> String {
    let response = harness
        .call("/describeStream", &serde_json::json!({ "StreamName": name }))
        .await;
    assert_eq!(
        status(&response),
        200,
        "case \"describe {name}\": expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    json(&response)
        .get("StreamInfo")
        .and_then(|info| info.get("Status"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: a stream whose delete the control plane accepted serves no media from that moment
/// — every `GetMedia` for it is HTTP 404 `ResourceNotFoundException` with the one sentence
/// this family states for a stream that is not there to serve, whatever media the stream
/// held, whichever identifier form addresses it and whichever selector it is read with,
/// while the control plane still reports the record as `DELETING`.
#[tokio::test]
async fn an_accepted_delete_makes_the_streams_media_inaccessible_at_once() {
    let harness = Harness::new();

    // Rows differ along HOW MUCH media the stream held when its delete was accepted: none
    // at all, one chunk, and a log of several — the media a read inside the window could
    // otherwise still have been served.
    for produced in [0usize, 1, MEDIA.len()] {
        let name = format!("delete-probe-produced-{produced}");
        let arn = harness.create_stream(&name).await;
        let chunks = &MEDIA[..produced];
        let numbers = harness.produce(Some(&name), None, chunks);

        // The positive control: the stream reads before the delete, so every refusal below
        // is the delete's doing and not this suite's addressing.
        let before = harness
            .get_media(
                &serde_json::json!({ "StreamName": name }),
                serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            )
            .await;
        assert_eq!(
            status(&before),
            200,
            "case \"produced {produced} before the delete\": expected HTTP 200, got {} ({})",
            status(&before),
            error_code(&before)
        );
        assert_eq!(
            before.body().is_empty(),
            chunks.is_empty(),
            "case \"produced {produced} before the delete\": expected {} payload, got {} byte(s)",
            if chunks.is_empty() { "an empty" } else { "a non-empty" },
            before.body().len()
        );

        harness.wait_until_active(&name).await;
        let deleted = harness
            .call("/deleteStream", &serde_json::json!({ "StreamARN": arn }))
            .await;
        assert_eq!(
            status(&deleted),
            200,
            "case \"produced {produced} delete\": expected HTTP 200, got {} ({}) {:?}",
            status(&deleted),
            error_code(&deleted),
            json(&deleted)
        );
        hold_the_deletion_window(&harness, &name);

        // The record is still the control plane's to report, in the status the delete wrote:
        // the data went inaccessible while the stream is still registered, which is the
        // difference the delete's own documentation draws.
        let reported = reported_status(&harness, &name).await;
        assert_eq!(
            reported,
            control_plane::state::STATUS_DELETING,
            "case \"produced {produced}\": expected the marked record to be reported DELETING, \
             got {reported:?}"
        );

        // A fragment number the stream really minted, so the FRAGMENT_NUMBER row names a
        // chunk of this very stream rather than a value nothing answers to; a stream nothing
        // was produced to has none, and the first number it would have minted stands in.
        let after_fragment = numbers
            .first()
            .cloned()
            .unwrap_or_else(|| "1".to_string());
        for (form, addressing) in [
            ("StreamName", serde_json::json!({ "StreamName": name })),
            ("StreamARN", serde_json::json!({ "StreamARN": arn })),
        ] {
            for (selector_type, selector) in [
                (
                    "EARLIEST",
                    serde_json::json!({ "StartSelectorType": "EARLIEST" }),
                ),
                ("NOW", serde_json::json!({ "StartSelectorType": "NOW" })),
                (
                    "FRAGMENT_NUMBER",
                    serde_json::json!({
                        "StartSelectorType": "FRAGMENT_NUMBER",
                        "AfterFragmentNumber": after_fragment,
                    }),
                ),
            ] {
                let case = format!("produced {produced} / {form} / {selector_type}");
                let response = harness.get_media(&addressing, selector).await;
                assert_eq!(
                    status(&response),
                    404,
                    "case {case:?}: expected HTTP 404, got {} ({}) {:?}",
                    status(&response),
                    error_code(&response),
                    json(&response)
                );
                assert_eq!(
                    error_code(&response),
                    "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {:?}",
                    error_code(&response)
                );
                let answered = message(&response);
                assert_eq!(
                    answered,
                    control_plane::state::STREAM_NOT_FOUND_MESSAGE,
                    "case {case:?}: expected the one fixed sentence {:?}, got {answered:?}",
                    control_plane::state::STREAM_NOT_FOUND_MESSAGE
                );
            }
        }
    }
}

/// RULE: the same accepted delete closes the stream's PRODUCER side — media written to a
/// stream marked for deletion is taken by nothing, so the data cannot come back inside the
/// window, whichever identifier form the producer addresses it with.
#[tokio::test]
async fn an_accepted_delete_stops_the_stream_taking_media() {
    let harness = Harness::new();
    let name = "delete-probe-producer";
    let arn = harness.create_stream(name).await;

    // The producer side works before the delete, under both identifier forms.
    for (form, stream_name, stream_arn) in [
        ("StreamName", Some(name), None),
        ("StreamARN", None, Some(arn.as_str())),
    ] {
        let stored = produce_one(&harness, stream_name, stream_arn, MEDIA[0]);
        assert!(
            stored.is_some(),
            "case \"{form} before the delete\": a registered stream must take media, \
             got {stored:?}"
        );
    }

    harness.wait_until_active(name).await;
    let deleted = harness
        .call("/deleteStream", &serde_json::json!({ "StreamARN": arn }))
        .await;
    assert_eq!(
        status(&deleted),
        200,
        "case \"delete\": expected HTTP 200, got {} ({}) {:?}",
        status(&deleted),
        error_code(&deleted),
        json(&deleted)
    );
    hold_the_deletion_window(&harness, name);

    // Rows differ along the identifier form and the media written, so nothing about the
    // chunk or the addressing can make the write land.
    for (form, stream_name, stream_arn) in [
        ("StreamName", Some(name), None),
        ("StreamARN", None, Some(arn.as_str())),
    ] {
        for chunk in MEDIA {
            let case = format!("{form} / {} byte(s) after the delete", chunk.len());
            let stored = produce_one(&harness, stream_name, stream_arn, chunk);
            assert!(
                stored.is_none(),
                "case {case:?}: a stream marked for deletion must take no media, got {stored:?}"
            );
        }
    }

    // And nothing a producer tried to write is readable either: the read stays the refusal
    // the accepted delete made it.
    let read = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&read),
        404,
        "case \"read after the refused writes\": expected HTTP 404, got {} ({}) {:?}",
        status(&read),
        error_code(&read),
        json(&read)
    );
}
