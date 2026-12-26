// SPDX-License-Identifier: CC0-1.0

//! How Amazon MSK answers the PAGE SIZE a listing was asked for, driven end to end
//! over the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`).
//!
//! Every paginated operation of this service binds `MaxResults` to the `maxResults`
//! query parameter, and MSK reads that parameter itself rather than off a shape. Two
//! rules follow, each asserted over a table spanning the listings and the values
//! rather than over one request:
//!
//! 1. A page size a listing will not serve is refused `400 BadRequestException` — the
//!    client-input error every operation of this service declares, this model
//!    declaring no `ValidationException` anywhere — naming the page-size member in
//!    `invalidParameter`, which is the machine-readable half of the refusal, beside
//!    the sentence stating why: the service's generic parameter sentence on the
//!    listings that state nothing about the interval, and the interval its member
//!    declares on the findings listing, which states it. Every value bound to the
//!    member that is not a page size the listing admits reads it — one past either
//!    bound and text that is no page size at all alike — so nothing of the
//!    deserializer's own reading of the value reaches the caller.
//! 2. The two CLUSTER listings apply no interval at all: a page size outside the
//!    modelled `@range` is SERVED, bounded into that interval, so a caller asking for
//!    a larger page than the model's hint allows is answered with results.
//!
//! The sentences and the member are this crate's own, imported rather than spelled
//! twice, so an assertion cannot agree with a constant that is wrong; the interval a
//! message states comes from the member's model through the one rule this service
//! reads a page size by.

use service_com_amazonaws_kafka_kafka::state::{
    page_size_range_message, BAD_REQUEST_MESSAGE, MAX_RESULTS_MEMBER,
};

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The identifier form this service appends to a resource name in an ARN, so a
/// reference to a resource nothing created is well formed in every part.
const ISSUED_IDENTIFIER: &str = "11111111-2222-4333-8444-555555555555-1";

/// The error code MSK declares for bad client input, which every refusal below
/// carries.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// Text the request's own value, or the deserializer's reading of it, would leak into
/// a refusal: the Rust integer reader's wording. No refusal of this service may carry
/// it.
const PARSE_PROSE: &str = "invalid i32";

/// A well-formed cluster reference of this account naming no cluster: a page size is
/// a fact of the REQUEST, so every refusal below is answered before the URI's
/// resources are resolved and needs none of them to exist.
fn cluster_reference() -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-minted/{ISSUED_IDENTIFIER}")
}

/// The same for a configuration, and for an assessment of that cluster.
fn configuration_reference() -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/never-minted/{ISSUED_IDENTIFIER}")
}

fn assessment_reference() -> String {
    format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:assessment/{ISSUED_IDENTIFIER}/\
         22222222-3333-4444-8555-666666666666"
    )
}

