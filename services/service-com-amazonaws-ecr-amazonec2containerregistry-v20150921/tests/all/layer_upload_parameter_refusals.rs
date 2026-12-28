// SPDX-License-Identifier: CC0-1.0

//! The two REQUEST-SHAPE requirements of the layer push, end to end over the wire, and what
//! a request that misses them leaves the upload in.
//!
//! The rules under test, each one of ECR's own requirements on what a request may say
//! rather than a fact about the registry's content:
//!
//! * `CompleteLayerUpload` asserts THE digest of the layer it closes — "You can optionally
//!   provide a sha256 digest of the image layer for data validation purposes", one layer per
//!   completion — so however many entries `layerDigests` carries
//!   (`LayerDigestList`, `@length(1..100)`:
//!   `smithy_query(query="operation", operation="CompleteLayerUpload")`), they have to be
//!   ONE digest: a list naming two or more different digests identifies no single layer
//!   digest and is refused, while a list repeating one digest asserts the same thing each
//!   time and is accepted.
//! * `UploadLayerPart` declares the part's position in `partFirstByte` and `partLastByte`
//!   (both `PartSize`, `@range(min: 0)`:
//!   `smithy_query(query="operation", operation="UploadLayerPart")`), and ECR requires the
//!   first to be SMALLER than the last — a first position equal to or past the last is
//!   refused, whatever the blob beside it carries.
//!
//! Both are refused with `InvalidParameterException` worded in the frame ECR states a
//! refused parameter in, and both are decided before the upload is resolved, so neither
//! refusal costs the upload anything: it stays open with the offset the last accepted part
//! left it, and the corrected call that follows — the only way the push can finish —
//! succeeds. Each test therefore ends by finishing the push the refusal interrupted and
//! reading the layer back through `BatchCheckLayerAvailability`.
//!
//! Everything goes through the router with the crate's shared harness (`tests/all/wire.rs`),
//! so each case covers routing, deserialization, the handlers, the persisted state and
//! serialization — the same path a push client takes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{at, call, emulator, layer_digest, ok, refused, REGISTRY_ID};

/// The whole refusal of a `layerDigests` list that is not one digest: the frame ECR states
/// a refused parameter in, the list it publishes for the asserted digests, and the
/// constraint for the class.
const NON_UNIQUE_DIGESTS: &str = "Invalid parameter at 'LayerDigestList' failed to satisfy \
                                  constraint: 'Contains non-unique digests'";

/// The whole refusal of a layer part whose first byte is not before its last: the same
/// frame, naming the two members the position is declared in and the constraint for the
/// class.
const PART_RANGE: &str = "Invalid parameter at 'FirstByte and LastByte' failed to satisfy \
                          constraint: 'FirstByte smaller than LastByte'";

/// `len` layer bytes that depend on `seed`: a deterministic spread over the whole byte
/// range, so two layers of one suite do not carry the same bytes.
fn layer_bytes(seed: usize, len: usize) -> Vec<u8> {
    (0..len)
        .map(|index| u8::try_from((index * 37 + seed * 11 + 3) % 256).unwrap_or_default())
        .collect()
}

/// A `layerPartBlob` member: a blob travels base64-encoded on the awsJson1_1 wire, with the
/// codec the wire serializer itself uses.
fn blob(bytes: &[u8]) -> Value {
    Value::String(aws_smithy_types::base64::encode(bytes))
}

/// The content digest of bytes no upload of this suite ever sends, labelled by `label` so
/// every such digest differs from every other.
fn other_digest(label: &str) -> String {
    layer_digest(format!("bytes uploaded nowhere: {label}").as_bytes())
}

/// Create `repository` and open an upload against it, answering the upload id the registry
/// issued.
async fn given_upload(router: &MultiServiceRouter, case: &str, repository: &str) -> String {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let opened = ok(
        router,
        case,
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: InitiateLayerUpload must hand back an uploadId"))
        .to_string()
}

/// Send `content` into `upload_id` as one whole part. The content of every case is at least
/// two bytes, which is the smallest part ECR admits.
async fn upload_whole_part(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    upload_id: &str,
    content: &[u8],
) {
    let last = i64::try_from(content.len()).expect("a test layer fits in an i64") - 1;
    ok(
        router,
        case,
        "UploadLayerPart",
        &json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": last,
            "layerPartBlob": blob(content),
        }),
    )
    .await;
}

