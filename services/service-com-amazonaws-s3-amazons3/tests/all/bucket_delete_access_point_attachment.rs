// SPDX-License-Identifier: CC0-1.0

//! The ACCESS POINTS attached to a bucket keep that bucket alive: `DeleteBucket` is refused
//! while any of them still fronts it.
//!
//! The rule under test: **an access point is attached to the ONE bucket it fronts, so while
//! any access point is still attached to a bucket, `DeleteBucket` on that bucket is refused
//! with HTTP 400 `BucketHasAccessPointsAttached` and leaves the bucket and every listing of
//! it exactly as they were; once the last access point over it is gone the identical call
//! succeeds and the bucket stops existing.** "Amazon S3 access points are named network
//! endpoints that are attached to buckets that you can use to perform S3 object operations"
//! (Amazon S3 User Guide, *Managing data access with Amazon S3 access points*), so the
//! teardown order — the access points first, then the bucket — is the service's to enforce:
//! a bucket removed under a live access point would leave that access point addressing a
//! bucket that is not there.
//!
//! The access point itself is created through S3 Control, which this crate cannot reach; its
//! record is written here through the ONE store method that service's `CreateAccessPoint`
//! writes it with (`state::access_points::ComAmazonawsS3Amazons3State::record_access_point`)
//! and withdrawn through the one its `DeleteAccessPoint` withdraws it with
//! (`forget_access_point`), exactly as [`super::access_point_data_plane`] drives the data
//! path, so what this suite drives is the record a create and a delete leave behind.
//!
//! The table spans what the rule generalises over rather than one recorded call:
//!
//! * the KIND of bucket — a general purpose bucket and a directory bucket, the latter in two
//!   zones, each read back through the listing of its own surface (`ListBuckets` and
//!   `ListDirectoryBuckets`);
//! * HOW MANY access points are attached — none, one, and several withdrawn one at a time, so
//!   the refusal is asserted to hold while any is left and to lift only with the last;
//! * WHAT each access point is — an Internet-origin one, a VPC-confined one, and one carrying
//!   a policy, none of which the answer depends on.
//!
//! The refusal's `<Message>` is FIXED text for this error class, carrying nothing of the
//! request or of the store: each row asserts the sentence and that the document names neither
//! the bucket nor any access point.
//!
//! The attachment is a property of the BUCKET and not of what it holds, so the PRECEDENCE is
//! pinned too: a bucket that is both fronted and non-empty is answered for its access point,
//! then — with the access point withdrawn — for its contents (`BucketNotEmpty`, 409), and
//! only with both gone is it deleted.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_s3_amazons3::state::access_points::AccessPointRoute;

use super::bucket_lifecycle::{
    create_bucket, head_bucket, router_with_engine, send, send_bytes_signed, Answer,
};
use super::directory_bucket_sessions_and_appends::{
    create_directory_bucket, directory_configuration,
};
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_storage::{delete_bucket, delete_object};

/// The Region every bucket in this suite is created in and every access point is named in —
/// the one the harness's credential scope carries.
const REGION: &str = "us-east-1";

/// The wire code S3 answers a delete of a bucket that still carries an access point with.
const CODE: &str = "BucketHasAccessPointsAttached";

/// The fixed sentence that code carries: a statement about the bucket's attachments with no
/// name, id or count of the request or of the store in it.
const MESSAGE: &str = "Bucket has access points attached and cannot be deleted.";

/// The credential scope a client of the S3 EXPRESS control endpoint presents, which is what
/// tells that endpoint's `GET /` (`ListDirectoryBuckets`) from the general purpose endpoint's
/// (`ListBuckets`). Neither the key id nor the signature is a credential here: this suite's
/// router verifies none, as the other suites' do.
const S3_EXPRESS_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3express/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The host the S3 Express control endpoint is addressed as — "the HTTP Host header syntax is
/// `s3express-control.region-code.amazonaws.com`" (`DeleteBucket`'s own documentation of its
/// directory bucket surface).
const S3_EXPRESS_CONTROL_HOST: &str = "s3express-control.us-east-1.amazonaws.com";

/// One access point attached to the bucket a row is about.
struct Point {
    /// Its name within the account, which is also what its ARN and its endpoint label carry.
    name: &'static str,
    /// The VPC it is confined to, and `None` for an Internet-origin one.
    vpc_id: Option<&'static str>,
    /// The access point policy in force on it, and `None` for one carrying none.
    policy: Option<&'static str>,
}

