// SPDX-License-Identifier: CC0-1.0

//! What an access point's SCOPE does on the data path, across the two services that have to
//! agree about it.
//!
//! The rule under test: **the scope of an access point confines the data path it opens — "you
//! can use the access point scope to restrict access to specific prefixes, API operations, or
//! a combination of both" (`Scope`) — so a request addressed THROUGH the access point for an
//! object key outside every prefix the scope names, or asking for an API operation the scope
//! does not name, is refused HTTP 403 `AccessDenied` with the message `Access Denied` and
//! stores or returns nothing; an empty list of either kind restricts nothing of its kind, an
//! access point carrying no scope restricts nothing at all, and the bucket's own address is
//! untouched by any scope.**
//!
//! A scope is a restriction on the PATH and not a document, so it is decided wherever a
//! request through the access point is authorized, before the policies in force are read.
//! WHICH operation a request asks for is read off the IAM action it is authorized under: each
//! value `ScopePermission` publishes
//! (`smithy_query(query="shape",shape="ScopePermission",model_path="services/service-com-amazonaws-s3control-awss3controlservicev20180820/smithy-model/com-amazonaws-s3control-awss3controlservicev20180820.json")`:
//! `GetObject`, `GetObjectAttributes`, `ListMultipartUploadParts`, `ListBucket`,
//! `ListBucketMultipartUploads`, `PutObject`, `DeleteObject`, `AbortMultipartUpload`) is the
//! operation half of the action that authorizes that call.
//!
//! Two crates have to agree for the rule to hold, so the suite stands both up
//! ([`crate::object_store::ObjectStore`]): S3 Control creates the access point and stores the
//! scope on it, and Amazon S3 resolves the address and refuses the request. The sibling suite
//! `directory_bucket_access_point_scope.rs` pins the scope as a RESOURCE — what a put, a read
//! and a delete of it report; what only this suite reaches is what the stored scope then does
//! to a request.
//!
//! The rows span what the rule generalises over: which half of the scope is stated (prefixes
//! alone, permissions alone, both, neither), how many entries each holds, the form of the
//! prefix (a directory-like one and a bare name fragment), the form of the key (inside the
//! prefix, nested deeper, outside it, and a sibling whose name only starts like it), and the
//! OPERATION (the write, the read, the delete and the listing).

use crate::access_point_lifecycle::{Reply, NO_CONTENT, REGION};
use crate::directory_bucket_access_point_scope::{
    create_body, create_directory_bucket, directory_bucket_name, express, put_scope_body, ZONE,
};
use crate::object_store::{elements, ObjectStore};

/// The bytes every object this suite writes holds.
const BODY: &[u8] = b"the object behind the scoped access point";

/// The code, status and message Amazon S3 refuses a request its authorization withholds with
/// (Amazon S3 "Error responses", list of error codes: "AccessDenied — Access Denied", HTTP
/// 403). The message is fixed text in full: it names neither the key nor the access point.
const ACCESS_DENIED_STATUS: u16 = 403;
const ACCESS_DENIED_CODE: &str = "AccessDenied";
const ACCESS_DENIED_MESSAGE: &str = "Access Denied";

/// The status Amazon S3 answers a stored object's delete with ("204 No Content").
const DELETED: u16 = 204;

/// One row of the table: a scope, one request made through the access point while that scope
/// is in force, and the status that request must be answered with.
struct Row {
    case: &'static str,
    /// The prefixes the scope names, empty for a scope naming none.
    prefixes: &'static [&'static str],
    /// The permissions the scope names, empty for a scope naming none.
    permissions: &'static [&'static str],
    method: &'static str,
    /// The path after the access point's own address — an object key, or the query that asks
    /// for a listing of what the access point fronts.
    rest: &'static str,
    /// An object written through the BUCKET's own name before the row runs, for a row that
    /// reads or deletes one: a refusal is decided before anything about the key is reported,
    /// so the rows that are about the PREFIX address an object that is really there.
    fixture: Option<&'static str>,
    expected: u16,
}