/// A `CompleteLayerUpload` request asserting `digests`.
fn completion(repository: &str, upload_id: &str, digests: &[String]) -> Value {
    json!({
        "repositoryName": repository,
        "uploadId": upload_id,
        "layerDigests": digests,
    })
}

/// What `repository` reports for `digest`.
async fn availability(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    digest: &str,
) -> Value {
    ok(
        router,
        case,
        "BatchCheckLayerAvailability",
        &json!({"repositoryName": repository, "layerDigests": [digest]}),
    )
    .await
}

/// Finish the push the refusal under test interrupted: the completion asserting the digest
/// the registry computed succeeds, echoes the registry, the repository, the upload it
/// closed and the digest it registered, and the layer is then reported available with the
/// byte count the registry received.
async fn assert_the_push_still_finishes(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    upload_id: &str,
    content: &[u8],
) {
    let digest = layer_digest(content);
    let size = i64::try_from(content.len()).expect("a test layer fits in an i64");
    let completed = ok(
        router,
        case,
        "CompleteLayerUpload",
        &completion(repository, upload_id, std::slice::from_ref(&digest)),
    )
    .await;
    assert_eq!(
        completed,
        json!({
            "registryId": REGISTRY_ID,
            "repositoryName": repository,
            "uploadId": upload_id,
            "layerDigest": digest,
        }),
        "case {case:?}: the refused call cost the upload nothing, so the correct call \
         closes it and reports the layer it registered, got {completed:?}"
    );
    let held = availability(router, case, repository, &digest).await;
    assert_eq!(
        held["layers"],
        json!([{
            "layerDigest": digest,
            "layerAvailability": "AVAILABLE",
            "layerSize": size,
        }]),
        "case {case:?}: the committed layer is available with its {size} bytes, got {held:?}"
    );
}

