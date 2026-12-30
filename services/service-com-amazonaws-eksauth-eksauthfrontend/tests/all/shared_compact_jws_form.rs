// SPDX-License-Identifier: CC0-1.0

//! Reading a presented service account token as a compact JWS is the WORKSPACE's one
//! reading of that form, not this service's own: `service_common::jwt` owns how large a
//! value is read at all, the split into the three `.`-separated segments, and the header
//! segment decoded as the JOSE header it has to be, and this service's parse starts from
//! those.
//!
//! Two things are pinned here, both over tables rather than over one value:
//!
//! * the two readings cannot disagree about what a compact JWS IS. Every row states what
//!   each reading must answer — the shared form read
//!   (`service_common::jwt::read_unsecured`, the reading every other service handed a token
//!   makes) and this service's `parse_service_account_token`, driven through
//!   `AssumeRoleForPodIdentity` over the real request path for the rows a client can send —
//!   so a value that is a token to one of them is a token to the other, apart from the two
//!   documented places where this service applies MORE than the shared form: the layers
//!   about what a cluster signs with and publishes, and its requirement that all three
//!   segments carry something. The one place it applies LESS is the claim set, which it
//!   never decodes;
//! * the SIZE bound is checked in one place: this service states how large the values it
//!   reads are (`MAX_TOKEN_BYTES`) and the shared split applies it, so a value at it is read
//!   and a value one byte past it is not — by this service's parse and by the shared split
//!   under the same limit alike, while the shared reading's own size is what it applies when
//!   no size is named.
//!
//! The rows differ along what the form rule generalises over: the number of segments,
//! which segment is empty, the encoding and JSON type of the header segment, the JSON type
//! and value of each required JOSE parameter, the form of the claim set, and the size of
//! the whole value at and past the bound.

use service_common::jwt;
use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    encode_jwt_segment, parse_service_account_token, TokenMalformation, MAX_TOKEN_BYTES,
    TOKEN_SIGNING_ALGORITHM,
};

use crate::assume_role_for_pod_identity::{Harness, SEEDS};

/// The seeded cluster the wire rows address. Which cluster it is cannot change any answer
/// here: the form of a value is read before any state is.
const CLUSTER: &str = SEEDS[0].cluster;

/// The message every value that is not a readable compact JWS is answered with.
const UNPARSEABLE: &str = "Failed to parse the token included in the request.";

/// The message a readable header naming a key no cluster publishes is answered with — the
/// control that says the layers PAST the shared form read still discriminate.
const UNRESOLVABLE_KID: &str = "The token included in the request has invalid header - kid.";

/// A key id in the form a Kubernetes API server derives for every key it signs with: the
/// unpadded base64url of a 32-byte digest, 43 characters. No seeded cluster publishes it.
fn key_id(seed: u8) -> String {
    encode_jwt_segment([seed; 32])
}

/// A claim set of the shape a projected service account token carries.
fn claim_set() -> String {
    encode_jwt_segment(r#"{"sub":"system:serviceaccount:default:my-sa","aud":["pods"]}"#)
}

/// A signature segment of signature length.
fn signature() -> String {
    encode_jwt_segment([3_u8; 32])
}

/// A token whose three segments are exactly `header`, `claims` and `signature`.
fn token_of(header: &str, claims: &str, signature: &str) -> String {
    format!("{header}.{claims}.{signature}")
}

/// A token carrying `header` as its JOSE header, with a claim set and a signature that are
/// both well formed, so the only thing either reading can refuse is the header.
fn token_with_header(header: serde_json::Value) -> String {
    token_of(
        &encode_jwt_segment(header.to_string()),
        &claim_set(),
        &signature(),
    )
}

/// What each of the two readings must answer for a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// Both read the value: it is a compact JWS to the shared form read and this service
    /// reports the header it named.
    BothRead,
    /// Both refuse it on the FORM: it is not a compact JWS at all.
    BothRefuse,
    /// The shared form read accepts the value and this service refuses it on a layer of its
    /// OWN — which algorithm a cluster's API server signs with, which key it names, and that
    /// every segment carries something.
    OnlyThisServiceRefuses,
    /// This service reads the value and the shared FULL read refuses it on the claim-set
    /// decode this service does not adopt: it never reads a claim.
    OnlyTheClaimSetRefuses,
}