/// Every row. The scope is replaced per row, which is what `PutAccessPointScope` does
/// ("creates or replaces the access point scope").
const ROWS: &[Row] = &[
    Row {
        case: "both halves: the write of a key inside the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "PUT",
        rest: "/inbox/kept.txt",
        fixture: None,
        expected: 200,
    },
    Row {
        case: "both halves: the write of a key outside the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "PUT",
        rest: "/elsewhere/blocked.txt",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "both halves: the write of a key nested deeper under the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "PUT",
        rest: "/inbox/2026/03/report.csv",
        fixture: None,
        expected: 200,
    },
    Row {
        case: "both halves: a key whose name only starts like the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "PUT",
        rest: "/inboxed.txt",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "both halves: the read of a key inside the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "GET",
        rest: "/inbox/read-in.txt",
        fixture: Some("inbox/read-in.txt"),
        expected: 200,
    },
    Row {
        case: "both halves: the read of a key outside the prefix",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "GET",
        rest: "/elsewhere/read-out.txt",
        fixture: Some("elsewhere/read-out.txt"),
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "both halves: the delete of a key inside the prefix, an operation the scope \
               does not name",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "DELETE",
        rest: "/inbox/undeletable.txt",
        fixture: Some("inbox/undeletable.txt"),
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "both halves: the listing of what the access point fronts, an operation the \
               scope does not name",
        prefixes: &["inbox/"],
        permissions: &["PutObject", "GetObject"],
        method: "GET",
        rest: "?list-type=2",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "prefixes alone: the delete of a key inside the prefix",
        prefixes: &["inbox/"],
        permissions: &[],
        method: "DELETE",
        rest: "/inbox/deletable.txt",
        fixture: Some("inbox/deletable.txt"),
        expected: DELETED,
    },
    Row {
        case: "prefixes alone: the read of a key outside the prefix",
        prefixes: &["inbox/"],
        permissions: &[],
        method: "GET",
        rest: "/elsewhere/read-out.txt",
        fixture: Some("elsewhere/read-out.txt"),
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "prefixes alone: the listing of what the access point fronts",
        prefixes: &["inbox/"],
        permissions: &[],
        method: "GET",
        rest: "?list-type=2",
        fixture: None,
        expected: 200,
    },
    // WHICH keys such a listing reports is pinned by
    // `a_listing_the_scope_admits_reports_every_key_the_fronted_bucket_holds` below.
    Row {
        case: "permissions alone: the read of a key under no prefix at all",
        prefixes: &[],
        permissions: &["GetObject"],
        method: "GET",
        rest: "/elsewhere/read-out.txt",
        fixture: Some("elsewhere/read-out.txt"),
        expected: 200,
    },
    Row {
        case: "permissions alone: the write, an operation the scope does not name",
        prefixes: &[],
        permissions: &["GetObject"],
        method: "PUT",
        rest: "/inbox/kept.txt",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "several prefixes: a key under the second of them",
        prefixes: &["inbox/", "archive/2026/"],
        permissions: &["PutObject"],
        method: "PUT",
        rest: "/archive/2026/old.txt",
        fixture: None,
        expected: 200,
    },
    Row {
        case: "several prefixes: a key under none of them",
        prefixes: &["inbox/", "archive/2026/"],
        permissions: &["PutObject"],
        method: "PUT",
        rest: "/archive/2025/old.txt",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "a prefix that is no directory at all: a key carrying it",
        prefixes: &["report-"],
        permissions: &["PutObject"],
        method: "PUT",
        rest: "/report-2026.csv",
        fixture: None,
        expected: 200,
    },
    Row {
        case: "a prefix that is no directory at all: a key that does not carry it",
        prefixes: &["report-"],
        permissions: &["PutObject"],
        method: "PUT",
        rest: "/summary-2026.csv",
        fixture: None,
        expected: ACCESS_DENIED_STATUS,
    },
    Row {
        case: "every published permission beside one prefix: the delete inside it",
        prefixes: &["inbox/"],
        permissions: &[
            "GetObject",
            "GetObjectAttributes",
            "ListMultipartUploadParts",
            "ListBucket",
            "ListBucketMultipartUploads",
            "PutObject",
            "DeleteObject",
            "AbortMultipartUpload",
        ],
        method: "DELETE",
        rest: "/inbox/every-permission.txt",
        fixture: Some("inbox/every-permission.txt"),
        expected: DELETED,
    },
];

/// Create the access point `name` over `bucket` through S3 Control's own `CreateAccessPoint`,
/// and answer the ALIAS it reported — the bucket-shaped address a data-plane call reaches it
/// by.
async fn create_access_point(store: &ObjectStore, case: &str, name: &str, bucket: &str) -> String {
    let created = express(
        &store.router,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        &create_body(bucket, None),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateAccessPoint({name}) must succeed, got {} with body {}",
        created.status, created.body
    );
    created
        .text("Alias")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report an Alias, got {}", created.body))
}

