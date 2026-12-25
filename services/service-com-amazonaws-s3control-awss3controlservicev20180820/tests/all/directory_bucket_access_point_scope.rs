// SPDX-License-Identifier: CC0-1.0

//! The DIRECTORY-BUCKET half of the S3 Control access point surface, driven end
//! to end over HTTP.
//!
//! The rule under test: one model, two endpoints. The operations that concern an
//! access point of a DIRECTORY bucket are reached at
//! `s3express-control.<region>.amazonaws.com`, whose SigV4 signing name is
//! `s3express` rather than the `s3` the general purpose endpoint is signed for
//! ("the HTTP Host header syntax is `s3express-control.region.amazonaws.com`",
//! `PutAccessPointScope`'s own documentation) — so a request carrying that
//! credential scope is this service's, is routed to this service's own handler
//! table, and is answered in this service's REST-XML envelope. What the bucket's
//! kind then decides is the namespace the access point is named in (an S3
//! Express One Zone resource is named in `s3express`, and the alias of such an
//! access point is its own name) and that it may carry a SCOPE at all — "scope is
//! only supported for access points attached to directory buckets"
//! (`CreateAccessPointRequest$Scope`).
//!
//! Each table varies what the rule generalises over: the zone the bucket is
//! placed in, the name the access point is given, whether the create carries a
//! scope, what the scope restricts (prefixes alone, permissions alone, both,
//! several of each), which signing name the request presents, which of the three
//! scope operations is called, and the total prefix length the scope carries —
//! the one bound `Scope$Prefixes` publishes, at it and past it.
//!
//! The router stands both services up ([`crate::object_store::ObjectStore`]), so
//! every directory bucket an access point is created over is created through
//! Amazon S3's own `CreateBucket` over the wire, and every S3 Control call goes
//! through the multi-service router a client reaches.

use smithy_server_runtime::MultiServiceRouter;

use crate::access_point_lifecycle::{xml_escape, Reply, ACCOUNT, NO_CONTENT, REGION, XMLNS};
use crate::object_store::ObjectStore;

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::directory_access_points::{
    max_scope_permissions, MAX_SCOPE_PREFIX_BYTES,
};

/// The header a response describes its body with.
const MEDIA_TYPE: &str = "content-type";

/// The media type this service announces on the documents it writes — a reader's
/// and a failure's envelope alike.
const XML: &str = "application/xml";

/// The zone every directory bucket below is placed in: one of [`REGION`]'s own
/// Availability Zone ids (`LocationInfo$Name`: "an example AZ ID value is
/// `usw2-az1`").
pub(crate) const ZONE: &str = "usw2-az1";

/// A second zone of the same Region, so a row can show the rule is not a
/// property of one zone.
pub(crate) const OTHER_ZONE: &str = "usw2-az3";

/// The code and the fixed message S3 Control answers for an access point that is
/// not there.
const NO_SUCH_ACCESS_POINT: (u16, &str) = (404, "NoSuchAccessPoint");
const NO_SUCH_ACCESS_POINT_MESSAGE: &str = "The specified accesspoint does not exist";

/// The code S3 Control answers a request it will not carry out with.
const INVALID_REQUEST: (u16, &str) = (400, "InvalidRequest");

/// The ARN namespace an S3 Express One Zone resource is named in.
pub(crate) const EXPRESS_NAMESPACE: &str = "s3express";

/// How a client addresses the S3 EXPRESS control endpoint of `region`: the host
/// `{AccountId}.s3express-control.<region>.amazonaws.com` — the `{AccountId}.`
/// prefix every operation of this service binds its account from, ahead of that
/// endpoint — and a credential scope naming the `s3express` signing name.
///
/// Built here rather than through the sibling suites' request builder because the
/// credential scope and the authority are exactly what these rows vary; neither
/// the key id nor the signature is a credential (this suite's router verifies
/// none, as the other suites' do).
async fn call_signed_for(
    router: &MultiServiceRouter,
    signing_name: &str,
    endpoint_prefix: &str,
    method: &str,
    uri: &str,
    account_id: &str,
    body: &str,
) -> Reply {
    let authority = format!("{account_id}.{endpoint_prefix}.{REGION}.amazonaws.com");
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{authority}{uri}"))
        .header("host", &authority)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", XML)
        .header("x-amz-account-id", account_id)
        .body(::bytes::Bytes::from(body.to_owned()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    Reply {
        status: response.status().as_u16(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_ascii_lowercase(),
                    String::from_utf8_lossy(value.as_bytes()).to_string(),
                )
            })
            .collect(),
        body: String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body"),
    }
}

