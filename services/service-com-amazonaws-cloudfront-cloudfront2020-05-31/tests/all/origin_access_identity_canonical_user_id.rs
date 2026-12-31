// SPDX-License-Identifier: CC0-1.0

//! The canonical user id an ORIGIN ACCESS IDENTITY is known to Amazon S3 by, end to end over
//! HTTP.
//!
//! RULE: `CloudFrontOriginAccessIdentity$S3CanonicalUserId` is "The Amazon S3 canonical user
//! ID for the origin access identity, used when giving the origin access identity read
//! permission to an object in Amazon S3" (source: `smithy_query(query="shape",
//! shape="CloudFrontOriginAccessIdentity")`), and the id CloudFront mints for one is written
//! in 96 lowercase hexadecimal characters — recorded behaviour, the wider spelling that
//! identifies an origin access identity rather than the narrower one an ACCOUNT's own
//! canonical user id takes. It identifies the identity, so it is the same value every reader
//! of that identity reports (the create, the read and the listing's summary) and no two
//! identities of the account share one — a bucket policy or ACL names exactly one identity by
//! it.
//!
//! The width and the alphabet are LITERALS below rather than the crate's own constant, so a
//! wrong constant cannot make this suite pass. The rows are the configurations
//! [`crate::origin_access_identity_lifecycle`] states the surface over, so the id is read over
//! identities created with references and comments of every form that suite spans, and the
//! harness is that suite's, reused rather than copied.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::origin_access_identity_lifecycle::{
    config_table, create_identity, get_identity, Config,
};

/// How many characters the canonical user id of an origin access identity carries, and the
/// alphabet it is written in: 96 lowercase hexadecimal characters.
const CANONICAL_USER_ID_LEN: usize = 96;

/// Whether `value` is written as a canonical user id of an origin access identity is: exactly
/// [`CANONICAL_USER_ID_LEN`] characters, each a lowercase hexadecimal digit.
fn is_canonical_user_id(value: &str) -> bool {
    value.len() == CANONICAL_USER_ID_LEN
        && value
            .bytes()
            .all(|digit| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit))
}

/// `GET /2020-05-31/origin-access-identity/cloudfront` — the listing whose summaries carry the
/// same canonical user id each identity was minted with.
async fn list_identities(router: &MultiServiceRouter) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/origin-access-identity/cloudfront"),
        None,
        None,
    )
    .await
}

/// The `(Id, S3CanonicalUserId)` of every summary the listing carries.
fn listed(answer: &Answer) -> Vec<(String, String)> {
    answer
        .root()
        .at("Items")
        .map(|items| items.children_named("CloudFrontOriginAccessIdentitySummary"))
        .unwrap_or_default()
        .into_iter()
        .map(|summary| {
            (
                summary.text_at("Id").unwrap_or_default().to_string(),
                summary
                    .text_at("S3CanonicalUserId")
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The member `path` of the document `answer` carries, or a panic naming the case.
fn member(answer: &Answer, path: &str, case: &str) -> String {
    answer
        .root()
        .find_text(path)
        .unwrap_or_else(|| panic!("case {case}: the answer carries no {path}: {}", answer.raw))
        .to_string()
}

/// Create one identity per row and report `(case, Id, S3CanonicalUserId)`.
async fn created(router: &MultiServiceRouter, table: &[Config]) -> Vec<(&'static str, String, String)> {
    let mut minted = Vec::new();
    for config in table {
        let answer = create_identity(router, &config.xml()).await;
        assert_eq!(
            answer.status, 201,
            "case {}: CreateCloudFrontOriginAccessIdentity answered {} with {}",
            config.case, answer.status, answer.raw
        );
        minted.push((
            config.case,
            member(&answer, "Id", config.case),
            member(&answer, "S3CanonicalUserId", config.case),
        ));
    }
    minted
}

/// Every identity's canonical user id is of the published form, is the same value every reader
/// reports, and is held by that identity alone.
#[tokio::test]
async fn the_canonical_user_id_is_published_in_the_form_s3_knows_the_identity_by() {
    let router = emulator();
    let table = config_table();
    let minted = created(&router, &table).await;

    let listing = list_identities(&router).await;
    assert_eq!(
        listing.status, 200,
        "ListCloudFrontOriginAccessIdentities answered {} with {}",
        listing.status, listing.raw
    );
    let summaries = listed(&listing);

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (case, id, canonical) in &minted {
        assert!(
            is_canonical_user_id(canonical),
            "case {case:?}: expected {CANONICAL_USER_ID_LEN} lowercase hexadecimal characters, \
             got {canonical:?} ({} characters)",
            canonical.len()
        );
        assert!(
            seen.insert(canonical.clone()),
            "case {case:?}: {canonical:?} is a canonical user id another identity already \
             holds — a bucket policy naming it would name two identities"
        );

        // The READ of the same identity reports the value the create minted.
        let read = get_identity(&router, id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetCloudFrontOriginAccessIdentity answered {} with {}",
            read.status, read.raw
        );
        let reported = member(&read, "S3CanonicalUserId", case);
        assert_eq!(
            &reported, canonical,
            "case {case:?}: the read reports {reported:?} where the create minted {canonical:?}"
        );

        // And so does the SUMMARY of that identity in the listing.
        let summarised = summaries
            .iter()
            .find(|(listed_id, _)| listed_id == id)
            .map(|(_, listed_canonical)| listed_canonical.as_str());
        assert_eq!(
            summarised,
            Some(canonical.as_str()),
            "case {case:?}: the listing summary of {id} reports {summarised:?} where the create \
             minted {canonical:?}"
        );
    }
}