/// A completion whose asserted digests are not one digest is refused as that invalid
/// parameter, registers nothing, and leaves the upload open — so the corrected completion
/// afterwards closes it.
///
/// The rows differ along what the rule generalises over: how many digests the list carries
/// up to the model's maximum of 100, whether the layer's own digest is among them and where
/// it sits, how many of the entries repeat, and how far apart two different digests are —
/// what decides the refusal is only that the entries are not one digest.
#[tokio::test]
async fn a_completion_asserting_more_than_one_digest_is_refused() {
    // (case, how to build the asserted list from the layer's own digest)
    type Row = (&'static str, fn(&str) -> Vec<String>);
    let rows: Vec<Row> = vec![
        ("the layer's digest and one other", |digest| {
            vec![digest.to_string(), other_digest("the second entry")]
        }),
        ("one other digest and the layer's", |digest| {
            vec![other_digest("the first entry"), digest.to_string()]
        }),
        ("two digests, neither of them the layer's", |_| {
            vec![other_digest("absent a"), other_digest("absent b")]
        }),
        (
            "the layer's digest repeated, one other digest beside it",
            |digest| {
                vec![
                    digest.to_string(),
                    digest.to_string(),
                    other_digest("the odd one out"),
                ]
            },
        ),
        (
            "the model's maximum of 100, the layer's digest and one other",
            |digest| {
                let mut digests: Vec<String> = vec![digest.to_string(); 99];
                digests.push(other_digest("the hundredth entry"));
                digests
            },
        ),
        (
            "the model's maximum of 100, every entry a digest of its own",
            |digest| {
                let mut digests: Vec<String> = vec![digest.to_string()];
                digests.extend((1..100).map(|slot| other_digest(&format!("slot {slot}"))));
                digests
            },
        ),
    ];

    let router = emulator();
    for (index, (case, build)) in rows.into_iter().enumerate() {
        let repository = format!("not-one-digest-{index}");
        let content = layer_bytes(index, 17 + index * 5);
        let digest = layer_digest(&content);
        let upload_id = given_upload(&router, case, &repository).await;
        upload_whole_part(&router, case, &repository, &upload_id, &content).await;

        let digests = build(&digest);
        assert!(
            (1..=100).contains(&digests.len()),
            "case {case:?}: the asserted list stays inside the model's bounds, got {}",
            digests.len()
        );
        let body = refused(
            &router,
            case,
            "CompleteLayerUpload",
            &completion(&repository, &upload_id, &digests),
            "InvalidParameterException",
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(NON_UNIQUE_DIGESTS),
            "case {case:?}: expected {NON_UNIQUE_DIGESTS:?}, got {body:?}"
        );

        // Nothing was committed: the layer the refused completion named is not in the
        // repository.
        let held = availability(&router, case, &repository, &digest).await;
        assert_eq!(
            at(&held, "/layers/0/layerAvailability"),
            json!("UNAVAILABLE"),
            "case {case:?}: a refused completion registers no layer, got {held:?}"
        );
        assert_eq!(
            at(&held, "/layers/0/layerSize"),
            Value::Null,
            "case {case:?}: a layer the repository does not hold has no size, got {held:?}"
        );

        // And the upload is still open, so the push finishes.
        assert_the_push_still_finishes(&router, case, &repository, &upload_id, &content).await;
    }
}

/// Two entries that only LOOK like one digest are two digests: a digest is a content
/// address compared as it is spelled, so the near coincidences a broken client's list can
/// hold are refused like any other pair of different digests.
///
/// The rows span those coincidences: the same hex under two algorithm labels, the same hex
/// in two cases, two digests differing in one character, and a digest that is a prefix of
/// another.
#[tokio::test]
async fn two_entries_that_only_look_alike_are_two_digests() {
    // (case, the entries to assert beside the layer's own digest, built from its hex)
    type Row = (&'static str, fn(&str) -> Vec<String>);
    let rows: Vec<Row> = vec![
        ("the same hex under two algorithm labels", |hex| {
            vec![format!("sha512:{hex}")]
        }),
        ("the same hex in two cases", |hex| {
            vec![format!("sha256:{}", hex.to_uppercase())]
        }),
        ("two digests differing in one character", |hex| {
            vec![format!(
                "sha256:{}{}",
                &hex[..hex.len() - 1],
                if hex.ends_with('0') { '1' } else { '0' }
            )]
        }),
        ("a digest that is a prefix of another", |hex| {
            vec![format!("sha256:{}", &hex[..32])]
        }),
    ];

    let router = emulator();
    for (index, (case, build)) in rows.into_iter().enumerate() {
        let repository = format!("lookalike-digests-{index}");
        let content = layer_bytes(index + 40, 23 + index * 7);
        let digest = layer_digest(&content);
        let hex = digest
            .split_once(':')
            .map(|(_, hex)| hex.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: the digest is 'sha256:<hex>', got {digest}"));
        let upload_id = given_upload(&router, case, &repository).await;
        upload_whole_part(&router, case, &repository, &upload_id, &content).await;

        let mut digests = vec![digest.clone()];
        digests.extend(build(&hex));
        let body = refused(
            &router,
            case,
            "CompleteLayerUpload",
            &completion(&repository, &upload_id, &digests),
            "InvalidParameterException",
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(NON_UNIQUE_DIGESTS),
            "case {case:?}: expected {NON_UNIQUE_DIGESTS:?}, got {body:?}"
        );

        // The same assertion written once, or written over and over, is one digest.
        assert_the_push_still_finishes(&router, case, &repository, &upload_id, &content).await;
    }
}

/// The admitted side of the same rule: a list that names ONE digest, however many times it
/// writes it, is the assertion that digest makes — so the completion succeeds when it is
/// the digest the registry computed, and is refused as a digest MISMATCH when it is not.
///
/// The rows differ along how many times the one digest is repeated, from the model's
/// minimum of one entry to its maximum of 100.
#[tokio::test]
async fn a_list_repeating_one_digest_asserts_that_digest() {
    // (case, how many times the list writes the one digest)
    let rows: [(&str, usize); 5] = [
        ("the digest once, the model's minimum", 1),
        ("the digest twice", 2),
        ("the digest three times", 3),
        ("the digest ten times", 10),
        ("the digest 100 times, the model's maximum", 100),
    ];

    let router = emulator();
    for (index, (case, copies)) in rows.into_iter().enumerate() {
        let repository = format!("one-digest-repeated-{index}");
        let content = layer_bytes(index + 11, 29 + index * 3);
        let digest = layer_digest(&content);
        let size = i64::try_from(content.len()).expect("a test layer fits in an i64");
        let upload_id = given_upload(&router, case, &repository).await;
        upload_whole_part(&router, case, &repository, &upload_id, &content).await;

        // A digest the registry did not calculate, repeated the same number of times, is
        // still that one assertion — and it is wrong, which is the mismatch refusal and
        // not a refusal of the list's shape.
        let wrong = vec![other_digest(&format!("the wrong digest of case {index}")); copies];
        let body = refused(
            &router,
            case,
            "CompleteLayerUpload",
            &completion(&repository, &upload_id, &wrong),
            "InvalidLayerException",
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some("None of the provided layer digests match the calculated layer digest"),
            "case {case:?}: a list of one wrong digest is answered as the mismatch it is, \
             got {body:?}"
        );

        let completed = ok(
            &router,
            case,
            "CompleteLayerUpload",
            &completion(&repository, &upload_id, &vec![digest.clone(); copies]),
        )
        .await;
        assert_eq!(
            completed,
            json!({
                "registryId": REGISTRY_ID,
                "repositoryName": repository,
                "uploadId": upload_id,
                "layerDigest": digest,
            }),
            "case {case:?}: the digest written {copies} times is the one assertion the \
             completion closes on, got {completed:?}"
        );
        let held = availability(&router, case, &repository, &digest).await;
        assert_eq!(
            held["layers"],
            json!([{
                "layerDigest": digest,
                "layerAvailability": "AVAILABLE",
                "layerSize": size,
            }]),
            "case {case:?}: the committed layer is available with its {size} bytes, got \
             {held:?}"
        );
    }
}

/// A layer part whose first byte is not smaller than its last is refused as that invalid
/// parameter, records no byte, and leaves the upload's offset where the last accepted part
/// left it — so the well-formed part that follows is accepted and the push finishes.
///
/// The rows differ along what the rule generalises over: whether the two positions are
/// equal or inverted, by how much they are inverted (one byte, many, a whole layer's
/// worth), where in the layer they sit, and how many bytes the blob beside them carries —
/// none of which makes such a request describe a part.
#[tokio::test]
async fn a_layer_part_whose_first_byte_is_not_before_its_last_is_refused() {
    // (case, partFirstByte, partLastByte, how many bytes the blob carries)
    let rows: Vec<(&str, i64, i64, usize)> = vec![
        ("the two positions equal at the start of the layer", 0, 0, 1),
        ("the two positions equal further into the layer", 9, 9, 1),
        ("the two positions equal, carrying many bytes", 4, 4, 64),
        ("inverted by one byte at the start of the layer", 1, 0, 2),
        ("inverted by one byte further into the layer", 5, 4, 1),
        ("inverted by one byte, carrying nothing", 3, 2, 0),
        ("inverted by many bytes", 1_000, 0, 1_001),
        ("the first byte far past the last", 1_048_576, 10, 4),
    ];

    let router = emulator();
    let repository = "refused-part-positions";
    let content = layer_bytes(5, 2);
    let case = "an upload whose parts are refused";
    let upload_id = given_upload(&router, case, repository).await;

    for (case, first, last, size) in rows {
        let body = refused(
            &router,
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": first,
                "partLastByte": last,
                "layerPartBlob": blob(&layer_bytes(9, size)),
            }),
            "InvalidParameterException",
        )
        .await;
        assert_eq!(
            body["message"].as_str(),
            Some(PART_RANGE),
            "case {case:?}: expected {PART_RANGE:?}, got {body:?}"
        );
        assert_eq!(
            at(&body, "/lastByteReceived"),
            Value::Null,
            "case {case:?}: a refused part reports no byte received, got {body:?}"
        );
    }

    // The offset is untouched by every refusal above: the part that starts at byte 0 is
    // the one the upload is still waiting for, and the push finishes from there.
    let last = i64::try_from(content.len()).expect("the test layer fits in an i64") - 1;
    let accepted = ok(
        &router,
        case,
        "UploadLayerPart",
        &json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": last,
            "layerPartBlob": blob(&content),
        }),
    )
    .await;
    assert_eq!(
        at(&accepted, "/lastByteReceived"),
        json!(last),
        "case {case:?}: the well-formed part is accepted and reports its last byte, got \
         {accepted:?}"
    );
    assert_the_push_still_finishes(&router, case, repository, &upload_id, &content).await;
}