/// One S3 Control call at the S3 Express control endpoint, for the emulator's own
/// account.
pub(crate) async fn express(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Reply {
    call_signed_for(
        router,
        EXPRESS_NAMESPACE,
        "s3express-control",
        method,
        uri,
        ACCOUNT,
        body,
    )
    .await
}

/// The name of a directory bucket in `zone`: `<base>--<zone-id>--x-s3`, the
/// published directory-bucket naming rule.
pub(crate) fn directory_bucket_name(base: &str, zone: &str) -> String {
    format!("{base}--{zone}--x-s3")
}

/// Create a directory bucket in `zone` through Amazon S3's own `CreateBucket`,
/// and assert it was created: an access point is a resource OF a bucket, so this
/// is the prerequisite of every row below.
pub(crate) async fn create_directory_bucket(
    store: &ObjectStore,
    case: &str,
    bucket: &str,
    zone: &str,
) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Location><Type>AvailabilityZone</Type><Name>{zone}</Name></Location>\
         <Bucket><DataRedundancy>SingleAvailabilityZone</DataRedundancy>\
         <Type>Directory</Type></Bucket></CreateBucketConfiguration>"
    );
    let (status, answered) = store
        .s3(REGION, "PUT", &format!("/{bucket}"), configuration.as_bytes())
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the directory bucket {bucket} must be created first, got {status} with \
         body {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// A `Scope` document carrying `prefixes` and `permissions`, in the element order
/// the model declares (`Prefixes` then `Permissions`), under `element`.
pub(crate) fn scope_xml(element: &str, prefixes: &[&str], permissions: &[&str]) -> String {
    let list = |name: &str, entry: &str, values: &[&str]| -> String {
        if values.is_empty() {
            return String::new();
        }
        let items: String = values
            .iter()
            .map(|value| format!("<{entry}>{}</{entry}>", xml_escape(value)))
            .collect();
        format!("<{name}>{items}</{name}>")
    };
    format!(
        "<{element}>{}{}</{element}>",
        list("Prefixes", "Prefix", prefixes),
        list("Permissions", "Permission", permissions)
    )
}

/// The body of a `PutAccessPointScope` request restricting access to `prefixes`
/// and `permissions`.
pub(crate) fn put_scope_body(prefixes: &[&str], permissions: &[&str]) -> String {
    format!(
        "<PutAccessPointScopeRequest xmlns=\"{XMLNS}\">{}</PutAccessPointScopeRequest>",
        scope_xml("Scope", prefixes, permissions)
    )
}

/// The body of a `CreateAccessPoint` request over `bucket`, carrying `scope` when
/// one is given.
pub(crate) fn create_body(bucket: &str, scope: Option<(&[&str], &[&str])>) -> String {
    let scope = match scope {
        Some((prefixes, permissions)) => scope_xml("Scope", prefixes, permissions),
        None => String::new(),
    };
    format!(
        "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>{}</Bucket>{scope}\
         </CreateAccessPointRequest>",
        xml_escape(bucket)
    )
}

/// The prefixes and the permissions the `Scope` of `reply` carries, in document
/// order.
fn reported_scope(reply: &Reply) -> (Vec<String>, Vec<String>) {
    (reply.texts("Prefix"), reply.texts("Permission"))
}

/// Assert `reply` reports a scope that is PRESENT and EMPTY: the container
/// element is there and nothing restricts the access point through it.
fn assert_empty_scope(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the scope to be reported, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.header(MEDIA_TYPE).as_deref(),
        Some(XML),
        "case {case:?}: expected an XML document, got body {}",
        reply.body
    );
    assert!(
        reply.body.contains("<Scope/>") || reply.body.contains("<Scope></Scope>"),
        "case {case:?}: expected a present, empty Scope element, got body {}",
        reply.body
    );
    let (prefixes, permissions) = reported_scope(reply);
    assert!(
        prefixes.is_empty() && permissions.is_empty(),
        "case {case:?}: expected no restriction at all, got prefixes {prefixes:?} and \
         permissions {permissions:?}"
    );
}