/// One row: the case, the bucket, the zone a DIRECTORY bucket is placed in (`None` for a
/// general purpose bucket) and the access points attached to it.
struct Row {
    case: &'static str,
    bucket: &'static str,
    zone: Option<&'static str>,
    points: &'static [Point],
}

/// The table: the bucket KIND, the NUMBER of attached access points, and WHAT each one is.
const ROWS: &[Row] = &[
    Row {
        case: "a general purpose bucket with no access point",
        bucket: "apdelete-plain",
        zone: None,
        points: &[],
    },
    Row {
        case: "a general purpose bucket with one Internet-origin access point",
        bucket: "apdelete-fronted",
        zone: None,
        points: &[Point {
            name: "apdelete-fronted-ap",
            vpc_id: None,
            policy: None,
        }],
    },
    Row {
        case: "a general purpose bucket with three access points of every shape",
        bucket: "apdelete-many",
        zone: None,
        points: &[
            Point {
                name: "apdelete-many-internet",
                vpc_id: None,
                policy: None,
            },
            Point {
                name: "apdelete-many-vpc",
                vpc_id: Some("vpc-0a1b2c3d4e5f67890"),
                policy: None,
            },
            Point {
                name: "apdelete-many-policy",
                vpc_id: None,
                policy: Some(
                    "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Deny\",\
                     \"Principal\":\"*\",\"Action\":\"s3:GetObject\",\"Resource\":\"*\"}]}",
                ),
            },
        ],
    },
    Row {
        case: "a directory bucket with no access point",
        bucket: "apdelete-zonal--use1-az4--x-s3",
        zone: Some("use1-az4"),
        points: &[],
    },
    Row {
        case: "a directory bucket with one access point",
        bucket: "apdelete-fronted--use1-az4--x-s3",
        zone: Some("use1-az4"),
        points: &[Point {
            name: "apdelete-fronted--use1-az4--xa-s3",
            vpc_id: None,
            policy: None,
        }],
    },
    Row {
        case: "a directory bucket in another zone with two access points",
        bucket: "apdelete-many--use1-az5--x-s3",
        zone: Some("use1-az5"),
        points: &[
            Point {
                name: "apdelete-many-one--use1-az5--xa-s3",
                vpc_id: None,
                policy: None,
            },
            Point {
                name: "apdelete-many-two--use1-az5--xa-s3",
                vpc_id: Some("vpc-00000000000000001"),
                policy: None,
            },
        ],
    },
];

/// The record S3 Control's `CreateAccessPoint` leaves behind for `point` over `bucket`.
///
/// An access point over a DIRECTORY bucket is named in the `s3express` namespace and
/// addressed by its own name, and one over a general purpose bucket in `s3` under a
/// `<name>-<suffix>-s3alias` alias — the two forms the service that creates them reports
/// (`state::directory_access_points` of `service-com-amazonaws-s3control-…`).
fn route(point: &Point, bucket: &str, directory: bool) -> AccessPointRoute {
    let account_id = engine::emulator_account_id().to_string();
    let (namespace, alias) = match directory {
        true => ("s3express", point.name.to_string()),
        false => ("s3", format!("{}-0123456789abcdefghijklmn-s3alias", point.name)),
    };
    AccessPointRoute {
        arn: format!(
            "arn:aws:{namespace}:{REGION}:{account_id}:accesspoint/{}",
            point.name
        ),
        name: point.name.to_string(),
        account_id,
        alias,
        bucket: bucket.to_string(),
        vpc_id: point.vpc_id.map(str::to_string),
        policy: point.policy.map(str::to_string),
        // These rows are about the attachment a bucket's delete answers for; the scope a
        // directory-bucket access point may carry restricts the data path and is driven by
        // the suites that pin that rule.
        scope: None,
    }
}

/// Record `route` in the store the data plane serves from — what `CreateAccessPoint` writes.
fn attach(engine: &engine::InMemoryEngine, route: &AccessPointRoute) {
    let state = service_com_amazonaws_s3_amazons3::state::service_state(engine)
        .expect("the object store must be reachable");
    assert!(
        state.lock().record_access_point(route.clone()),
        "setup: the access point {:?} must be recorded",
        route.name
    );
}

/// Forget the access point whose ARN is `arn` — what `DeleteAccessPoint` withdraws.
fn withdraw(engine: &engine::InMemoryEngine, arn: &str) {
    let state = service_com_amazonaws_s3_amazons3::state::service_state(engine)
        .expect("the object store must be reachable");
    assert!(
        state.lock().forget_access_point(arn),
        "setup: the access point {arn:?} must be withdrawn"
    );
}