/// The clusters a listing reports, by ARN, for an answer a row expects to be served.
fn reported_clusters(reply: &Reply, pointer: &str) -> Vec<String> {
    reply
        .at(pointer)
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["clusterArn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE 1: every listing of this service refuses a page size it will not serve with
/// `400 BadRequestException`, names `maxResults` in `invalidParameter`, and states
/// the sentence its own admission words such a refusal in — the generic parameter
/// sentence, or the interval the member declares where the listing states it.
///
/// The rows differ along the listing (eight of them, bound to five different URI
/// shapes, one with a wider declared interval than the rest) and along the value
/// submitted: past each published bound, far past the maximum, past the member's own
/// integer type, text that is no number at all, and a binding with no value.
#[tokio::test]
async fn a_page_size_a_listing_will_not_serve_is_refused_naming_the_parameter() {
    let emulator = Emulator::new();
    let cluster = pct(&cluster_reference());
    let configuration = pct(&configuration_reference());
    let assessment = pct(&assessment_reference());

    // The sentence each listing's admission words a refusal in, read through this
    // crate's own rule so no bound and no wording is spelled twice. The findings
    // listing's `MaxResults` declares `1..500`, every other listing's `1..100`
    // (`smithy_query(query="operation",operation="<listing>")` -> `MaxResults`).
    let generic = BAD_REQUEST_MESSAGE.to_string();
    let stated = page_size_range_message("1", "500");

    // (the listing, its route, the sentence it states, the page sizes it refuses)
    let listings: Vec<(&str, String, &str, Vec<&str>)> = vec![
        (
            "ListConfigurations",
            "/v1/configurations".to_string(),
            generic.as_str(),
            vec!["0", "101", "100000", "-1", "2147483648", "abc", ""],
        ),
        (
            "ListConfigurationRevisions",
            format!("/v1/configurations/{configuration}/revisions"),
            generic.as_str(),
            vec!["0", "101", "abc"],
        ),
        (
            "ListNodes",
            format!("/v1/clusters/{cluster}/nodes"),
            generic.as_str(),
            vec!["0", "101", "abc"],
        ),
        (
            "ListReplicators",
            "/replication/v1/replicators".to_string(),
            generic.as_str(),
            vec!["0", "101", "100000", "-1", "abc"],
        ),
        (
            "ListVpcConnections",
            "/v1/vpc-connections".to_string(),
            generic.as_str(),
            vec!["0", "101", "abc"],
        ),
        (
            "ListKafkaVersions",
            "/v1/kafka-versions".to_string(),
            generic.as_str(),
            vec!["0", "101", "abc"],
        ),
        (
            "ListClusterOperations",
            format!("/v1/clusters/{cluster}/operations"),
            generic.as_str(),
            vec!["0", "101", "abc"],
        ),
        (
            // The one listing whose refusal STATES the interval, and whose interval
            // is not the one the others declare.
            "ListAssessmentFindings",
            format!("/v1/clusters/{cluster}/assessments/{assessment}/findings"),
            stated.as_str(),
            vec!["0", "501", "100000", "-1", "2147483648", "abc", ""],
        ),
    ];

    for (listing, route, expected, page_sizes) in &listings {
        for page_size in page_sizes {
            let case = format!("{listing} maxResults={page_size:?}");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.error_message()),
                (400, BAD_REQUEST_EXCEPTION, *expected),
                "case {case}: expected 400 {BAD_REQUEST_EXCEPTION} {expected:?}, got {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                Some(MAX_RESULTS_MEMBER),
                "case {case}: expected the refusal to name {MAX_RESULTS_MEMBER} at fault, got {}",
                reply.body
            );
            // The sentence is fixed text, asserted whole above, so nothing the caller
            // submitted reaches it; this is what the sentence may never become — the
            // deserializer's own reading of the value.
            assert!(
                !reply.error_message().contains(PARSE_PROSE),
                "case {case}: the refusal must not state how the value was read, got {:?}",
                reply.error_message()
            );
        }
    }

    // CONTROL: every published bound of the declared interval, and a size inside it,
    // is served by the listings above — so what rule 1 refuses is the page size and
    // not the parameter.
    for (listing, route, served_sizes) in [
        ("ListConfigurations", "/v1/configurations".to_string(), ["1", "100", "50"]),
        (
            "ListKafkaVersions",
            "/v1/kafka-versions".to_string(),
            ["1", "100", "50"],
        ),
        (
            "ListAssessmentFindings",
            format!("/v1/clusters/{cluster}/assessments/{assessment}/findings"),
            ["1", "500", "250"],
        ),
    ] {
        for page_size in served_sizes {
            let case = format!("{listing} maxResults={page_size}");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_ne!(
                reply.error_message(),
                generic.as_str(),
                "case {case}: a page size inside the declared interval must be served, got {} {}",
                reply.status,
                reply.body
            );
            assert_ne!(
                reply.error_message(),
                stated.as_str(),
                "case {case}: a page size inside the declared interval must be served, got {} {}",
                reply.status,
                reply.body
            );
        }
    }
}