/// One row of the scope table: what the scope restricts.
struct ScopeCase {
    case: &'static str,
    prefixes: &'static [&'static str],
    permissions: &'static [&'static str],
}

/// The scopes every row below is written and read back over. Each differs in
/// something the behaviour generalises over: which of the two lists is carried,
/// how many entries each holds, and which published `ScopePermission` values are
/// named (every one of them is from
/// `smithy_query(query="shape", shape="ScopePermission")`).
const SCOPE_CASES: &[ScopeCase] = &[
    ScopeCase {
        case: "prefixes alone",
        prefixes: &["reports/"],
        permissions: &[],
    },
    ScopeCase {
        case: "permissions alone",
        prefixes: &[],
        permissions: &["GetObject"],
    },
    ScopeCase {
        case: "both, one of each",
        prefixes: &["logs/"],
        permissions: &["PutObject"],
    },
    ScopeCase {
        case: "several of each",
        prefixes: &["reports/2026/", "logs/", "staging/tmp/"],
        permissions: &["GetObject", "ListBucket", "AbortMultipartUpload"],
    },
    ScopeCase {
        case: "every published permission",
        prefixes: &["everything/"],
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
    },
];

#[tokio::test]
async fn a_directory_bucket_access_point_is_created_scoped_and_removed_through_the_express_endpoint(
) {
    let store = ObjectStore::start();
    let account = ::emulator_server::emulator_account_id();

    // (case, the access point's base name, the zone its bucket is placed in,
    // whether the CREATE itself carries a scope).
    let rows: [(&str, &str, &str, bool); 4] = [
        ("an everyday name", "reports", ZONE, false),
        ("another zone of the same Region", "ledger", OTHER_ZONE, false),
        ("digits and hyphens in the name", "ap-7-9", ZONE, false),
        ("a scope named by the create itself", "scoped", ZONE, true),
    ];

    for (case, base, zone, scope_on_create) in rows {
        let bucket = directory_bucket_name(base, zone);
        // The access point name of a directory bucket carries "a base name that
        // you provide and suffix that includes the ZoneID … followed by
        // `--xa-s3`" (`CreateAccessPointRequest$Name`).
        let name = format!("{base}--{zone}--xa-s3");
        create_directory_bucket(&store, case, &bucket, zone).await;

        let created = express(
            &store.router,
            "PUT",
            &format!("/v20180820/accesspoint/{name}"),
            &create_body(
                &bucket,
                scope_on_create.then_some((&["created/"][..], &["GetObject"][..])),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the access point to be created, got {} with body {}",
            created.status, created.body
        );
        assert_eq!(
            created.header(MEDIA_TYPE).as_deref(),
            Some(XML),
            "case {case:?}: expected an XML document, got body {}",
            created.body
        );
        // An S3 Express One Zone resource is named in the `s3express` namespace,
        // and such an access point is addressed by its own name, so that name is
        // its alias.
        assert_eq!(
            created.text("AccessPointArn").as_deref(),
            Some(format!("arn:aws:{EXPRESS_NAMESPACE}:{REGION}:{account}:accesspoint/{name}").as_str()),
            "case {case:?}: expected the access point to be named in the S3 Express namespace, \
             got body {}",
            created.body
        );
        assert_eq!(
            created.text("Alias").as_deref(),
            Some(name.as_str()),
            "case {case:?}: expected the alias to be the access point's own name, got body {}",
            created.body
        );

        let scope_uri = format!("/v20180820/accesspoint/{name}/scope");
        let read_scope = || express(&store.router, "GET", &scope_uri, "");
        if scope_on_create {
            let reported = read_scope().await;
            let (prefixes, permissions) = reported_scope(&reported);
            assert_eq!(
                (prefixes, permissions),
                (vec!["created/".to_string()], vec!["GetObject".to_string()]),
                "case {case:?}: expected the scope the create named, got body {}",
                reported.body
            );
        } else {
            assert_empty_scope(
                &format!("{case}, before any scope was written"),
                &read_scope().await,
            );
        }

        // Each scope REPLACES the one before it, so the same access point is
        // driven through every row of the table in turn.
        for written in SCOPE_CASES {
            let case = format!("{case}, {}", written.case);
            let put = express(
                &store.router,
                "PUT",
                &scope_uri,
                &put_scope_body(written.prefixes, written.permissions),
            )
            .await;
            assert_eq!(
                put.status, NO_CONTENT,
                "case {case:?}: expected the scope to be stored, got {} with body {}",
                put.status, put.body
            );
            assert!(
                put.body.is_empty() && put.header(MEDIA_TYPE).is_none(),
                "case {case:?}: expected an empty answer describing no body, got {} with body {:?}",
                put.status,
                put.body
            );

            let reported = read_scope().await;
            assert_eq!(
                reported.status, 200,
                "case {case:?}: expected the scope to be reported, got {} with body {}",
                reported.status, reported.body
            );
            let (prefixes, permissions) = reported_scope(&reported);
            assert_eq!(
                (prefixes.as_slice(), permissions.as_slice()),
                (
                    written
                        .prefixes
                        .iter()
                        .map(|prefix| prefix.to_string())
                        .collect::<Vec<_>>()
                        .as_slice(),
                    written
                        .permissions
                        .iter()
                        .map(|permission| permission.to_string())
                        .collect::<Vec<_>>()
                        .as_slice()
                ),
                "case {case:?}: expected exactly the scope that was written, got body {}",
                reported.body
            );
        }

        // Deleting the scope returns the access point to carrying none.
        let deleted = express(&store.router, "DELETE", &scope_uri, "").await;
        assert_eq!(
            deleted.status, NO_CONTENT,
            "case {case:?}: expected the scope to be deleted, got {} with body {}",
            deleted.status, deleted.body
        );
        assert!(
            deleted.body.is_empty() && deleted.header(MEDIA_TYPE).is_none(),
            "case {case:?}: expected an empty answer describing no body, got body {:?}",
            deleted.body
        );
        assert_empty_scope(
            &format!("{case}, after the scope was deleted"),
            &read_scope().await,
        );

        // And deleting the ACCESS POINT removes it: the scope surface then
        // answers that there is no such access point, naming both identities the
        // request addressed it by.
        let removed = express(
            &store.router,
            "DELETE",
            &format!("/v20180820/accesspoint/{name}"),
            "",
        )
        .await;
        assert_eq!(
            removed.status, NO_CONTENT,
            "case {case:?}: expected the access point to be deleted, got {} with body {}",
            removed.status, removed.body
        );
        assert!(
            removed.body.is_empty() && removed.header(MEDIA_TYPE).is_none(),
            "case {case:?}: expected an empty answer describing no body, got body {:?}",
            removed.body
        );

        let refused = express(
            &store.router,
            "PUT",
            &scope_uri,
            &put_scope_body(&["after-delete/"], &["GetObject"]),
        )
        .await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            NO_SUCH_ACCESS_POINT,
            "case {case:?}: expected the deleted access point to be refused, got {} with body {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.header(MEDIA_TYPE).as_deref(),
            Some(XML),
            "case {case:?}: expected this service's own XML envelope, got body {}",
            refused.body
        );
        assert_eq!(
            refused.text("Message").as_deref(),
            Some(NO_SUCH_ACCESS_POINT_MESSAGE),
            "case {case:?}: expected the fixed message, got body {}",
            refused.body
        );
        assert_eq!(
            refused.text("AccountId").as_deref(),
            Some(ACCOUNT),
            "case {case:?}: expected the refusal to name the account the request addressed, got \
             body {}",
            refused.body
        );
        assert_eq!(
            refused.text("AccessPointName").as_deref(),
            Some(name.as_str()),
            "case {case:?}: expected the refusal to name the access point the request addressed, \
             got body {}",
            refused.body
        );
        // The same answer for every operation of the scope surface, and for the
        // access point read itself: the resource is gone.
        for (operation, method, uri) in [
            ("GetAccessPointScope", "GET", scope_uri.clone()),
            ("DeleteAccessPointScope", "DELETE", scope_uri.clone()),
            (
                "GetAccessPoint",
                "GET",
                format!("/v20180820/accesspoint/{name}"),
            ),
        ] {
            let gone = express(&store.router, method, &uri, "").await;
            assert_eq!(
                (gone.status, gone.code().as_str()),
                NO_SUCH_ACCESS_POINT,
                "case {case:?} {operation}: expected the deleted access point to be refused, got \
                 {} with body {}",
                gone.status,
                gone.body
            );
        }
    }
}

