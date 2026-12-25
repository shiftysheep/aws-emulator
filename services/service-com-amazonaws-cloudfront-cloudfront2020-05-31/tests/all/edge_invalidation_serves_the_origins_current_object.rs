// SPDX-License-Identifier: CC0-1.0

//! The PUBLISH-THEN-INVALIDATE round trip: what a viewer is served for an object whose origin
//! representation changed while the edge was holding a copy of it, before and after the
//! invalidation batch that names it has finished.
//!
//! RULE: a cached object is served to every viewer until something removes it from the edge
//! cache, and an invalidation batch is what removes one — "the status of the invalidation
//! request. When the invalidation batch is finished, the status is `Completed`"
//! (`smithy_query(query="doc",shape="Invalidation",member="Status")`) — so the objects a
//! batch's `Paths` name leave the cache of the distribution the batch was created under when
//! the batch FINISHES, exactly those, and the next viewer request for such an object is
//! answered from the origin with the representation the origin holds AT THAT MOMENT, while an
//! object no item of the batch names keeps being served out of the cache.
//!
//! So three things are asserted together on every row, because a client can only verify a
//! cache refresh when all three hold: that the edge really held the earlier representation
//! (the second read is a `Hit from cloudfront` carrying the first read's bytes, although the
//! origin has moved on), that the batch's scope decides what it removes, and that what
//! replaces a removed object is fetched from the origin rather than reconstructed (the third
//! read is a `Miss from cloudfront` carrying bytes the origin only started answering after the
//! first read).
//!
//! The rows differ along what the rule generalises over: the FORM of the item the batch names
//! and whether it names the object the viewer reads — the object's exact path, a trailing `*`
//! over the prefix it sits under, the `/*` that names every object of the distribution, a
//! sibling object's exact path, and a trailing `*` over a prefix the object is not under.
//!
//! The object the rows read is one this emulator itself SERVES — this service's own listing of
//! the account's origin access identities, which the origin answers differently once one more
//! identity exists — so what the viewer reads is a real origin's real current answer rather
//! than a fixture written here. The harness (the router, the request helpers and the element
//! scanner) is [`crate::distribution_lifecycle`]'s, and the viewer leg is the one the edge
//! suites use.

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

use crate::distribution_lifecycle::{
    awaited_deployment, batch_xml, call, create_distribution, create_invalidation,
    get_invalidation, emulator, API_VERSION, HOST, POLL_INTERVAL, READY_DEADLINE,
};

/// The AWS managed cache policy "CachingOptimized", whose default TTL is long enough that a
/// behaviour under it answers a second request for the same object out of the edge cache.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The object every row reads through the edge: this service's own listing of the account's
/// origin access identities, from
/// `smithy_query(query="operation",operation="ListCloudFrontOriginAccessIdentities")`'s
/// `http` binding — a `GET` on this path. Its representation changes the moment one more
/// identity exists, which is how a row states that the origin's object was republished.
const OBJECT_PATH: &str = "/2020-05-31/origin-access-identity/cloudfront";

/// A SIBLING object of the same origin, which no row republishes: the account's distribution
/// listing. The rows whose batch names this one assert that a batch removes what it names and
/// nothing else.
const SIBLING_PATH: &str = "/2020-05-31/distribution";

/// `X-Cache` for an answer the edge cache held, and for one the origin produced.
const HIT: &str = "Hit from cloudfront";
const MISS: &str = "Miss from cloudfront";

/// The status an invalidation batch that has finished reports.
const COMPLETED: &str = "Completed";

/// What one row's batch names, and whether that names the object the viewer reads.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// The row's name, carried into every assertion of it.
    case: &'static str,
    /// The single item the row's `InvalidationBatch` names.
    item: &'static str,
    /// Whether the object the viewer reads is one the item names, so the batch finishing
    /// removes it from the cache.
    removes_the_object: bool,
}

/// The rows: the forms an item takes, spanning both answers to "does it name this object".
///
/// "The path of the object to invalidate" may end in a `*` naming every object under a
/// prefix, so the forms are an exact path and a trailing wildcard at two widths, each in a
/// version that names the object the viewer reads and one that does not.
const ROWS: &[Row] = &[
    Row {
        case: "the object's own exact path",
        item: OBJECT_PATH,
        removes_the_object: true,
    },
    Row {
        case: "a trailing wildcard over the prefix the object sits under",
        item: "/2020-05-31/origin-access-identity/*",
        removes_the_object: true,
    },
    Row {
        case: "the wildcard naming every object of the distribution",
        item: "/*",
        removes_the_object: true,
    },
    Row {
        case: "a sibling object's exact path",
        item: SIBLING_PATH,
        removes_the_object: false,
    },
    Row {
        case: "a trailing wildcard over a prefix the object is not under",
        item: "/2020-05-31/public-key/*",
        removes_the_object: false,
    },
];

/// One answer the viewer read at the distribution's own domain.
#[derive(Debug, Clone)]
struct Viewed {
    status: u16,
    x_cache: String,
    body: String,
}

/// Send one VIEWER request — no AWS credential, addressed to the distribution's own domain,
/// exactly as a browser reaches it — and report what came back.
async fn view(router: &MultiServiceRouter, host: &str, path: &str) -> Viewed {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", host)
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let x_cache = response
        .headers()
        .get("x-cache")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    Viewed {
        status,
        x_cache,
        body,
    }
}