/// RULE 2: the cluster listings apply no interval to their page size: a value outside
/// the modelled `@range` is answered `200` with the modelled list — bounded into that
/// interval, so the page is at most the largest the listing pages by and at least one
/// entry — while a value that is no page size at all is refused as rule 1 refuses one.
///
/// The rows differ along the listing (both cluster listings, on their two different
/// routes), along where the value sits relative to the declared interval (far above
/// it, one above it, zero, negative, wider than the member's own integer type) and
/// along what the account holds (no cluster, then three).
#[tokio::test]
async fn the_cluster_listings_serve_a_page_size_outside_the_modelled_interval() {
    let emulator = Emulator::new();
    // (the listing, its route, where its entries are reported)
    let listings = [
        ("ListClusters", "/v1/clusters", "/clusterInfoList"),
        ("ListClustersV2", "/api/v2/clusters", "/clusterInfoList"),
    ];
    let outside = ["101", "100000", "2147483648", "0", "-1"];

    // An account holding NO cluster still answers the modelled body: the list is
    // present and empty rather than absent.
    for (listing, route, pointer) in listings {
        for page_size in outside {
            let case = format!("{listing} maxResults={page_size} with no cluster");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case}: expected the listing to be served, got {} {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.at(pointer).as_array().map(Vec::len),
                Some(0),
                "case {case}: expected an empty list of clusters, got {}",
                reply.body
            );
        }
    }

    // Three clusters, so a bounded page can be told from an unbounded one: a page
    // size above the maximum is bounded to the largest page the listing pages by,
    // which holds all three, and one below the minimum to the smallest page that
    // names anything, which holds one and leaves a token behind.
    let mut created: Vec<String> = Vec::new();
    for name in ["page-size-alpha", "page-size-beta", "page-size-gamma"] {
        created.push(emulator.create_ok(&ClusterRequest::named(name)).await);
    }
    created.sort();

    for (listing, route, pointer) in listings {
        for page_size in ["101", "100000", "2147483648"] {
            let case = format!("{listing} maxResults={page_size} with three clusters");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case}: expected the listing to be served, got {} {}",
                reply.status, reply.body
            );
            let mut reported = reported_clusters(&reply, pointer);
            reported.sort();
            assert_eq!(
                reported, created,
                "case {case}: a page bounded to the largest the listing pages by reports every \
                 cluster, got {}",
                reply.body
            );
        }

        for page_size in ["0", "-1"] {
            let case = format!("{listing} maxResults={page_size} with three clusters");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case}: expected the listing to be served, got {} {}",
                reply.status, reply.body
            );
            assert_eq!(
                reported_clusters(&reply, pointer).len(),
                1,
                "case {case}: a page bounded to the smallest that names anything reports one \
                 cluster, got {}",
                reply.body
            );
            assert!(
                reply.at("/nextToken").is_string(),
                "case {case}: a page that left clusters behind carries a token, got {}",
                reply.body
            );
        }

        // A value that is no page size at all is no page size for these listings
        // either: refused as every other listing refuses one.
        for page_size in ["abc", ""] {
            let case = format!("{listing} maxResults={page_size:?}");
            let reply = emulator
                .call("GET", &format!("{route}?maxResults={page_size}"), None)
                .await;
            assert_eq!(
                (reply.status, reply.error_code(), reply.error_message()),
                (400, BAD_REQUEST_EXCEPTION, BAD_REQUEST_MESSAGE),
                "case {case}: expected 400 {BAD_REQUEST_EXCEPTION} {BAD_REQUEST_MESSAGE:?}, got \
                 {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                Some(MAX_RESULTS_MEMBER),
                "case {case}: expected the refusal to name {MAX_RESULTS_MEMBER} at fault, got {}",
                reply.body
            );
            assert!(
                !reply.error_message().contains(PARSE_PROSE),
                "case {case}: the refusal must not state how the value was read, got {:?}",
                reply.error_message()
            );
        }
    }
}