/// Create the bucket a row is about, on the surface its kind belongs to.
async fn create(router: &MultiServiceRouter, row: &Row) {
    let created = match row.zone {
        Some(zone) => {
            create_directory_bucket(
                router,
                row.bucket,
                &directory_configuration(
                    Some("AvailabilityZone"),
                    Some(zone),
                    Some("SingleAvailabilityZone"),
                    Some("Directory"),
                ),
            )
            .await
        }
        None => create_bucket(router, row.bucket, None, None).await,
    };
    assert_eq!(
        created.status,
        200,
        "setup: case {:?}: CreateBucket must succeed, got {} with body {:?}",
        row.case,
        created.status,
        text(&created)
    );
}

/// Every bucket name the listing of this row's SURFACE reports: `ListDirectoryBuckets` on the
/// S3 Express control endpoint for a directory bucket, `ListBuckets` on the general purpose
/// endpoint for a general purpose one.
async fn listed(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let answer: Answer = match row.zone {
        Some(_) => {
            send_bytes_signed(
                router,
                S3_EXPRESS_AUTHORIZATION,
                "GET",
                S3_EXPRESS_CONTROL_HOST,
                "/",
                &[],
                b"",
            )
            .await
        }
        None => send(router, "GET", "/", &[], "").await,
    };
    assert_eq!(
        answer.status,
        200,
        "case {:?}: the bucket listing must be served, got {} with body {:?}",
        row.case,
        answer.status,
        text(&answer)
    );
    answer.elements("Name")
}

