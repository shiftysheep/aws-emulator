// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER `CreateBucket` resolves a name in the global namespace in:
//! whether the name is already held is settled before the location the create asks for is
//! judged against the endpoint it was sent to.
//!
//! The rule, from `CreateBucket`'s own documentation: "general purpose buckets exist in a
//! global namespace, which means that each bucket name must be unique across all Amazon Web
//! Services accounts in all the Amazon Web Services Regions within a partition". A name the
//! namespace already holds can therefore be minted in NO Region, so there is nothing left for
//! an endpoint's Region to be incompatible with: such a create is answered the condition the
//! model declares for a name in use — `BucketAlreadyExists` or `BucketAlreadyOwnedByYou`, both
//! `httpError` 409 (`smithy_query(query="operation",operation="CreateBucket")`) — whichever
//! Region's endpoint it was sent to and whatever location constraint it carried.
//!
//! That is what makes the idempotent create usable as the standard "is this bucket name mine?"
//! probe: a client asking through any endpoint is told that it owns the name rather than
//! something about the endpoint it asked through.
//!
//! The location rule itself is untouched for a name the namespace does NOT hold: a create of a
//! FREE name whose constraint the endpoint cannot place a bucket for keeps
//! `IllegalLocationConstraintException` ([`a_free_name_still_answers_the_endpoints_own_refusal`]),
//! and a refused create still writes nothing — so the bucket a refused reuse did not re-mint
//! still reports the Region of the create that placed it, read through the very endpoint the
//! reuse was refused at ([`the_refused_reuse_leaves_the_location_the_first_create_placed`]).
//!
//! Every constraint below is a value of `BucketLocationConstraint`
//! (`smithy_query(query="shape",shape="BucketLocationConstraint")`), where `us-east-1` is
//! deliberately absent — an absent constraint is the only way to ask for it — and `EU` is the
//! legacy alias for `eu-west-1`.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, head_bucket, router, send_in_region, Answer};
use super::bucket_location::root_element;

/// The sentence S3 answers a create of a name the caller already owns with, fixed text with
/// nothing of the request in it (Amazon S3 "Error responses", list of error codes; the same
/// text this crate's `DOCUMENTED_ERROR_MESSAGES` carries for the code).
const ALREADY_OWNED_MESSAGE: &str =
    "Your previous request to create the named bucket succeeded and you already own it.";

/// The sentence S3 answers a create of a name another owner holds with.
const ALREADY_EXISTS_MESSAGE: &str = "The requested bucket name is not available. The bucket \
                                      namespace is shared by all users of the system. Please \
                                      select a different name and try again.";

/// `PUT /<bucket>` sent to `endpoint_region`'s own endpoint, carrying `constraint` in its
/// `CreateBucketConfiguration` (and no document at all when it names none).
///
/// The harness's own `create_bucket` always addresses the endpoint of the Region its
/// constraint names; this suite is about the pair coming apart, so it spells the endpoint and
/// the constraint separately.
async fn create_through(
    router: &MultiServiceRouter,
    endpoint_region: &str,
    bucket: &str,
    constraint: Option<&str>,
) -> Answer {
    let body = match constraint {
        None => String::new(),
        Some(constraint) => format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{constraint}</LocationConstraint>\
             </CreateBucketConfiguration>"
        ),
    };
    send_in_region(
        router,
        endpoint_region,
        "PUT",
        &format!("/{bucket}"),
        &[],
        &body,
    )
    .await
}

/// `GET /<bucket>?location` — `GetBucketLocation` — sent to `endpoint_region`'s own endpoint,
/// which is the read a client takes right after its create was refused, through the very
/// endpoint that refused it.
///
/// The crate's own location reader ([`super::bucket_location::get_bucket_location`]) always
/// addresses the default Region's endpoint; this suite is about a client working through
/// ANOTHER Region's endpoint, so it spells the endpoint out.
async fn location_through(
    router: &MultiServiceRouter,
    endpoint_region: &str,
    bucket: &str,
) -> Answer {
    send_in_region(
        router,
        endpoint_region,
        "GET",
        &format!("/{bucket}?location"),
        &[],
        "",
    )
    .await
}

