// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what AUTHORIZES a write of a bucket's VERSIONING STATE, for a caller
//! that is an IAM identity of the account rather than the account's own credential.
//!
//! Every assertion drives real HTTP requests through a router holding S3 beside IAM over one
//! shared engine (the harness the identity-authorization suite of this crate already owns), so
//! the identity a request speaks for, the policies in force on it and the wire answer are all
//! the real ones: the user, its access key and its policies are created through IAM's own API,
//! and each S3 request is presented with that user's access key id in its `Authorization`
//! header.
//!
//! RULE under test: `PutBucketVersioning` is charged for the action AWS publishes for a
//! bucket's versioning state — "if you set `x-amz-bucket-object-lock-enabled` to true, the
//! `s3:PutBucketObjectLockConfiguration` and `s3:PutBucketVersioning` permissions are
//! required" (`CreateBucket`'s own documentation of the permissions a create that turns
//! versioning on needs) — judged against the documents in force on the signing principal and
//! against the bucket's own policy BEFORE the state is set. A caller no document in force
//! allows that action is refused 403 `AccessDenied` naming the principal, the action and the
//! bucket, and the bucket is left in exactly the state it was in; an explicit `Deny` refuses it
//! whatever any grant says; and a grant in the identity's documents or in the bucket's own
//! policy admits it.
//!
//! The rows differ along what the rule generalises over: which actions the caller's own
//! document grants (none, the read of the same subresource, a wildcard family that covers the
//! action, the action itself, every S3 action), WHERE the grant comes from (the identity's
//! documents or the bucket policy), whether a `Deny` is in force, and WHICH state the write
//! asks for (`Enabled`, `Suspended`) — since none of that may decide whether the call is
//! authorized.

use smithy_server_runtime::MultiServiceRouter;

use crate::bucket_lifecycle::{create_bucket, put_bucket_policy, send_bytes_signed, Answer};
use crate::identity_authorization::{
    no_grant_message, put_user_policy, router, statement, user_arn, user_with_grant,
};

/// The IAM action a write of this subresource is charged for, written out here rather than
/// imported from the service so the action a refusal names has something to be wrong about.
const PUT_BUCKET_VERSIONING: &str = "s3:PutBucketVersioning";

/// The IAM action a READ of the same subresource is charged for — a grant of it is not a grant
/// of the write.
const GET_BUCKET_VERSIONING: &str = "s3:GetBucketVersioning";

/// The code S3 answers an authorization refusal with.
const ACCESS_DENIED: &str = "AccessDenied";

/// The reason clause IAM's refusal carries for a request an explicit `Deny` in one of the
/// principal's own identity-based documents refuses, as against the absence of any grant.
const EXPLICIT_IDENTITY_DENY: &str = "with an explicit deny in an identity-based policy";

/// The endpoint host every request of this suite is addressed to: the Regional one, which
/// carries no bucket, so each request is path-style.
const REGIONAL_ENDPOINT_HOST: &str = "s3.us-east-1.amazonaws.com";

/// The access key id the ACCOUNT's own credential reaches this harness by — the one that
/// resolves to no IAM identity and so speaks for the account itself.
const ACCOUNT_KEY_ID: &str = "emulator-test-key";

/// The two states a `VersioningConfiguration` can ask for
/// (`com.amazonaws.s3#BucketVersioningStatus`, whose values are `Enabled` and `Suspended`).
const ENABLED: &str = "Enabled";
/// See [`ENABLED`].
const SUSPENDED: &str = "Suspended";

/// The namespace a versioning payload is written in.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The `VersioningConfiguration` payload asking for `status`.
fn versioning_payload(status: &str) -> String {
    format!(
        "<VersioningConfiguration xmlns=\"{S3_XMLNS}\"><Status>{status}</Status>\
         </VersioningConfiguration>"
    )
}

/// One request presented as signed by the identity the access key id `akid` speaks for, with
/// the XML content type a versioning payload travels under.
async fn as_identity(
    router: &MultiServiceRouter,
    akid: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={akid}/20260101/us-east-1/s3/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    );
    send_bytes_signed(
        router,
        &authorization,
        method,
        REGIONAL_ENDPOINT_HOST,
        uri,
        &[("content-type", "application/xml")],
        body.as_bytes(),
    )
    .await
}

/// `PUT /<bucket>?versioning` as the identity `akid` speaks for.
async fn put_versioning_as(
    router: &MultiServiceRouter,
    akid: &str,
    bucket: &str,
    status: &str,
) -> Answer {
    as_identity(
        router,
        akid,
        "PUT",
        &format!("/{bucket}?versioning"),
        &versioning_payload(status),
    )
    .await
}

/// The `Status` `GetBucketVersioning` reports for `bucket`, read as the ACCOUNT — so what a
/// row asserts the bucket holds is read by a caller no row's policy bounds. The empty string
/// stands for a bucket in no versioning state at all: "if the versioning state has never been
/// set on a bucket, it has no versioning state" (`PutBucketVersioning`'s own documentation).
async fn versioning_of(router: &MultiServiceRouter, bucket: &str) -> String {
    let answer = as_identity(
        router,
        ACCOUNT_KEY_ID,
        "GET",
        &format!("/{bucket}?versioning"),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "reading {bucket:?}'s versioning must answer 200, got {} with {:?}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let body = String::from_utf8_lossy(&answer.body).to_string();
    for status in [ENABLED, SUSPENDED] {
        if body.contains(&format!("<Status>{status}</Status>")) {
            return status.to_string();
        }
    }
    String::new()
}

/// The ARNs a grant for one bucket names: the bucket itself, for the bucket-scoped actions,
/// and every key in it, for the object-scoped ones.
fn bucket_resources(bucket: &str) -> Vec<String> {
    vec![
        format!("arn:aws:s3:::{bucket}"),
        format!("arn:aws:s3:::{bucket}/*"),
    ]
}

/// What the row's call must answer.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// Served, after which the bucket is in the state the call asked for.
    Served,
    /// Refused 403 `AccessDenied` because no document in force allows the action, after which
    /// the bucket is in exactly the state it was in before.
    NoGrant,
    /// Refused 403 `AccessDenied` because an explicit `Deny` is in force on the principal.
    Denied,
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The actions the row's caller is granted by its own identity policy.
    granted: &'static [&'static str],
    /// A statement DENYING the write, stored as a second document on the caller.
    denied: bool,
    /// A grant in the BUCKET's own policy, naming the caller as its principal.
    bucket_grants: bool,
    /// The state the row's write asks for.
    status: &'static str,
    expected: Expected,
}

