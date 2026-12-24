// SPDX-License-Identifier: CC0-1.0

//! The order an object's access control list lists the grants the explicit `x-amz-grant-*`
//! headers name.
//!
//! The rule under test, in one sentence: an ACL a write names through the explicit grant
//! headers lists its grants in the order Amazon S3 states the permissions those headers stand
//! for — the read, the write, the read ACP and the write ACP grant, the order
//! `GrantFullControl` enumerates them in ("Allows grantee the read, write, read ACP, and write
//! ACP permissions"), and the FULL_CONTROL grant last, where the operation's own list of the
//! headers names it ("the `x-amz-grant-read`, `x-amz-grant-read-acp`, `x-amz-grant-write-acp`,
//! and `x-amz-grant-full-control` headers", `PutObjectAcl`'s and `PutObject`'s own
//! documentation) — whatever order the request sent the headers in; and a read of that ACL
//! reports its grants in the order the ACL names them.
//!
//! Every case drives real HTTP requests through the router, so what is asserted is the ACL
//! document an S3 client reads off the wire.
//!
//! The rows span what the rule generalises over: WHICH permissions the headers name, HOW MANY
//! of them a request carries (two, three, all four of an object write's), the ORDER the request
//! sends them in (including the reverse of the reported order), the grantee each names (a
//! canonical user and the two predefined groups), and WHICH operation named the ACL — the
//! object ACL write and the object write itself, the two forms an object's ACL arrives in,
//! which must report the same order for the same headers.

use service_com_amazonaws_s3_amazons3::state::{
    canonical_user_id, ALL_USERS_GROUP_URI, AUTHENTICATED_USERS_GROUP_URI, LOG_DELIVERY_GROUP_URI,
    PERMISSION_FULL_CONTROL, PERMISSION_READ, PERMISSION_READ_ACP, PERMISSION_WRITE_ACP,
};

use super::bucket_acl::{group_grant, reported_grants, user_grant, ReportedGrant};
use super::bucket_lifecycle::router;
use super::object_acl::{bucket_holding_shared, get_object_acl, put_object_acl};
use super::object_and_tagging_roundtrip::{put_object, text};

/// The bytes the object every row configures is written with.
const BODY: &[u8] = b"grant-header-order";

/// One row: the case, the grant headers in the order the request SENDS them, and the grants a
/// read of the ACL must report, in the order it must report them.
type Row = (
    &'static str,
    Vec<(&'static str, String)>,
    Vec<ReportedGrant>,
);

/// The table, built at run time because every row names the account's own canonical user id.
fn rows() -> Vec<Row> {
    let owner = canonical_user_id();
    vec![
        (
            "the full-control header sent first, reported last",
            vec![
                ("x-amz-grant-full-control", format!("id={owner}")),
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
            ],
            vec![
                group_grant(ALL_USERS_GROUP_URI, PERMISSION_READ),
                user_grant(&owner, PERMISSION_FULL_CONTROL),
            ],
        ),
        (
            "the same two headers sent the other way round",
            vec![
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
                ("x-amz-grant-full-control", format!("id={owner}")),
            ],
            vec![
                group_grant(ALL_USERS_GROUP_URI, PERMISSION_READ),
                user_grant(&owner, PERMISSION_FULL_CONTROL),
            ],
        ),
        (
            "the two ACP headers, the write ACP one sent first",
            vec![
                (
                    "x-amz-grant-write-acp",
                    format!("uri={LOG_DELIVERY_GROUP_URI}"),
                ),
                (
                    "x-amz-grant-read-acp",
                    format!("uri={AUTHENTICATED_USERS_GROUP_URI}"),
                ),
            ],
            vec![
                group_grant(AUTHENTICATED_USERS_GROUP_URI, PERMISSION_READ_ACP),
                group_grant(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE_ACP),
            ],
        ),
        (
            "three headers sent in the reverse of the order they are reported in",
            vec![
                ("x-amz-grant-full-control", format!("id={owner}")),
                (
                    "x-amz-grant-write-acp",
                    format!("uri={LOG_DELIVERY_GROUP_URI}"),
                ),
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
            ],
            vec![
                group_grant(ALL_USERS_GROUP_URI, PERMISSION_READ),
                group_grant(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE_ACP),
                user_grant(&owner, PERMISSION_FULL_CONTROL),
            ],
        ),
        (
            "every grant header an object write carries",
            vec![
                ("x-amz-grant-full-control", format!("id={owner}")),
                (
                    "x-amz-grant-read-acp",
                    format!("uri={AUTHENTICATED_USERS_GROUP_URI}"),
                ),
                (
                    "x-amz-grant-write-acp",
                    format!("uri={LOG_DELIVERY_GROUP_URI}"),
                ),
                ("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}")),
            ],
            vec![
                group_grant(ALL_USERS_GROUP_URI, PERMISSION_READ),
                group_grant(AUTHENTICATED_USERS_GROUP_URI, PERMISSION_READ_ACP),
                group_grant(LOG_DELIVERY_GROUP_URI, PERMISSION_WRITE_ACP),
                user_grant(&owner, PERMISSION_FULL_CONTROL),
            ],
        ),
        (
            "one header naming two grantees, whose own order the header keeps",
            vec![(
                "x-amz-grant-read",
                format!("uri={ALL_USERS_GROUP_URI}, uri={AUTHENTICATED_USERS_GROUP_URI}"),
            )],
            vec![
                group_grant(ALL_USERS_GROUP_URI, PERMISSION_READ),
                group_grant(AUTHENTICATED_USERS_GROUP_URI, PERMISSION_READ),
            ],
        ),
    ]
}