/// One row: the case, the constraint the bucket was FIRST created with, the Region whose
/// endpoint the second create is sent to, the constraint that second create carries, and the
/// Region the bucket must still be in afterwards.
type ReuseThroughRow<'a> = (&'a str, Option<&'a str>, &'a str, Option<&'a str>, &'a str);

#[tokio::test]
async fn an_owned_name_answers_the_ownership_condition_through_any_endpoint() {
    let router = router();

    // The rows differ along what the rule generalises over: the Region the bucket lives in,
    // the Region whose endpoint the second create reaches, and the location that create names
    // (another Region, the endpoint's own Region, the legacy alias, and none at all) — in no
    // row do the three agree, which is exactly where the endpoint rule used to answer first.
    let rows: [ReuseThroughRow<'_>; 6] = [
        (
            "the endpoint's own Region, which is not the bucket's",
            Some("us-west-2"),
            "us-east-2",
            Some("us-east-2"),
            "us-west-2",
        ),
        (
            "a us-east-1 bucket probed through another Region's endpoint",
            None,
            "ap-northeast-3",
            Some("ap-northeast-3"),
            "us-east-1",
        ),
        (
            "no constraint at all, sent to an endpoint that is not us-east-1's",
            Some("us-west-2"),
            "eu-central-1",
            None,
            "us-west-2",
        ),
        (
            "the legacy EU alias named at an endpoint in another partition",
            Some("EU"),
            "us-gov-east-1",
            Some("EU"),
            "eu-west-1",
        ),
        (
            "a constraint naming neither the bucket's Region nor the endpoint's",
            Some("ap-southeast-7"),
            "us-west-1",
            Some("sa-east-1"),
            "ap-southeast-7",
        ),
        (
            "the bucket's own Region named at another Region's endpoint",
            Some("eu-west-3"),
            "us-east-2",
            Some("eu-west-3"),
            "eu-west-3",
        ),
    ];

    for (index, (case, first_constraint, endpoint_region, second_constraint, expected_region)) in
        rows.iter().enumerate()
    {
        let bucket = format!("ownership-order-{index}");

        let first = create_bucket(&router, &bucket, *first_constraint, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first create of {bucket:?} must succeed, got {} with body {:?}",
            first.status,
            String::from_utf8_lossy(&first.body)
        );

        let second = create_through(&router, endpoint_region, &bucket, *second_constraint).await;
        assert_eq!(
            (
                second.status,
                second.error_code(),
                second.error_message().as_str()
            ),
            (409, "BucketAlreadyOwnedByYou".to_string(), ALREADY_OWNED_MESSAGE),
            "case {case:?}: expected the ownership condition, got {:?} with body {:?}",
            (second.status, second.error_code(), second.error_message()),
            String::from_utf8_lossy(&second.body)
        );

        // Nothing was written: the bucket is still the one the first create made, in the
        // Region that create placed it in.
        let head = head_bucket(&router, &bucket).await;
        assert_eq!(
            head.status, 200,
            "case {case:?}: expected HTTP 200 from HeadBucket after the refused create, got {}",
            head.status
        );
        assert_eq!(
            head.header("x-amz-bucket-region").as_deref(),
            Some(*expected_region),
            "case {case:?}: expected the bucket to still be in {expected_region:?}, got {:?}",
            head.header("x-amz-bucket-region")
        );
    }
}