/// The table: one row per (grant, deny, call) shape the rule distinguishes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a write with no document in force at all",
            granted: &[],
            denied: false,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a write granted only the read of the same subresource",
            granted: &[GET_BUCKET_VERSIONING],
            denied: false,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::NoGrant,
        },
        Row {
            case: "a write granted the action itself",
            granted: &[PUT_BUCKET_VERSIONING],
            denied: false,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::Served,
        },
        Row {
            case: "a suspension granted the action itself",
            granted: &[PUT_BUCKET_VERSIONING],
            denied: false,
            bucket_grants: false,
            status: SUSPENDED,
            expected: Expected::Served,
        },
        Row {
            case: "a write granted the s3:PutBucket* family, which covers the action",
            granted: &["s3:PutBucket*"],
            denied: false,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::Served,
        },
        Row {
            case: "a write granted every S3 action",
            granted: &["s3:*"],
            denied: false,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::Served,
        },
        Row {
            case: "a write granted the action and denied it by a second document",
            granted: &[PUT_BUCKET_VERSIONING],
            denied: true,
            bucket_grants: false,
            status: ENABLED,
            expected: Expected::Denied,
        },
        Row {
            case: "a write granted nothing of its own, admitted by the bucket's own policy",
            granted: &[],
            denied: false,
            bucket_grants: true,
            status: ENABLED,
            expected: Expected::Served,
        },
    ]
}

/// RULE: the write is charged for `s3:PutBucketVersioning` against every document in force,
/// and a caller none of them allows cannot change the bucket's versioning state at all.
#[tokio::test]
async fn a_versioning_write_is_charged_for_its_own_action() {
    let router = router();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("versioning-authorization-{index}");
        let user = format!("versioning-caller-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket {bucket:?} must be created, got {}",
            created.status
        );
        let akid = user_with_grant(&router, &user, row.granted, &bucket_resources(&bucket)).await;
        if row.denied {
            let document = format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                 \"Action\":\"{PUT_BUCKET_VERSIONING}\",\"Resource\":\"*\"}}]}}"
            );
            assert!(
                put_user_policy(&router, &user, "denied", &document).await,
                "case {case:?}: the deny must be stored on {user:?}"
            );
        }
        if row.bucket_grants {
            let policy = format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
                statement(
                    "Allow",
                    &user_arn(&user),
                    PUT_BUCKET_VERSIONING,
                    &format!("arn:aws:s3:::{bucket}"),
                )
            );
            let stored = put_bucket_policy(&router, &bucket, &policy).await;
            assert_eq!(
                stored.status, 204,
                "case {case:?}: the bucket policy must be stored, got {} with {:?}",
                stored.status,
                String::from_utf8_lossy(&stored.body)
            );
        }

        let before = versioning_of(&router, &bucket).await;
        let answered = put_versioning_as(&router, &akid, &bucket, row.status).await;
        // The refusal travels as an XML document, which escapes the quotation marks IAM's
        // sentence puts round the resource it names, so the body is read back unescaped before
        // the sentence is compared.
        let body = String::from_utf8_lossy(&answered.body).replace("&quot;", "\"");
        match row.expected {
            Expected::Served => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: the write must be served, got {} with {body:?}",
                    answered.status
                );
                let held = versioning_of(&router, &bucket).await;
                assert_eq!(
                    held, row.status,
                    "case {case:?}: the bucket must hold the state the write asked for, got \
                     {held:?}"
                );
            }
            Expected::NoGrant | Expected::Denied => {
                assert_eq!(
                    answered.status, 403,
                    "case {case:?}: the write must be refused 403, got {} with {body:?}",
                    answered.status
                );
                assert!(
                    body.contains(&format!("<Code>{ACCESS_DENIED}</Code>")),
                    "case {case:?}: the refusal must carry {ACCESS_DENIED}, got {body:?}"
                );
                let wanted = match row.expected {
                    Expected::Denied => format!(
                        "User: {} is not authorized to perform: {PUT_BUCKET_VERSIONING} on \
                         resource: \"arn:aws:s3:::{bucket}\" {EXPLICIT_IDENTITY_DENY}",
                        user_arn(&user)
                    ),
                    _ => no_grant_message(
                        &user_arn(&user),
                        PUT_BUCKET_VERSIONING,
                        &format!("arn:aws:s3:::{bucket}"),
                    ),
                };
                assert!(
                    body.contains(&wanted),
                    "case {case:?}: the refusal must state {wanted:?}, got {body:?}"
                );
                let held = versioning_of(&router, &bucket).await;
                assert_eq!(
                    held, before,
                    "case {case:?}: a refused write must leave the bucket's versioning state \
                     exactly as it was ({before:?}), got {held:?}"
                );
            }
        }
    }
}
