// SPDX-License-Identifier: CC0-1.0

//! What every `@paginated` listing of S3 Files answers a `nextToken` it never issued,
//! end to end over HTTP.
//!
//! The rule under test: a pagination token this service did not issue is refused with the
//! modelled `ValidationException` (400) whose message is the service's FIXED sentence
//! ([`INVALID_TOKEN_MESSAGE`]) — the whole message is fixed text, so it embeds nothing of the
//! token the request carried — and no page is answered. A token the service DID issue resumes
//! the walk.
//!
//! The rows span what the rule generalises over: which `@paginated` operation was addressed
//! (every one this model binds), and how the token fails to be one of this service's — text
//! that is not the opaque encoding at all, an encoding of something else, and a token the
//! service issued with one character removed.
//!
//! The suite reuses `file_system_lifecycle`'s harness, so every case goes through the same
//! `MultiServiceRouter` the emulator boots, including the restJson1 error envelope and its
//! `x-amzn-errortype` header.

use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{
    call, create_access_point, created_file_system_id, encoded, new_router, Answer,
};

/// The sentence every listing of this service refuses an unissued token with, stated here as
/// the literal the service has to answer rather than read back out of the implementation's
/// own constant.
const INVALID_TOKEN_MESSAGE: &str = "The provided pagination token is invalid.";

/// `text` as lowercase hex, through the same codec the cursor this service issues is encoded
/// with (`hex::encode` in `state::encode_cursor`): a token that decodes cleanly but says
/// something the service never wrote.
fn hexed(text: &str) -> String {
    ::hex::encode(text)
}

/// The tokens no listing of this service ever issued, each failing to be one a different
/// way.
fn forged_tokens() -> Vec<(&'static str, String)> {
    vec![
        ("text that is not the opaque encoding", "not-a-token".to_string()),
        ("an odd number of hex digits", "abc".to_string()),
        ("hex that decodes to something else", hexed("page-2")),
        (
            "hex with the cursor's own opening and no sequence",
            hexed("s3files:1:after-sequence:"),
        ),
        (
            "hex with the cursor's own opening and a sequence that is not a number",
            hexed("s3files:1:after-sequence:last"),
        ),
        ("hex of a single NUL byte", "00".to_string()),
    ]
}

/// Assert `answer` is the fixed invalid-token refusal, carrying nothing of `token`.
fn assert_invalid_token(case: &str, answer: &Answer, token: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the modelled 400, got {} / {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_type, "ValidationException",
        "case {case:?}: expected the modelled ValidationException on the wire, got {:?} / {:?}",
        answer.error_type, answer.body
    );
    assert_eq!(
        answer.text("errorCode"),
        "ValidationException",
        "case {case:?}: errorCode is @required on ValidationException, got {:?}",
        answer.body
    );
    let message = answer.text("message");
    assert_eq!(
        message, INVALID_TOKEN_MESSAGE,
        "case {case:?}: expected {INVALID_TOKEN_MESSAGE:?}, got {message:?}"
    );
    assert!(
        !message.contains(token),
        "case {case:?}: the whole message is fixed text, but it quotes the token {token:?}: \
         {message:?}"
    );
}

/// One page of a listing addressed by `path`, with `token` carried in `parameter`.
async fn page_with_token(
    router: &MultiServiceRouter,
    path: &str,
    parameter: &str,
    token: &str,
) -> Answer {
    let separator = if path.contains('?') { '&' } else { '?' };
    // An opaque token goes into the query string the way an SDK puts one there, through the
    // harness's own encoder.
    let carried = encoded(token);
    call(
        router,
        "GET",
        &format!("{path}{separator}{parameter}={carried}"),
        None,
    )
    .await
}

/// The rule, over every `@paginated` operation of this model and every way a token fails to
/// be one this service issued.
#[tokio::test]
async fn an_unissued_pagination_token_is_refused_with_the_fixed_sentence() {
    let router = new_router();
    let file_system_id = created_file_system_id(
        &router,
        "arn:aws:s3:::s3files-pagination-token",
        Some("pagination-token"),
    )
    .await;
    // So every listing below has something to page over rather than being empty.
    for index in 0..2 {
        let created = create_access_point(
            &router,
            &file_system_id,
            serde_json::json!({ "clientToken": format!("pagination-token-ap-{index}") }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "expected 200 from CreateAccessPoint, got {} / {:?}",
            created.status, created.body
        );
    }

    // (operation, the path a page is read from, the query parameter the model binds
    // `nextToken` to) — `ListTagsForResource` binds it as `NextToken`
    // (OPERATIONS.md: @httpQuery(NextToken)), the other three as `nextToken`.
    let listings: Vec<(&str, String, &str)> = vec![
        ("ListFileSystems", "/file-systems".to_string(), "nextToken"),
        (
            "ListAccessPoints",
            format!("/access-points?fileSystemId={file_system_id}"),
            "nextToken",
        ),
        (
            "ListMountTargets",
            format!("/mount-targets?fileSystemId={file_system_id}"),
            "nextToken",
        ),
        (
            "ListTagsForResource",
            format!("/resource-tags/{file_system_id}"),
            "NextToken",
        ),
    ];

    for (operation, path, parameter) in &listings {
        for (reason, token) in forged_tokens() {
            let case = format!("{operation} with {reason}");
            let refused = page_with_token(&router, path, parameter, &token).await;
            assert_invalid_token(&case, &refused, &token);
        }
    }
}

/// The other side of the rule: a token the service ISSUED resumes the walk, and the same
/// token with one character removed is no longer one of this service's.
#[tokio::test]
async fn a_token_the_service_issued_resumes_and_a_tampered_one_does_not() {
    let router = new_router();
    for index in 0..3 {
        created_file_system_id(
            &router,
            &format!("arn:aws:s3:::s3files-pagination-issued-{index}"),
            Some(&format!("pagination-issued-{index}")),
        )
        .await;
    }

    let first = call(&router, "GET", "/file-systems?maxResults=1", None).await;
    assert_eq!(
        first.status, 200,
        "expected 200 from the first page, got {} / {:?}",
        first.status, first.body
    );
    let issued = first.text("nextToken");

    let resumed = page_with_token(&router, "/file-systems", "nextToken", &issued).await;
    assert_eq!(
        resumed.status, 200,
        "case \"the token the service issued\": expected the walk to resume, got {} / {:?}",
        resumed.status, resumed.body
    );

    // One byte short of an issued token is a token this service never issued — whether it is
    // cut from the front or from the back.
    for (case, tampered) in [
        (
            "an issued token with its last byte removed",
            &issued[..issued.len() - 2],
        ),
        ("an issued token with its first byte removed", &issued[2..]),
    ] {
        let refused = page_with_token(&router, "/file-systems", "nextToken", tampered).await;
        assert_invalid_token(case, &refused, tampered);
    }
}