/// The admitted side of the same rule, at its boundary: the smallest part ECR admits spans
/// two bytes — one position smaller than the other — and every larger part is admitted too.
///
/// The rows are the part sizes a client sends, one part per row and one upload per part, so
/// each size is the only — and therefore the LAST — part of its own upload: the two-byte part
/// at the boundary, one byte past it, and parts of tens and thousands of bytes. Only the last
/// part of an upload may be smaller than the part-size floor ECR holds the others to, which
/// is what the push that follows each part then shows.
#[tokio::test]
async fn a_part_whose_first_byte_is_before_its_last_is_accepted() {
    let sizes: [usize; 5] = [2, 3, 2, 64, 1_024];

    let router = emulator();
    let case = "parts whose first byte is before their last";

    for (index, size) in sizes.into_iter().enumerate() {
        let repository = format!("accepted-part-positions-{index}");
        let upload_id = given_upload(&router, case, &repository).await;
        let content = layer_bytes(index + 70, size);
        let last = i64::try_from(size).expect("a test part fits in an i64") - 1;
        let answer = ok(
            &router,
            case,
            "UploadLayerPart",
            &json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": 0,
                "partLastByte": last,
                "layerPartBlob": blob(&content),
            }),
        )
        .await;
        assert_eq!(
            at(&answer, "/lastByteReceived"),
            json!(last),
            "case {case:?}: the part of {size} bytes at byte 0 is accepted and reports byte \
             {last}, got {answer:?}"
        );

        assert_the_push_still_finishes(&router, case, &repository, &upload_id, &content).await;
    }
}