/// The headers of one row, borrowed for a request.
fn headers_of<'a>(row: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    row.iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

#[tokio::test]
async fn an_object_acl_write_lists_the_header_grants_in_the_order_s3_states_them() {
    let router = router();

    for (index, (case, headers, expected)) in rows().into_iter().enumerate() {
        let bucket = format!("grant-order-acl-{index}");
        let key = "acl-subject.bin";
        bucket_holding_shared(&router, &bucket, key).await;

        let borrowed = headers_of(&headers);
        let written = put_object_acl(&router, &bucket, key, "", &borrowed, "").await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected the modelled 200 from PutObjectAcl, got {} with body {:?}",
            written.status,
            text(&written)
        );

        let read = get_object_acl(&router, &bucket, key, "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected 200 from GetObjectAcl, got {} with body {:?}",
            read.status,
            text(&read)
        );
        let reported = reported_grants(&read);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the grants in the order S3 states the headers' permissions \
             {expected:?}, got {reported:?}"
        );

        // A read reports the ACL without changing it, so the next read reports the same order.
        let again = reported_grants(&get_object_acl(&router, &bucket, key, "", &[]).await);
        assert_eq!(
            again, expected,
            "case {case:?}: a read must leave the ACL's order alone, got {again:?}"
        );
    }
}

#[tokio::test]
async fn an_object_write_lists_the_same_header_grants_in_the_same_order() {
    let router = router();

    // The OTHER form an object's ACL arrives in: the write that creates the object. The same
    // headers name the same ACL, so the read reports the same order — the rows carrying a
    // header `PutObject` does not take are driven through the headers it does.
    for (index, (case, headers, expected)) in rows().into_iter().enumerate() {
        let bucket = format!("grant-order-write-{index}");
        let key = "written-with-an-acl.bin";
        // The bucket is created with ACLs enabled and the public-access guardrails off, and the
        // key this row writes is a second one, so the write under test is the one that names
        // the ACL.
        bucket_holding_shared(&router, &bucket, "placeholder.bin").await;

        let borrowed = headers_of(&headers);
        let written = put_object(&router, &bucket, key, BODY, &borrowed).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected 200 from PutObject, got {} with body {:?}",
            written.status,
            text(&written)
        );

        let reported = reported_grants(&get_object_acl(&router, &bucket, key, "", &[]).await);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the write's ACL to list its grants in the same order \
             {expected:?}, got {reported:?}"
        );
    }
}