#[tokio::test]
async fn the_directory_bucket_surface_answers_whichever_endpoint_addressed_it() {
    // One model, two endpoints: the operations are the same ones, so the same
    // access point is created at one endpoint and read at the other.
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("either", ZONE);
    let name = format!("either--{ZONE}--xa-s3");
    create_directory_bucket(&store, "either endpoint", &bucket, ZONE).await;

    // (case, the signing name, the endpoint prefix the host carries).
    let endpoints: [(&str, &str, &str); 2] = [
        ("the S3 Express control endpoint", EXPRESS_NAMESPACE, "s3express-control"),
        ("the general purpose control endpoint", "s3", "s3-control"),
    ];

    let created = call_signed_for(
        &store.router,
        endpoints[0].1,
        endpoints[0].2,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        ACCOUNT,
        &create_body(&bucket, None),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "expected the access point to be created at {}, got {} with body {}",
        endpoints[0].0, created.status, created.body
    );

    for (case, signing_name, endpoint_prefix) in endpoints {
        let put = call_signed_for(
            &store.router,
            signing_name,
            endpoint_prefix,
            "PUT",
            &format!("/v20180820/accesspoint/{name}/scope"),
            ACCOUNT,
            &put_scope_body(&[], &["ListBucket"]),
        )
        .await;
        assert_eq!(
            put.status, NO_CONTENT,
            "case {case:?}: expected the scope to be stored, got {} with body {}",
            put.status, put.body
        );
        let reported = call_signed_for(
            &store.router,
            signing_name,
            endpoint_prefix,
            "GET",
            &format!("/v20180820/accesspoint/{name}/scope"),
            ACCOUNT,
            "",
        )
        .await;
        let (prefixes, permissions) = reported_scope(&reported);
        assert_eq!(
            (prefixes, permissions),
            (Vec::new(), vec!["ListBucket".to_string()]),
            "case {case:?}: expected the stored scope to be reported, got body {}",
            reported.body
        );
    }
}