/// One row: a value, what each reading must answer for it, and the message the operation
/// answers it with where the modelled `JwtToken` pattern lets it reach the handler (three
/// non-empty base64url segments).
struct Row {
    case: &'static str,
    token: String,
    verdict: Verdict,
    /// The message the operation answers with, or `""` for a value the modelled pattern
    /// never lets through.
    message: &'static str,
}

/// A row, stated in the order it reads.
fn row(case: &'static str, token: String, verdict: Verdict, message: &'static str) -> Row {
    Row {
        case,
        token,
        verdict,
        message,
    }
}

/// Every row: the value, and what each reading must answer for it.
fn rows() -> Vec<Row> {
    let header = serde_json::json!({
        "alg": TOKEN_SIGNING_ALGORITHM,
        "kid": key_id(21),
        "typ": "JWT",
    });
    let header_segment = encode_jwt_segment(header.to_string());
    vec![
        row(
            "three segments whose header is a JOSE header",
            token_with_header(header.clone()),
            Verdict::BothRead,
            UNRESOLVABLE_KID,
        ),
        row("one segment", header_segment.clone(), Verdict::BothRefuse, ""),
        row(
            "two segments",
            format!("{header_segment}.{}", claim_set()),
            Verdict::BothRefuse,
            "",
        ),
        row(
            "four segments",
            format!(
                "{header_segment}.{}.{}.{}",
                claim_set(),
                signature(),
                signature()
            ),
            Verdict::BothRefuse,
            "",
        ),
        row(
            "an empty header segment",
            token_of("", &claim_set(), &signature()),
            Verdict::BothRefuse,
            "",
        ),
        row(
            "an empty claim-set segment",
            token_of(&header_segment, "", &signature()),
            Verdict::BothRefuse,
            "",
        ),
        row(
            // The shared form read calls an empty signature the unsecured form and leaves
            // judging it to its caller; this service requires the segment to carry
            // something, so it is refused here as a value that is not three segments.
            "an empty signature segment",
            token_of(&header_segment, &claim_set(), ""),
            Verdict::OnlyThisServiceRefuses,
            "",
        ),
        row(
            "a header segment that is not base64url",
            token_of("A", &claim_set(), &signature()),
            Verdict::BothRefuse,
            UNPARSEABLE,
        ),
        row(
            "a header segment that is not JSON",
            token_of(
                &encode_jwt_segment("not json at all"),
                &claim_set(),
                &signature(),
            ),
            Verdict::BothRefuse,
            UNPARSEABLE,
        ),
        row(
            "a header segment that is a JSON array",
            token_of(
                &encode_jwt_segment(r#"["alg","kid"]"#),
                &claim_set(),
                &signature(),
            ),
            Verdict::BothRefuse,
            UNPARSEABLE,
        ),
        row(
            "a header object carrying no alg",
            token_with_header(serde_json::json!({ "kid": key_id(21), "typ": "JWT" })),
            Verdict::BothRefuse,
            UNPARSEABLE,
        ),
        row(
            "a header object whose alg is not a string",
            token_with_header(serde_json::json!({ "alg": 256, "kid": key_id(21) })),
            Verdict::BothRefuse,
            UNPARSEABLE,
        ),
        row(
            // Blank names no algorithm to either reading; this service says WHICH header
            // the caller must fill in, which is its own wording of the same refusal.
            "a header object whose alg is blank",
            token_with_header(serde_json::json!({ "alg": "  ", "kid": key_id(21) })),
            Verdict::BothRefuse,
            "The token included in the request has missing header - alg.",
        ),
        row(
            // A readable JOSE header naming an algorithm no cluster signs with: the shared
            // form read has nothing against it, and this service does.
            "a header naming another signature algorithm",
            token_with_header(serde_json::json!({ "alg": "HS256", "kid": key_id(21) })),
            Verdict::OnlyThisServiceRefuses,
            "The token included in the request has invalid header - alg.",
        ),
        row(
            "a header naming no key at all",
            token_with_header(serde_json::json!({ "alg": TOKEN_SIGNING_ALGORITHM })),
            Verdict::OnlyThisServiceRefuses,
            "The token included in the request has missing header - kid.",
        ),
        row(
            "a header whose kid is not a key id",
            token_with_header(serde_json::json!({
                "alg": TOKEN_SIGNING_ALGORITHM,
                "kid": "my-signing-key",
            })),
            Verdict::OnlyThisServiceRefuses,
            UNRESOLVABLE_KID,
        ),
        row(
            "a claim set that is not a JSON object",
            token_of(&header_segment, &encode_jwt_segment("42"), &signature()),
            Verdict::OnlyTheClaimSetRefuses,
            UNRESOLVABLE_KID,
        ),
        row(
            "a claim set that is not base64url",
            token_of(&header_segment, "A", &signature()),
            Verdict::OnlyTheClaimSetRefuses,
            UNRESOLVABLE_KID,
        ),
    ]
}

/// THE RULE: one form, two readings, no disagreement about what a compact JWS is.
#[test]
fn the_two_readings_agree_about_what_a_compact_jws_is() {
    for Row {
        case,
        token,
        verdict,
        ..
    } in rows()
    {
        let parsed = parse_service_account_token(&token);
        let shared = jwt::read_unsecured(&token);
        let expected_parse_ok = matches!(
            verdict,
            Verdict::BothRead | Verdict::OnlyTheClaimSetRefuses
        );
        assert_eq!(
            parsed.is_ok(),
            expected_parse_ok,
            "case {case:?}: this service's read must {} the value under {verdict:?}, got \
             {parsed:?}",
            if expected_parse_ok { "accept" } else { "refuse" }
        );
        let expected_shared_ok = matches!(
            verdict,
            Verdict::BothRead | Verdict::OnlyThisServiceRefuses
        );
        assert_eq!(
            shared.is_ok(),
            expected_shared_ok,
            "case {case:?}: the shared form read must {} the value under {verdict:?}, got \
             {shared:?}",
            if expected_shared_ok { "accept" } else { "refuse" }
        );
        if verdict == Verdict::OnlyTheClaimSetRefuses {
            // The one place this service reads LESS than the shared full read: the claim
            // set is never decoded, so a value the full read refuses on its claims is still
            // a token here.
            assert_eq!(
                shared.as_ref().err(),
                Some(&jwt::FormDefect::Claims),
                "case {case:?}: the shared full read must refuse it on the claim set, got \
                 {shared:?}"
            );
        }
    }
}

/// The same rule driven through the operation: each row is answered on the layer that
/// refused it — the shared form read at the bottom, with the one message a value that is not
/// a compact JWS gets, and this service's own header layers above it, each naming the header
/// member to fix — so the migration onto the shared reading did not collapse the layers into
/// one.
#[tokio::test]
async fn the_operation_answers_each_reading_on_its_own_layer() {
    let harness = Harness::seeded();
    for Row {
        case,
        token,
        verdict,
        message: expected,
    } in rows()
    {
        // Only a value the modelled `JwtToken` pattern admits reaches the handler: the
        // pattern is three non-empty base64url segments, so the rows outside it are
        // exercised at the parse above.
        if expected.is_empty() {
            continue;
        }
        let (status, errortype, raw) = harness
            .send(CLUSTER, serde_json::json!({ "token": &token }))
            .await;
        let body: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        let message = body["message"].as_str().unwrap_or_default();
        let shape = errortype.as_deref().unwrap_or("<no errortype header>");
        let shape = shape.split(':').next().unwrap_or(shape);
        assert_eq!(
            (status, shape, message),
            (400, "InvalidTokenException", expected),
            "case {case:?} under {verdict:?}: expected {expected:?}, got {status} \
             {errortype:?} {raw}"
        );
        // A value whose form READS is never answered as one that could not be parsed: that
        // is the layering the shared form read sits at the bottom of.
        if verdict != Verdict::BothRefuse {
            assert_ne!(
                message, UNPARSEABLE,
                "case {case:?}: a value whose form reads must not be answered as one that \
                 does not, got {raw}"
            );
        }
        // `token` is @sensitive: no part of the presented value may come back.
        assert!(
            !raw.contains(&token),
            "case {case:?}: the token value reached the response {raw}"
        );
    }
}

/// A value whose length is exactly `bytes`, in the form the modelled pattern admits: a
/// readable JOSE header, a claim-set segment padded out to the length asked for, and a
/// signature.
fn token_of_length(bytes: usize) -> String {
    let header = encode_jwt_segment(
        serde_json::json!({ "alg": TOKEN_SIGNING_ALGORITHM, "kid": key_id(22) }).to_string(),
    );
    let signature = signature();
    let filled = bytes - header.len() - signature.len() - 2;
    token_of(&header, &"A".repeat(filled), &signature)
}

/// THE BOUND: the size this service reads up to is its own, and the CHECK that applies it is
/// the shared split's, taking that size as its bound — so a value at it is read and a value
/// one byte past it is not, by this service's parse and by the shared split under the same
/// limit alike. A second guard written beside the shared one could answer the row between
/// two sizes differently.
#[test]
fn the_size_this_service_reads_up_to_is_checked_by_the_shared_split() {
    let at_bound = token_of_length(MAX_TOKEN_BYTES);
    let past_bound = token_of_length(MAX_TOKEN_BYTES + 1);
    assert_eq!(
        (at_bound.len(), past_bound.len()),
        (MAX_TOKEN_BYTES, MAX_TOKEN_BYTES + 1),
        "the rows must sit exactly at and one byte past the bound"
    );

    let parsed = parse_service_account_token(&at_bound);
    assert_eq!(
        parsed.as_ref().map(|headers| headers.key_id.clone()),
        Ok(key_id(22)),
        "a value at the bound is read, and reports the key its header named, got {parsed:?}"
    );
    assert!(
        jwt::split_compact_within(&at_bound, MAX_TOKEN_BYTES).is_ok(),
        "the shared split under this service's bound must read it too, got {:?}",
        jwt::split_compact_within(&at_bound, MAX_TOKEN_BYTES)
    );

    let parsed = parse_service_account_token(&past_bound);
    assert_eq!(
        parsed,
        Err(TokenMalformation::Length),
        "a value one byte past the bound is not read at all, got {parsed:?}"
    );
    assert_eq!(
        jwt::split_compact_within(&past_bound, MAX_TOKEN_BYTES).err(),
        Some(jwt::FormDefect::TooLarge),
        "the shared split under this service's bound must refuse the same value, got {:?}",
        jwt::split_compact_within(&past_bound, MAX_TOKEN_BYTES)
    );

    // And the bound is a parameter of that one check, not a property of it: the same value
    // is past the size the shared reading reads up to when no size is given.
    assert_eq!(
        jwt::split_compact(&token_of_length(jwt::MAX_TOKEN_BYTES + 1)).err(),
        Some(jwt::FormDefect::TooLarge),
        "the shared split's own bound must be the one it applies when none is named"
    );
}

/// The bound over the operation: a value past it is answered as one that could not be
/// parsed, while the same form at the bound reaches the header layers — which is what says
/// the bound is applied before anything is decoded and nothing past it.
#[tokio::test]
async fn a_value_past_the_bound_is_answered_on_the_form() {
    let harness = Harness::seeded();
    for (case, token, expected) in [
        ("at the bound", token_of_length(MAX_TOKEN_BYTES), UNRESOLVABLE_KID),
        (
            "one byte past the bound",
            token_of_length(MAX_TOKEN_BYTES + 1),
            UNPARSEABLE,
        ),
    ] {
        let (status, errortype, raw) = harness
            .send(CLUSTER, serde_json::json!({ "token": token }))
            .await;
        let body: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
        let shape = errortype.as_deref().unwrap_or("<no errortype header>");
        let shape = shape.split(':').next().unwrap_or(shape);
        assert_eq!(
            (status, shape, body["message"].as_str().unwrap_or_default()),
            (400, "InvalidTokenException", expected),
            "case {case:?}: expected {expected:?}, got {status} {errortype:?} {raw}"
        );
    }
}