/// Neither refusal is a refusal of the UPLOAD: a request this layer refuses is answered
/// before the upload is resolved, so one addressing an upload id this registry never issued
/// is still answered as the invalid parameter it carries.
///
/// The rows are the two request shapes, each sent against an upload id of the right form
/// that no `InitiateLayerUpload` of this suite handed out.
#[tokio::test]
async fn the_parameter_refusal_is_decided_before_the_upload_is_resolved() {
    let router = emulator();
    let repository = "parameter-before-upload";
    let known = given_upload(&router, "setup", repository).await;
    // A well-formed `UploadId` (8-4-4-4-12 hex) this registry never handed out.
    let never_issued = "00000000-0000-0000-0000-000000000000";
    assert_ne!(
        known, never_issued,
        "the probe upload id must not be the one the registry issued"
    );

    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a completion asserting two digests against an unknown upload",
            "CompleteLayerUpload",
            completion(
                repository,
                never_issued,
                &[other_digest("the first"), other_digest("the second")],
            ),
            NON_UNIQUE_DIGESTS,
        ),
        (
            "a part whose first byte is past its last against an unknown upload",
            "UploadLayerPart",
            json!({
                "repositoryName": repository,
                "uploadId": never_issued,
                "partFirstByte": 4,
                "partLastByte": 1,
                "layerPartBlob": blob(&layer_bytes(1, 4)),
            }),
            PART_RANGE,
        ),
    ];

    for (case, operation, request, expected) in rows {
        let answer = call(&router, operation, &request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "InvalidParameterException",
            "case {case:?}: the request's own shape is refused before the upload is looked \
             up, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.body
        );
    }
}