#[tokio::test]
async fn a_name_held_outside_the_account_answers_its_own_condition_through_any_endpoint() {
    // The other half of "the name is in use": a name the SHARED namespace holds outside this
    // account is held by nobody here, so the same ordering answers `BucketAlreadyExists`
    // rather than the ownership condition — through an endpoint whose Region the create's
    // constraint does not name either.
    let router = router();

    // Walked from the catalog itself, so a name added to it is covered without a row here;
    // each is paired with an endpoint and a constraint that do not agree.
    let held: &[&str] =
        service_com_amazonaws_s3_amazons3::state::shared_namespace::BUCKETS_HELD_OUTSIDE_THE_ACCOUNT;
    for (index, name) in held.iter().enumerate() {
        // Two endpoint/constraint pairs, alternating over the catalog: one naming another
        // Region than the endpoint's, one naming no location at all.
        let (endpoint_region, constraint) = match index % 2 {
            0 => ("us-east-2", Some("us-west-2")),
            _ => ("ap-south-1", None),
        };
        let refused = create_through(&router, endpoint_region, name, constraint).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message().as_str()
            ),
            (409, "BucketAlreadyExists".to_string(), ALREADY_EXISTS_MESSAGE),
            "case {name:?} through {endpoint_region:?}: expected the taken-name condition, got \
             {:?} with body {:?}",
            (refused.status, refused.error_code(), refused.error_message()),
            String::from_utf8_lossy(&refused.body)
        );
    }
}

#[tokio::test]
async fn a_free_name_still_answers_the_endpoints_own_refusal() {
    // The location rule is unchanged for a name the namespace does not hold: an endpoint for
    // one Region cannot place a bucket in another, and says so — which is what keeps the
    // ownership answer above about ownership rather than about every create.
    let router = router();

    // (case, the endpoint's Region, the constraint the create names, the refusal its document
    // must carry — the endpoint's own, naming the request's own spelling of the constraint, and
    // the BODY refusal for a create that sent no document to state a location in at all).
    let rows: [(&str, &str, Option<&str>, &str); 4] = [
        (
            "another published Region",
            "us-east-2",
            Some("us-west-2"),
            "us-west-2",
        ),
        (
            "the legacy alias of another Region",
            "us-east-2",
            Some("EU"),
            "EU",
        ),
        (
            "no constraint at all, which means us-east-1",
            "ap-south-1",
            None,
            "",
        ),
        (
            "a Region in another partition",
            "eu-central-1",
            Some("us-gov-east-1"),
            "us-gov-east-1",
        ),
    ];

    for (index, (case, endpoint_region, constraint, named)) in rows.iter().enumerate() {
        let bucket = format!("ownership-order-free-{index}");
        let refused = create_through(&router, endpoint_region, &bucket, *constraint).await;
        // A create that sent NO DOCUMENT states its location nowhere, so the endpoint that
        // cannot serve the Region an absent constraint means has no value of the request to
        // report against and answers it for the BODY it is missing (recorded behaviour); a
        // create that DID name a location is answered about that location.
        let expected = match constraint {
            None => (
                400,
                "MissingRequestBodyError".to_string(),
                "Request Body is empty".to_string(),
            ),
            Some(_) => (
                400,
                "IllegalLocationConstraintException".to_string(),
                format!(
                    "The {named} location constraint is incompatible for the region specific \
                     endpoint this request was sent to."
                ),
            ),
        };
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            expected,
            "case {case:?}: expected the endpoint's own refusal, got {:?} with body {:?}",
            (refused.status, refused.error_code(), refused.error_message()),
            String::from_utf8_lossy(&refused.body)
        );

        // And it wrote nothing, so the name is still free for the request that is formed
        // right: the same create sent to the endpoint of the Region it names is served.
        let served = create_through(
            &router,
            &super::bucket_lifecycle::constraint_region(*constraint),
            &bucket,
            *constraint,
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the create at the endpoint of its own Region must be served, got {} \
             with body {:?}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
    }
}