#[tokio::test]
async fn a_scope_is_only_served_for_an_access_point_attached_to_a_directory_bucket() {
    let store = ObjectStore::start();
    // A GENERAL PURPOSE bucket and an access point over it, created at the
    // endpoint that surface is reached at.
    store
        .create_bucket("a general purpose bucket", REGION, "reports")
        .await;
    let name = "reports-ap";
    let created = store
        .s3control(
            REGION,
            "PUT",
            &format!("/v20180820/accesspoint/{name}"),
            &create_body("reports", None),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected the general purpose access point to be created, got {} with body {}",
        created.status, created.body
    );

    // Every operation of the scope surface is refused for it, and a create that
    // asks for a scope over such a bucket is refused too: there is no scope to
    // write, report or clear.
    let scope_uri = format!("/v20180820/accesspoint/{name}/scope");
    let rows: [(&str, &str, String, String); 4] = [
        (
            "PutAccessPointScope",
            "PUT",
            scope_uri.clone(),
            put_scope_body(&["reports/"], &["GetObject"]),
        ),
        ("GetAccessPointScope", "GET", scope_uri.clone(), String::new()),
        (
            "DeleteAccessPointScope",
            "DELETE",
            scope_uri.clone(),
            String::new(),
        ),
        (
            "CreateAccessPoint carrying a scope",
            "PUT",
            "/v20180820/accesspoint/scoped-ap".to_string(),
            create_body("reports", Some((&["reports/"], &["GetObject"]))),
        ),
    ];
    for (operation, method, uri, body) in rows {
        let refused = store.s3control(REGION, method, &uri, &body).await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            INVALID_REQUEST,
            "case {operation:?}: expected a scope over a general purpose bucket to be refused, \
             got {} with body {}",
            refused.status,
            refused.body
        );
    }

    // And nothing was recorded by the refused create: the name is still free.
    let absent = store
        .s3control(REGION, "GET", "/v20180820/accesspoint/scoped-ap", "")
        .await;
    assert_eq!(
        (absent.status, absent.code().as_str()),
        NO_SUCH_ACCESS_POINT,
        "expected the refused create to have recorded nothing, got {} with body {}",
        absent.status,
        absent.body
    );
}