/// A `DistributionConfig` over the one origin this emulator itself serves — this service's own
/// control plane — whose default cache behaviour caches what the origin answers.
fn config_xml(reference: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>primary</Id><DomainName>{HOST}</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId></DefaultCacheBehavior>\
         <Comment>{reference}</Comment><Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// Create one caching distribution over that origin and report `(id, the domain name it
/// published)`, deployed and ready to serve a viewer.
async fn deployed_distribution(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let answer = create_distribution(router, &config_xml(case)).await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected HTTP 201 from CreateDistribution, got {} with {}",
        answer.status, answer.raw
    );
    let id = answer
        .root()
        .text_at("Id")
        .unwrap_or_else(|| panic!("case {case}: the create carries no Id: {}", answer.raw))
        .to_string();
    let domain = answer
        .root()
        .find_text("DomainName")
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the create carries no DomainName: {}",
                answer.raw
            )
        })
        .to_string();
    awaited_deployment(router, case, &id).await;
    (id, domain)
}

/// Republish the object: create one more origin access identity, so the origin's listing of
/// them carries `marker` from here on, and report nothing but that it happened.
///
/// This is the "upload the new body" half of the workflow, done through the origin's own
/// control plane rather than by writing the edge's store.
async fn republished(router: &MultiServiceRouter, case: &str, marker: &str) {
    let answer = call(
        router,
        "POST",
        OBJECT_PATH,
        Some(&format!(
            "<CloudFrontOriginAccessIdentityConfig \
             xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <CallerReference>{marker}</CallerReference>\
             <Comment>{marker}</Comment>\
             </CloudFrontOriginAccessIdentityConfig>"
        )),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected HTTP 201 creating the identity that republishes the object, \
         got {} with {}",
        answer.status, answer.raw
    );
}

/// Submit one batch naming `item` under `distribution_id` and look again until the service
/// reports it [`COMPLETED`] — the CONDITION the rule turns on, never a span of the host's
/// clock — or [`READY_DEADLINE`] passes, which fails the case.
async fn finished_batch(
    router: &MultiServiceRouter,
    case: &str,
    distribution_id: &str,
    item: &str,
) {
    let answer = create_invalidation(
        router,
        distribution_id,
        &batch_xml(&format!("inv-{case}"), &[item]),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected HTTP 201 from CreateInvalidation, got {} with {}",
        answer.status, answer.raw
    );
    let invalidation_id = answer
        .root()
        .find_text("Id")
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the created invalidation carries no Id: {}",
                answer.raw
            )
        })
        .to_string();
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = get_invalidation(router, distribution_id, &invalidation_id).await;
        if read.root().text_at("Status") == Some(COMPLETED) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the batch never reported {COMPLETED}, last answer {}",
            read.raw
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A finished batch removes exactly the objects its items name from the distribution's edge
/// cache, so the next viewer read of a removed object is answered from the origin with the
/// representation the origin holds now, while an object the batch did not name is still
/// answered out of the cache with the copy the edge took earlier.
#[tokio::test]
async fn a_finished_batch_makes_the_edge_serve_the_origins_current_object() {
    for (index, row) in ROWS.iter().enumerate() {
        let Row {
            case,
            item,
            removes_the_object,
        } = *row;
        let router = emulator();
        let (id, domain) = deployed_distribution(&router, case).await;

        // The viewer's first read fills the cache from the origin.
        let first = view(&router, &domain, OBJECT_PATH).await;
        assert_eq!(
            (first.status, first.x_cache.as_str()),
            (200, MISS),
            "case {case}: the first read must reach the origin, got {} with {:?}",
            first.status,
            first.x_cache
        );

        // The object is republished at the ORIGIN, under a value the earlier representation
        // cannot carry.
        let marker = format!("republished-object-{index}");
        assert!(
            !first.body.contains(&marker),
            "case {case}: the first read cannot carry {marker:?} yet, got {:?}",
            first.body
        );
        republished(&router, case, &marker).await;

        // Until something removes it, the cached copy is what every viewer is served — the
        // origin having moved on changes nothing.
        let held = view(&router, &domain, OBJECT_PATH).await;
        assert_eq!(
            (held.status, held.x_cache.as_str()),
            (200, HIT),
            "case {case}: the republished origin must not disturb the held copy, got {} with \
             {:?}",
            held.status,
            held.x_cache
        );
        assert_eq!(
            held.body, first.body,
            "case {case}: a held copy is the bytes the edge took earlier, got {:?}",
            held.body
        );

        // The batch the row names, finished.
        finished_batch(&router, case, &id, item).await;

        let after = view(&router, &domain, OBJECT_PATH).await;
        let expected_cache = if removes_the_object { MISS } else { HIT };
        assert_eq!(
            (after.status, after.x_cache.as_str()),
            (200, expected_cache),
            "case {case}: expected {expected_cache:?} after the batch naming {item:?} \
             finished, got {} with {:?}",
            after.status,
            after.x_cache
        );
        assert_eq!(
            after.body.contains(&marker),
            removes_the_object,
            "case {case}: expected the answer after the batch naming {item:?} to carry \
             {marker:?} = {removes_the_object}, got {:?}",
            after.body
        );
        if !removes_the_object {
            assert_eq!(
                after.body, first.body,
                "case {case}: an object the batch did not name is still the copy the edge \
                 took earlier, got {:?}",
                after.body
            );
        }
    }
}