/// Put the scope naming `prefixes` and `permissions` on the access point `name`, through S3
/// Control's own `PutAccessPointScope`.
async fn put_scope(
    store: &ObjectStore,
    case: &str,
    name: &str,
    prefixes: &[&str],
    permissions: &[&str],
) {
    let stored = express(
        &store.router,
        "PUT",
        &format!("/v20180820/accesspoint/{name}/scope"),
        &put_scope_body(prefixes, permissions),
    )
    .await;
    assert_eq!(
        stored.status, NO_CONTENT,
        "case {case:?}: PutAccessPointScope({prefixes:?}, {permissions:?}) must succeed, got {} \
         with body {}",
        stored.status, stored.body
    );
}

/// One data-plane request addressed to `address` — an access point's alias, or a bucket's own
/// name — with `rest` after it.
async fn through(store: &ObjectStore, method: &str, address: &str, rest: &str) -> Reply {
    let body: &[u8] = if method == "PUT" { BODY } else { b"" };
    store
        .s3_with_headers(REGION, method, &format!("/{address}{rest}"), &[], body)
        .await
}

/// Assert `reply` is the refusal this class carries, code, status and message alike.
fn assert_access_denied(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected the request to be refused {ACCESS_DENIED_STATUS}, got {} with \
         body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.code(),
        ACCESS_DENIED_CODE,
        "case {case:?}: expected the code {ACCESS_DENIED_CODE}, got body {}",
        reply.body
    );
    assert_eq!(
        reply.text("Message").as_deref(),
        Some(ACCESS_DENIED_MESSAGE),
        "case {case:?}: expected the message {ACCESS_DENIED_MESSAGE:?}, got body {}",
        reply.body
    );
}

#[tokio::test]
async fn a_scope_admits_exactly_the_prefixes_and_the_operations_it_names() {
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("scopeguard", ZONE);
    let point = format!("scopeguard--{ZONE}--xa-s3");
    create_directory_bucket(&store, "the scoped path", &bucket, ZONE).await;
    let alias = create_access_point(&store, "the scoped path", &point, &bucket).await;

    for row in ROWS {
        put_scope(&store, row.case, &point, row.prefixes, row.permissions).await;
        if let Some(key) = row.fixture {
            // Written through the BUCKET's own name, which no scope governs, so the row's own
            // request is the only one the scope decides.
            store.put_object(row.case, REGION, &bucket, key, BODY).await;
        }
        let answer = through(&store, row.method, &alias, row.rest).await;
        if row.expected == ACCESS_DENIED_STATUS {
            assert_access_denied(row.case, &answer);
        } else {
            assert_eq!(
                answer.status, row.expected,
                "case {:?}: expected the request to be admitted with {}, got {} with body {}",
                row.case, row.expected, answer.status, answer.body
            );
        }
    }
}

#[tokio::test]
async fn a_listing_the_scope_admits_reports_every_key_the_fronted_bucket_holds() {
    // The prefixes of a scope confine the OBJECTS reached through the access point, and the
    // scope's own documentation states no rule about an enumeration of the fronted bucket: so
    // a scope that does not name the listing's operation refuses the listing outright — which
    // is the restriction it does state about it, and the row above pins it — and one that
    // names the operation serves the bucket's listing in full. A scope decides a refusal and
    // never trims a served answer, so what this listing reports is what the operation computes.
    let store = ObjectStore::start();
    let case = "the listing a scope admits";
    let bucket = directory_bucket_name("scopelisting", ZONE);
    let point = format!("scopelisting--{ZONE}--xa-s3");
    create_directory_bucket(&store, case, &bucket, ZONE).await;
    let alias = create_access_point(&store, case, &point, &bucket).await;
    for key in ["inbox/kept.txt", "elsewhere/held.txt"] {
        store.put_object(case, REGION, &bucket, key, BODY).await;
    }
    put_scope(
        &store,
        case,
        &point,
        &["inbox/"],
        &["PutObject", "GetObject", "ListBucket"],
    )
    .await;

    let listing = through(&store, "GET", &alias, "?list-type=2").await;
    assert_eq!(
        listing.status, 200,
        "case {case:?}: a scope naming the listing's own operation must serve it, got {} with \
         body {}",
        listing.status, listing.body
    );
    assert_eq!(
        elements(&listing.body, "Key"),
        vec![
            "elsewhere/held.txt".to_string(),
            "inbox/kept.txt".to_string()
        ],
        "case {case:?}: the listing must report every key the fronted bucket holds, got body {}",
        listing.body
    );
    // And the object it reported from outside the scoped prefix is still not READABLE through
    // the access point: the prefixes confine the objects reached through it.
    let blocked = through(&store, "GET", &alias, "/elsewhere/held.txt").await;
    assert_access_denied(case, &blocked);
}