#[tokio::test]
async fn a_scope_past_the_published_total_prefix_length_is_refused_and_stores_nothing() {
    let store = ObjectStore::start();
    let bucket = directory_bucket_name("bounded", ZONE);
    let name = format!("bounded--{ZONE}--xa-s3");
    create_directory_bucket(&store, "the prefix bound", &bucket, ZONE).await;
    let created = express(
        &store.router,
        "PUT",
        &format!("/v20180820/accesspoint/{name}"),
        &create_body(&bucket, None),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "expected the access point to be created, got {} with body {}",
        created.status, created.body
    );
    let scope_uri = format!("/v20180820/accesspoint/{name}/scope");

    // "The total length of characters of all prefixes must be less than 256
    // bytes in size" (`Scope$Prefixes`): at the bound, one inside it, and one
    // past it — counted over the whole scope, so a row splits the same total
    // across several prefixes.
    let at_bound = "p".repeat(MAX_SCOPE_PREFIX_BYTES);
    let inside = "p".repeat(MAX_SCOPE_PREFIX_BYTES - 1);
    let past = "p".repeat(MAX_SCOPE_PREFIX_BYTES + 1);
    let split_head = "p".repeat(MAX_SCOPE_PREFIX_BYTES - 10);
    let split_tail = "q".repeat(11);
    let rows: [(&str, Vec<&str>, bool); 4] = [
        ("one byte inside the bound", vec![inside.as_str()], true),
        ("at the bound", vec![at_bound.as_str()], true),
        ("one byte past the bound", vec![past.as_str()], false),
        (
            "past the bound across two prefixes",
            vec![split_head.as_str(), split_tail.as_str()],
            false,
        ),
    ];

    let mut last_stored: Vec<String> = Vec::new();
    for (case, prefixes, accepted) in rows {
        let answered = express(
            &store.router,
            "PUT",
            &scope_uri,
            &put_scope_body(&prefixes, &["GetObject"]),
        )
        .await;
        if accepted {
            assert_eq!(
                answered.status, NO_CONTENT,
                "case {case:?}: expected the scope to be stored, got {} with body {}",
                answered.status, answered.body
            );
            last_stored = prefixes.iter().map(|prefix| prefix.to_string()).collect();
        } else {
            assert_eq!(
                (answered.status, answered.code().as_str()),
                INVALID_REQUEST,
                "case {case:?}: expected the scope to be refused, got {} with body {}",
                answered.status,
                answered.body
            );
        }
        // A refused scope leaves the access point carrying the one it already
        // had; an accepted one is what the next read reports.
        let reported = express(&store.router, "GET", &scope_uri, "").await;
        let (prefixes_read, _) = reported_scope(&reported);
        assert_eq!(
            prefixes_read, last_stored,
            "case {case:?}: expected the stored scope to be unchanged by a refusal, got body {}",
            reported.body
        );
    }

    // And the other half of the bound: a scope names no more API operations than
    // the published `ScopePermission` set holds, since a longer list names no
    // further operation. One past it is refused; the whole set is not.
    let published: Vec<&str> = vec![
        "GetObject",
        "GetObjectAttributes",
        "ListMultipartUploadParts",
        "ListBucket",
        "ListBucketMultipartUploads",
        "PutObject",
        "DeleteObject",
        "AbortMultipartUpload",
    ];
    assert_eq!(
        published.len(),
        max_scope_permissions(),
        "the published permission set this row is written against must be the whole one"
    );
    let mut one_too_many = published.clone();
    one_too_many.push("GetObject");
    for (case, permissions, accepted) in [
        ("the whole published set", published, true),
        ("one entry past the published set", one_too_many, false),
    ] {
        let answered = express(
            &store.router,
            "PUT",
            &scope_uri,
            &put_scope_body(&[], &permissions),
        )
        .await;
        if accepted {
            assert_eq!(
                answered.status, NO_CONTENT,
                "case {case:?}: expected the scope to be stored, got {} with body {}",
                answered.status, answered.body
            );
        } else {
            assert_eq!(
                (answered.status, answered.code().as_str()),
                INVALID_REQUEST,
                "case {case:?}: expected the scope to be refused, got {} with body {}",
                answered.status,
                answered.body
            );
        }
    }
}
