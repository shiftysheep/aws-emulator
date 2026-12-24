// SPDX-License-Identifier: CC0-1.0

//! The governance-BYPASS flag a delete states, probed across the values a client may state it
//! with, and against the bucket it is asked of.
//!
//! `x-amz-bypass-governance-retention` "indicates whether S3 Object Lock should bypass
//! Governance-mode restrictions" (`DeleteObjectRequest$BypassGovernanceRetention`), a boolean
//! header, so the rules under test are the two that field is read by:
//!
//! * the two states are read whatever case the value spells them in, and a value naming
//!   NEITHER state states nothing the field can be read as — refused for the ARGUMENT, HTTP
//!   400 `InvalidArgument` naming the header, the refusal every boolean header of this service
//!   answers such a value with ([`super::request_header_value_readings`] pins the rule itself);
//! * a bypass asks for governance-mode retention — which only a bucket with Object Lock
//!   enabled can hold — to be lifted, so ASKING for one of a bucket without Object Lock is
//!   refused with that condition's own sentence and the header named, while a value asking
//!   for no bypass at all leaves the delete to be served.
//!
//! The rows differ along the state the value names, the case it names it in, the values that
//! name neither state — including the header sent with no value at all — and whether the
//! bucket the delete addresses has Object Lock.

use service_com_amazonaws_s3_amazons3::state::{
    BYPASS_GOVERNANCE_RETENTION_HEADER, BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE,
    INVALID_ARGUMENT_CODE,
};

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_legal_hold::lock_enabled_bucket;

/// What a delete of this suite removes.
const PAYLOAD: &[u8] = b"a-version-a-delete-addresses";

/// How the flag's value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// It asks for the bypass, which a bucket with no Object Lock has nothing to lift.
    AsksForTheBypass,
    /// It asks for none, so the delete is carried out.
    AsksForNone,
    /// It states neither, so the header carries no value the field can be read as.
    StatesNeither,
}

#[tokio::test]
async fn the_governance_bypass_flag_of_a_delete_is_read_as_a_boolean_and_needs_object_lock() {
    let router = router();
    let plain = "bypass-flag-plain";
    bucket(&router, plain).await;

    // (case, the value the flag carries, how that value is read)
    let rows: [(&str, &str, Read); 7] = [
        (
            "the model's own spelling of the asked-for state",
            "true",
            Read::AsksForTheBypass,
        ),
        (
            "that state in upper case",
            "TRUE",
            Read::AsksForTheBypass,
        ),
        (
            "that state in mixed case",
            "True",
            Read::AsksForTheBypass,
        ),
        ("the state that asks for none", "false", Read::AsksForNone),
        (
            "that state in upper case",
            "FALSE",
            Read::AsksForNone,
        ),
        ("a value that states neither", "yes", Read::StatesNeither),
        (
            "a header sent with no value at all",
            "",
            Read::StatesNeither,
        ),
    ];

    for (index, (case, value, read)) in rows.into_iter().enumerate() {
        let key = format!("bypassed-{index}.bin");
        let written = put_object(&router, plain, &key, PAYLOAD, &[]).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the object the delete addresses must be written first, got {} with \
             body {:?}",
            written.status,
            text(&written)
        );
        let answered = send(
            &router,
            "DELETE",
            &format!("/{plain}/{key}"),
            &[(BYPASS_GOVERNANCE_RETENTION_HEADER, value)],
            "",
        )
        .await;
        let expected = match read {
            Read::AsksForNone => 204,
            _ => 400,
        };
        assert_eq!(
            answered.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        if read == Read::AsksForNone {
            continue;
        }
        assert_eq!(
            answered.error_code(),
            INVALID_ARGUMENT_CODE,
            "case {case:?}: expected the code {INVALID_ARGUMENT_CODE:?}, got {:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.element("ArgumentName").as_deref(),
            Some(BYPASS_GOVERNANCE_RETENTION_HEADER),
            "case {case:?}: the refusal must name the header it is about, got {:?}",
            answered.element("ArgumentName")
        );
        // WHICH refusal: a value the field cannot be read as is about the value, while a
        // bypass that IS asked for is about the bucket having no governance retention to
        // lift — the one sentence that condition publishes.
        let about_the_bucket = answered.error_message()
            == BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE;
        assert_eq!(
            about_the_bucket,
            read == Read::AsksForTheBypass,
            "case {case:?}: expected the refusal to be about {}, got the sentence {:?}",
            if read == Read::AsksForTheBypass {
                "the bucket having no Object Lock"
            } else {
                "the value the header carries"
            },
            answered.error_message()
        );
    }

    // The same flag asked of a bucket that HAS Object Lock is not refused at all: what the
    // refusal above is about is the bucket, not the header.
    let locked = "bypass-flag-locked";
    lock_enabled_bucket(&router, locked).await;
    let written = put_object(&router, locked, "bypassed.bin", PAYLOAD, &[]).await;
    assert_eq!(
        written.status, 200,
        "the object the delete addresses must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let served = send(
        &router,
        "DELETE",
        &format!("/{locked}/bypassed.bin"),
        &[(BYPASS_GOVERNANCE_RETENTION_HEADER, "true")],
        "",
    )
    .await;
    assert_eq!(
        served.status, 204,
        "a bypass asked of an Object Lock enabled bucket must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
}