#[tokio::test]
async fn a_refused_write_through_a_scoped_access_point_stores_nothing_until_the_scope_is_cleared()
{
    let store = ObjectStore::start();
    let case = "the scope in force and cleared";
    let bucket = directory_bucket_name("scopeclear", ZONE);
    let point = format!("scopeclear--{ZONE}--xa-s3");
    create_directory_bucket(&store, case, &bucket, ZONE).await;
    let alias = create_access_point(&store, case, &point, &bucket).await;
    put_scope(&store, case, &point, &["inbox/"], &["PutObject", "GetObject"]).await;

    // The write INSIDE the scoped prefix is admitted and reads back through the same path.
    let kept = through(&store, "PUT", &alias, "/inbox/kept.txt").await;
    assert_eq!(
        kept.status, 200,
        "case {case:?}: the write inside the scoped prefix must be admitted, got {} with body {}",
        kept.status, kept.body
    );
    let read_back = through(&store, "GET", &alias, "/inbox/kept.txt").await;
    assert_eq!(
        (read_back.status, read_back.body.as_str()),
        (200, String::from_utf8_lossy(BODY).as_ref()),
        "case {case:?}: the object written inside the scoped prefix must read back, got {} with \
         body {}",
        read_back.status,
        read_back.body
    );

    // The write OUTSIDE it is refused, and the bucket holds nothing at that key: the refusal
    // is decided before anything is stored.
    let blocked = through(&store, "PUT", &alias, "/elsewhere/blocked.txt").await;
    assert_access_denied(case, &blocked);
    let listed = store.keys_under(REGION, &bucket, "").await;
    assert_eq!(
        listed,
        vec!["inbox/kept.txt".to_string()],
        "case {case:?}: the bucket must hold only the key written inside the scoped prefix, got \
         {listed:?}"
    );

    // The BUCKET's own address is not the scoped path, so the same key written by bucket name
    // is admitted while the scope is in force.
    let direct = through(&store, "PUT", &bucket, "/elsewhere/by-bucket-name.txt").await;
    assert_eq!(
        direct.status, 200,
        "case {case:?}: a write addressed to the bucket itself is governed by no access point \
         scope, got {} with body {}",
        direct.status, direct.body
    );

    // Once the scope is CLEARED the identical out-of-prefix write through the access point is
    // admitted, and the object is there.
    let cleared = express(
        &store.router,
        "DELETE",
        &format!("/v20180820/accesspoint/{point}/scope"),
        "",
    )
    .await;
    assert_eq!(
        cleared.status, NO_CONTENT,
        "case {case:?}: DeleteAccessPointScope must succeed, got {} with body {}",
        cleared.status, cleared.body
    );
    let admitted = through(&store, "PUT", &alias, "/elsewhere/blocked.txt").await;
    assert_eq!(
        admitted.status, 200,
        "case {case:?}: with the scope cleared the same write must be admitted, got {} with body \
         {}",
        admitted.status, admitted.body
    );
    let held = store.keys_under(REGION, &bucket, "elsewhere/").await;
    assert_eq!(
        held,
        vec![
            "elsewhere/blocked.txt".to_string(),
            "elsewhere/by-bucket-name.txt".to_string()
        ],
        "case {case:?}: the write admitted after the scope was cleared must be stored, got \
         {held:?}"
    );
    // And the listing of the access point, refused while the scope named no `ListBucket`, is
    // served once the scope is gone.
    let listing = through(&store, "GET", &alias, "?list-type=2").await;
    assert_eq!(
        listing.status, 200,
        "case {case:?}: with the scope cleared the listing must be served, got {} with body {}",
        listing.status, listing.body
    );
    assert_eq!(
        elements(&listing.body, "Key"),
        vec![
            "elsewhere/blocked.txt".to_string(),
            "elsewhere/by-bucket-name.txt".to_string(),
            "inbox/kept.txt".to_string()
        ],
        "case {case:?}: the listing through the access point must report every key the bucket \
         holds, got body {}",
        listing.body
    );
}