#[tokio::test]
async fn a_bucket_is_not_deleted_while_an_access_point_is_still_attached_to_it() {
    for row in ROWS {
        let (router, engine) = router_with_engine();
        create(&router, row).await;
        let mut attached: Vec<AccessPointRoute> = row
            .points
            .iter()
            .map(|point| route(point, row.bucket, row.zone.is_some()))
            .collect();
        for route in &attached {
            attach(&engine, route);
        }

        // While ANY access point is still attached the delete is refused, and the bucket and
        // its listing are untouched — asserted again after each withdrawal, so the refusal is
        // shown to hold on the attachments that are left rather than on the first one.
        while !attached.is_empty() {
            let left = attached.len();
            let refused = delete_bucket(&router, row.bucket).await;
            let document = text(&refused);
            assert_eq!(
                refused.status,
                400,
                "case {:?} with {left} access point(s) attached: expected HTTP 400, got {} \
                 with body {document:?}",
                row.case,
                refused.status
            );
            assert_eq!(
                refused.error_code(),
                CODE,
                "case {:?} with {left} access point(s) attached: expected the code {CODE:?}, \
                 got {:?}",
                row.case,
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                MESSAGE,
                "case {:?} with {left} access point(s) attached: expected the message \
                 {MESSAGE:?}, got {:?}",
                row.case,
                refused.error_message()
            );
            // The sentence is fixed text for this class: the document states neither the
            // bucket nor any access point the refusal was decided by.
            for named in attached
                .iter()
                .flat_map(|route| [route.name.clone(), route.arn.clone(), route.alias.clone()])
                .chain([row.bucket.to_string()])
            {
                assert!(
                    !document.contains(&named),
                    "case {:?}: the refusal must carry nothing of the request or the store, \
                     got {named:?} in {document:?}",
                    row.case
                );
            }
            let read = head_bucket(&router, row.bucket).await;
            assert_eq!(
                read.status,
                200,
                "case {:?} with {left} access point(s) attached: the refused delete must \
                 leave the bucket readable, got {} from the read",
                row.case,
                read.status
            );
            let names = listed(&router, row).await;
            assert!(
                names.iter().any(|name| name == row.bucket),
                "case {:?} with {left} access point(s) attached: the listing must still name \
                 the bucket, got {names:?}",
                row.case
            );
            let gone = attached.remove(0);
            withdraw(&engine, &gone.arn);
        }

        // With the last one gone the IDENTICAL call succeeds, and the bucket stops existing.
        let deleted = delete_bucket(&router, row.bucket).await;
        assert_eq!(
            deleted.status,
            204,
            "case {:?} with nothing attached: expected HTTP 204, got {} with body {:?}",
            row.case,
            deleted.status,
            text(&deleted)
        );
        let read = head_bucket(&router, row.bucket).await;
        assert_eq!(
            read.status,
            404,
            "case {:?}: the deleted bucket must be gone, got {} from the read",
            row.case,
            read.status
        );
        let names = listed(&router, row).await;
        assert!(
            !names.iter().any(|name| name == row.bucket),
            "case {:?}: the deleted bucket must leave the listing, got {names:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_attachment_is_answered_before_what_the_bucket_still_holds() {
    // The attachment is a property of the BUCKET, decided whatever the bucket holds, so a
    // bucket that is both fronted and non-empty is answered for its access point first; with
    // the access point gone the same call is answered for its contents
    // (`BucketNotEmpty`, 409), and with both gone it succeeds.
    let (router, engine) = router_with_engine();
    let row = Row {
        case: "a non-empty bucket with an access point attached",
        bucket: "apdelete-occupied",
        zone: None,
        points: &[],
    };
    create(&router, &row).await;
    let stored = put_object(
        &router,
        row.bucket,
        "report.txt",
        b"the object the bucket still holds",
        &[],
    )
    .await;
    assert_eq!(
        stored.status,
        200,
        "setup: the write must be accepted, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
    let attached = route(
        &Point {
            name: "apdelete-occupied-ap",
            vpc_id: None,
            policy: None,
        },
        row.bucket,
        false,
    );
    attach(&engine, &attached);

    let refused = delete_bucket(&router, row.bucket).await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, CODE.to_string()),
        "case {:?}: the attachment is answered before the contents, expected HTTP 400 \
         {CODE:?}, got {} {:?} with body {:?}",
        row.case,
        refused.status,
        refused.error_code(),
        text(&refused)
    );

    withdraw(&engine, &attached.arn);
    let not_empty = delete_bucket(&router, row.bucket).await;
    assert_eq!(
        (not_empty.status, not_empty.error_code()),
        (409, "BucketNotEmpty".to_string()),
        "case {:?} with the access point gone: expected HTTP 409 \"BucketNotEmpty\", got {} \
         {:?} with body {:?}",
        row.case,
        not_empty.status,
        not_empty.error_code(),
        text(&not_empty)
    );

    let removed = delete_object(&router, row.bucket, "report.txt").await;
    assert_eq!(
        removed.status,
        204,
        "setup: the object must be removed, got {} with body {:?}",
        removed.status,
        text(&removed)
    );
    let deleted = delete_bucket(&router, row.bucket).await;
    assert_eq!(
        deleted.status,
        204,
        "case {:?} with neither left: expected HTTP 204, got {} with body {:?}",
        row.case,
        deleted.status,
        text(&deleted)
    );
    assert_eq!(
        head_bucket(&router, row.bucket).await.status,
        404,
        "case {:?}: the deleted bucket must be gone",
        row.case
    );
}

#[tokio::test]
async fn an_access_point_attached_to_one_bucket_keeps_only_that_bucket_alive() {
    let (router, engine) = router_with_engine();
    let fronted = Row {
        case: "the bucket the access point fronts",
        bucket: "apdelete-neighbour-fronted",
        zone: None,
        points: &[],
    };
    let neighbour = Row {
        case: "another bucket of the same account",
        bucket: "apdelete-neighbour-plain",
        zone: None,
        points: &[],
    };
    create(&router, &fronted).await;
    create(&router, &neighbour).await;
    attach(
        &engine,
        &route(
            &Point {
                name: "apdelete-neighbour-ap",
                vpc_id: None,
                policy: None,
            },
            fronted.bucket,
            false,
        ),
    );

    // The bucket the access point does NOT front is deleted as any unfronted bucket is …
    let deleted = delete_bucket(&router, neighbour.bucket).await;
    assert_eq!(
        deleted.status,
        204,
        "case {:?}: expected HTTP 204, got {} with body {:?}",
        neighbour.case,
        deleted.status,
        text(&deleted)
    );
    // … while the one it is attached to is still refused.
    let refused = delete_bucket(&router, fronted.bucket).await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, CODE.to_string()),
        "case {:?}: expected HTTP 400 {CODE:?}, got {} {:?} with body {:?}",
        fronted.case,
        refused.status,
        refused.error_code(),
        text(&refused)
    );
    assert_eq!(
        head_bucket(&router, fronted.bucket).await.status,
        200,
        "case {:?}: the refused delete must leave the bucket readable",
        fronted.case
    );
}