/// One row of the location table: the case, the constraint the bucket was FIRST created with,
/// the Region whose endpoint the refused reuse (and the location read after it) is sent to, the
/// constraint that reuse carries, and the text the location document must report — the Region
/// of the FIRST create, and no text at all when that Region is `us-east-1`.
type LocationAfterReuseRow<'a> = (&'a str, Option<&'a str>, &'a str, Option<&'a str>, &'a str);

#[tokio::test]
async fn the_refused_reuse_leaves_the_location_the_first_create_placed() {
    // The refusal is the whole of what the reuse does: it writes nothing, so the bucket's
    // Region is still the one the FIRST create placed it in, and that is what the location
    // document reports — read through the SAME endpoint the reuse was refused at, which is the
    // endpoint the client that calls the idempotent create is already talking to.
    //
    // "Buckets in Region us-east-1 have a LocationConstraint of null"
    // (`GetBucketLocationOutput$LocationConstraint`), so a bucket first created there reports
    // no text at all, whichever Region's endpoint the reuse named.
    let router = router();

    // The rows differ along what the rule generalises over: the Region the bucket lives in
    // (including `us-east-1`, whose document is the null one, and the legacy `EU` alias), the
    // Region whose endpoint the reuse reaches, and what that reuse names as its location — the
    // endpoint's own Region (the pairing a regional client sends), no location at all, and a
    // third Region that is neither.
    let rows: [LocationAfterReuseRow<'_>; 5] = [
        (
            "a us-east-1 bucket, reused at another Region's endpoint naming that Region",
            None,
            "us-west-2",
            Some("us-west-2"),
            "",
        ),
        (
            "a bucket outside us-east-1, reused at us-east-1's endpoint",
            Some("us-west-2"),
            "us-east-1",
            None,
            "us-west-2",
        ),
        (
            "neither Region is us-east-1, and the reuse names the endpoint's own",
            Some("ap-northeast-3"),
            "eu-central-1",
            Some("eu-central-1"),
            "ap-northeast-3",
        ),
        (
            "the legacy EU alias bucket, reused at an endpoint in another partition",
            Some("EU"),
            "us-gov-east-1",
            Some("us-gov-east-1"),
            "eu-west-1",
        ),
        (
            "a reuse naming neither the bucket's Region nor the endpoint's",
            Some("sa-east-1"),
            "us-west-1",
            Some("ap-south-1"),
            "sa-east-1",
        ),
    ];

    for (index, (case, first_constraint, endpoint_region, second_constraint, expected)) in
        rows.iter().enumerate()
    {
        let bucket = format!("ownership-location-{index}");

        let first = create_bucket(&router, &bucket, *first_constraint, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first create of {bucket:?} must succeed, got {} with body {:?}",
            first.status,
            String::from_utf8_lossy(&first.body)
        );

        let second = create_through(&router, endpoint_region, &bucket, *second_constraint).await;
        assert_eq!(
            (
                second.status,
                second.error_code(),
                second.error_message().as_str()
            ),
            (409, "BucketAlreadyOwnedByYou".to_string(), ALREADY_OWNED_MESSAGE),
            "case {case:?}: expected the ownership condition, got {:?} with body {:?}",
            (second.status, second.error_code(), second.error_message()),
            String::from_utf8_lossy(&second.body)
        );

        let location = location_through(&router, endpoint_region, &bucket).await;
        assert_eq!(
            location.status, 200,
            "case {case:?}: expected HTTP 200 from GetBucketLocation after the refused reuse, \
             got {} with body {:?}",
            location.status,
            String::from_utf8_lossy(&location.body)
        );
        let (root, reported) = root_element(&location);
        assert_eq!(
            root, "LocationConstraint",
            "case {case:?}: the location document's root must be LocationConstraint, got \
             {root:?} in body {:?}",
            String::from_utf8_lossy(&location.body)
        );
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected the location document to still report {expected:?}, got \
             {reported:?} in body {:?}",
            String::from_utf8_lossy(&location.body)
        );
    }
}
