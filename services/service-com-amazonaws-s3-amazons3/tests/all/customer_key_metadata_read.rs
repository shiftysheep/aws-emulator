// SPDX-License-Identifier: CC0-1.0

//! What a METADATA read answers for an object stored under a CUSTOMER-PROVIDED key.
//!
//! The rule under test: the plaintext of an object stored under a customer-provided key comes of
//! that key — "you must use the following headers … `x-amz-server-side-encryption-customer-key`"
//! (`HeadObjectRequest$SSECustomerKey`) — and a `HEAD` response carries NO BODY, so a refusal of
//! one can state neither a `<Code>` nor a `<Message>`: the status is the whole of what it says.
//! A metadata read presenting NO key is answered the status the comparison against the version
//! earns — the same one the GET of that address carries — when it asks for the WHOLE object,
//! since there IS a version there to be told about, and as a read of something that is not there
//! when it asks for one PART of it, there being no part to describe without the key. A read
//! presenting a key that is not the object's own is described either way, as the authorization
//! refusal (403).
//!
//! The GET of the same address is another matter: it has a document to word, so it carries S3's
//! own `InvalidRequest` for a read presenting no key — that half of the rule is pinned by
//! [`super::object_customer_key_encryption`].
//!
//! Why it matters: a HEAD whose status does not match S3's breaks every SDK waiter and every
//! "does this object exist" probe over an SSE-C bucket — while the whole-object refusal is what a
//! reader that cannot open the object (the malware scan of one, in another service of this
//! emulator) reads to report the object skipped rather than absent.

use super::bucket_lifecycle::{router, send_bytes};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_conditional_reads::head_object;
use super::object_customer_key_encryption::{
    borrowed, bucket_permitting_customer_keys, customer_key, key_digest, presenting,
    KEY_MD5_HEADER,
};

/// The header the algorithm one customer-provided key names travels in.
const ALGORITHM_HEADER: &str = "x-amz-server-side-encryption-customer-algorithm";

/// The one algorithm `SSECustomerAlgorithm` publishes.
const ALGORITHM: &str = "AES256";

/// The bytes every object here holds.
const PAYLOAD: &[u8] = b"customer-key payload";

/// One row of the table: the case, the headers the read presents, the status the HEAD answers
/// for the whole object, the status it answers for one part, whether its whole-object refusal
/// states a code, and whether its part-scoped one does.
type Row = (
    &'static str,
    Vec<(&'static str, String)>,
    u16,
    u16,
    bool,
    bool,
);

/// RULE: a metadata read of an object stored under a customer-provided key answers 403 when it
/// presents another key, 200 (or 206, part-scoped) when it presents the object's own, and — when
/// it presents NO key — the status the comparison earns for the whole object and the 404 of a
/// read of something that is not there for one part of it.
///
/// The rows differ along WHICH key the read presents and along whether the read is scoped to
/// the whole object or to one of its parts, which is the other way a read of such an object can
/// be addressed ("effectively performs a ranged HEAD request for the part specified",
/// `HeadObjectRequest$PartNumber`).
#[tokio::test]
async fn a_metadata_read_of_a_customer_key_object_answers_by_the_key_it_presents() {
    let router = router();
    let name = "ssec-metadata-read";
    bucket_permitting_customer_keys(&router, name).await;

    let key = customer_key(3);
    let digest = key_digest(&key);
    let own = presenting(&key);
    let another = presenting(&customer_key(103));

    let written = put_object(&router, name, "sealed.bin", PAYLOAD, &borrowed(&own)).await;
    assert_eq!(
        written.status,
        200,
        "the sealed write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );

    // (case, the headers the read presents, the status the HEAD answers for the whole object,
    // the status it answers for one part — a part-scoped read that IS served answers the
    // partial-content status, "effectively performs a ranged HEAD request" — and whether each
    // of the two refusals states a code at all)
    let rows: [Row; 3] = [
        (
            "presenting the object's own key",
            own.clone(),
            200,
            206,
            false,
            false,
        ),
        ("presenting another key", another, 403, 403, true, true),
        (
            "presenting no key at all",
            Vec::new(),
            400,
            404,
            true,
            false,
        ),
    ];

    for (case, headers, whole, part, whole_states_a_code, part_states_a_code) in rows {
        let headers = borrowed(&headers);
        // Both ways a metadata read addresses such an object: the whole object, and the one
        // part a single write stored it as.
        for (scope, query, status, states_a_code) in [
            ("the whole object", "", whole, whole_states_a_code),
            ("part 1", "?partNumber=1", part, part_states_a_code),
        ] {
            let headed = head_object(&router, name, "sealed.bin", query, &headers).await;
            assert_eq!(
                headed.status, status,
                "case {case:?} ({scope}): expected HTTP {status}, got {}",
                headed.status
            );
            // The key-less read of a PART states NO code at all: there is no error
            // document, so the status is the whole of the answer.
            assert_eq!(
                !headed.error_code().is_empty(),
                states_a_code,
                "case {case:?} ({scope}): expected states_a_code={states_a_code}, got {:?}",
                headed.error_code()
            );
        }
    }

    // The 404 is the STATUS alone and says nothing about WHY: the GET of that same address,
    // which has a document to word, states S3's own code and sentence for a read presenting no
    // key — which is what a reader that cannot open the object reads to report it SKIPPED
    // rather than absent (the malware scan of such an object, in another service of this
    // emulator, drives that consumer:
    // `core/router/tests/all/guardduty_malware_protection_plan_wiring.rs`).
    let keyless = get_object(&router, name, "sealed.bin", "", &[]).await;
    assert_eq!(
        (keyless.status, keyless.error_code().as_str()),
        (400, "InvalidRequest"),
        "case \"the GET of the same address\": expected 400 InvalidRequest, got {} {:?} with \
         body {:?}",
        keyless.status,
        keyless.error_code(),
        text(&keyless)
    );

    // A key the bucket holds nothing at is the 404 of a read of something that is not there, so
    // what tells it from an object a read cannot describe is the status: the object IS there,
    // and a read that presents its key is served and reports the key it was sealed under.
    let absent = send_bytes(
        &router,
        "HEAD",
        &format!("/{name}/never-written.bin"),
        &[],
        b"",
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "case \"a key the bucket holds nothing at\": expected HTTP 404, got {}",
        absent.status
    );
    let served = head_object(&router, name, "sealed.bin", "", &borrowed(&own)).await;
    assert_eq!(
        (
            served.status,
            served.header(ALGORITHM_HEADER).as_deref(),
            served.header(KEY_MD5_HEADER).as_deref()
        ),
        (200, Some(ALGORITHM), Some(digest.as_str())),
        "case \"presenting the object's own key\": the read must report the key it was sealed \
         under, got {} {:?} {:?}",
        served.status,
        served.header(ALGORITHM_HEADER),
        served.header(KEY_MD5_HEADER)
    );
}
