// SPDX-License-Identifier: CC0-1.0

//! Which of the two ConnectCampaigns API versions answers a request, with BOTH mounted
//! on one engine.
//!
//! ConnectCampaigns (2021-01-30) and ConnectCampaignsV2 (2024-04-23) are two API
//! versions of one AWS service, and they SHARE everything a router used to resolve a
//! service by: the `aws.auth#sigv4` name `connect-campaigns`, the `arnNamespace`
//! `connect-campaigns`, and the endpoint host family
//! `connect-campaigns.{Region}.{dnsSuffix}`. A service that claimed every request
//! carrying its signing name would claim the other version's traffic too, and a router
//! finding two claimants refuses the request before dispatch with a code no AWS model
//! declares — which would make BOTH versions unreachable.
//!
//! On AWS the two are disambiguated by their restJson1 routes, which are disjoint: every
//! V2 route is `/v2/`-prefixed, every v1 route is unprefixed. Each crate's `can_handle`
//! therefore adds the framework's path-segment conjunct over its own generated,
//! model-derived `ROUTE_PATH_SEGMENTS`.
//!
//! The rules under test, with both versions mounted together:
//!
//! * every route family of each version reaches exactly that version — answered from its
//!   OWN store when the operation is implemented, or with its own scaffold
//!   `NotImplemented` when it is still a stub — and neither of the router's own refusals
//!   (`AmbiguousService`, `UnknownService`) is ever the answer to a request a version
//!   models;
//! * a campaign created through one version belongs to that version alone: the other
//!   version answers its own `ResourceNotFoundException` for that id;
//! * a path neither version models is refused only for want of a claimant.
//!
//! This suite lives in this crate — mounting the other version through its own crate —
//! rather than in the router's one test target, which links every service crate of the
//! workspace and has to stay inside the link budget the merge gate measures; the rule
//! needs these two services and nothing else.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaigns_amazonconnectcampaignservice as v1;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2 as v2;

use super::common::{
    call, error_code, error_shape, onboard_instance, router_with_the_other_api_version, Harness,
};

/// The region every row is signed for.
const REGION: &str = "us-east-1";

/// The Connect instance the V2 rows name. V2 onboarding configures an EXISTING Amazon
/// Connect instance, so the account has to hold one under this id.
const V2_INSTANCE: &str = "instance-1";

/// A well-formed ARN in this service's namespace, percent-encoded so it occupies the
/// single `{arn}` path label the tagging routes bind. The campaign id it names is one
/// neither version's store holds, so the answer is whichever version claimed the route
/// reporting, over its OWN store, that the resource is not there.
const ENCODED_ARN: &str =
    "arn%3Aaws%3Aconnect-campaigns%3Aus-east-1%3A000000000000%3Acampaign%2F000000000000";

/// The same, for a second campaign id neither version's store holds.
const ENCODED_MISSING_ARN: &str =
    "arn%3Aaws%3Aconnect-campaigns%3Aus-east-1%3A000000000000%3Acampaign%2F999999999999";

/// Neither routing refusal may ever be the answer to a request a version models.
const ROUTER_REFUSALS: [&str; 2] = ["AmbiguousService", "UnknownService"];

/// The `InstanceOnboardingJobStatusCode` the v1 version reports for a job that has not
/// finished, read from that crate rather than written out here.
const V1_ONBOARDING_IN_PROGRESS: &str = v1::state::ONBOARDING_STATUS_IN_PROGRESS;

/// A V2 `CreateCampaign` body: `channelSubtypeConfig` is a member only the V2 model has,
/// and v1's own create requires `dialerConfig`/`outboundCallConfig` instead.
fn v2_create() -> Value {
    json!({
        "name": "v2-campaign",
        "connectInstanceId": V2_INSTANCE,
        "channelSubtypeConfig": {
            "telephony": {
                "outboundMode": {"agentless": {}},
                "defaultOutboundConfig": {"connectContactFlowId": "flow-1"}
            }
        }
    })
}

/// A v1 `CreateCampaign` body, with the two members v1 requires.
fn v1_create() -> Value {
    json!({
        "name": "v1-campaign",
        "connectInstanceId": V2_INSTANCE,
        "dialerConfig": {"progressiveDialerConfig": {"bandwidthAllocation": 0.5}},
        "outboundCallConfig": {"connectContactFlowId": "flow-1"}
    })
}

/// What a row expects of the version that claimed it: an error code only that version's
/// own answer carries, a member only its output has, or — for a batch read, whose two
/// output members both versions name alike — the per-id report the claiming version's own
/// store produces for one requested id.
#[derive(Debug)]
enum Expect {
    Error(&'static str),
    Member(&'static str),
    /// The requested campaign id comes back as the ONLY entry of `failedRequests`,
    /// carrying the not-found failure code, with `successfulRequests` empty: the answer of
    /// a store that does not hold that id.
    BatchMissing(&'static str),
    /// An onboarding job the claiming version's own store has only just started. The V2
    /// version onboarded `instance-1` in ITS store before these rows ran and waited that
    /// job out, so a V2 answer to this path would report a FINISHED job — only the v1
    /// store, which holds no record of the instance until this row's call writes one, can
    /// report one in progress.
    JobJustStarted,
}

/// Both versions on one engine, with the Connect instance the V2 rows name onboarded to
/// Campaigns — the fixture waits on the job's reported STATUS, so the create rows below
/// run against an instance V2 has finished onboarding.
async fn given_both_versions() -> Harness {
    let router = router_with_the_other_api_version();
    onboard_instance(&router, REGION, V2_INSTANCE).await;
    router
}

#[tokio::test]
async fn each_api_version_serves_its_own_route_space() {
    let router = given_both_versions().await;

    // One row per modelled route family of each version (sources: the `smithy_query`
    // digests of the two models — 22 v1 operations over `/campaigns`, `/campaigns-state`,
    // `/campaigns-summary`, `/connect-instance/…`, `/tags/{arn}`; 37 V2 operations over
    // the same families under `/v2/`). Asserting WHAT the response carries, not just its
    // status, is what proves exactly one version claimed it: an implemented operation
    // answers from its own store, a stub answers its own `NotImplemented`, and neither
    // router refusal can produce either.
    let rows: [(&str, &str, String, Value, u16, Expect); 14] = [
        // ---- V2: `/v2/`-prefixed ----
        (
            "V2 CreateCampaign",
            "PUT",
            "/v2/campaigns".to_string(),
            v2_create(),
            200,
            Expect::Member("id"),
        ),
        (
            "V2 ListCampaigns",
            "POST",
            "/v2/campaigns-summary".to_string(),
            json!({}),
            200,
            Expect::Member("campaignSummaryList"),
        ),
        (
            "V2 DescribeCampaign for an id no store holds",
            "GET",
            "/v2/campaigns/nosuchcampaign".to_string(),
            Value::Null,
            404,
            Expect::Error("ResourceNotFoundException"),
        ),
        (
            // V2 implements this one, so its answer is its own per-id state report over
            // ITS store, which no router refusal can produce — and the path it sits at is
            // one only the V2 version claims.
            "V2 GetCampaignStateBatch",
            "POST",
            "/v2/campaigns-state".to_string(),
            json!({"campaignIds": ["000000000000"]}),
            200,
            Expect::Member("successfulRequests"),
        ),
        (
            "V2 StartInstanceOnboardingJob",
            "PUT",
            format!("/v2/connect-instance/{V2_INSTANCE}/onboarding"),
            json!({"encryptionConfig": {"enabled": false}}),
            200,
            Expect::Member("connectInstanceOnboardingJobStatus"),
        ),
        (
            "V2 PutOutboundRequestBatch for a campaign no store holds",
            "PUT",
            "/v2/campaigns/nosuchcampaign/outbound-requests".to_string(),
            json!({"outboundRequests": [{
                "clientToken": "token-1",
                "expirationTime": "2099-01-01T00:00:00Z",
                "channelSubtypeParameters": {"telephony": {
                    "destinationPhoneNumber": "+15550100",
                    "attributes": {}
                }}
            }]}),
            404,
            Expect::Error("ResourceNotFoundException"),
        ),
        (
            "V2 ListTagsForResource for a campaign no store holds",
            "GET",
            format!("/v2/tags/{ENCODED_MISSING_ARN}"),
            Value::Null,
            404,
            // The wire code ConnectCampaignsV2 answers a tag operation with, which neither
            // the shared model shape name nor v1's stub can produce.
            Expect::Error("NotFoundException"),
        ),
        // ---- v1: unprefixed ----
        (
            "v1 CreateCampaign",
            "PUT",
            "/campaigns".to_string(),
            v1_create(),
            200,
            Expect::Member("id"),
        ),
        (
            "v1 ListCampaigns",
            "POST",
            "/campaigns-summary".to_string(),
            json!({}),
            200,
            Expect::Member("campaignSummaryList"),
        ),
        (
            "v1 DescribeCampaign for an id no store holds",
            "GET",
            "/campaigns/nosuchcampaign".to_string(),
            Value::Null,
            404,
            Expect::Error("ResourceNotFoundException"),
        ),
        (
            // v1 implements this one, so its answer is its own per-id state report over
            // ITS store: the id named here is one no v1 campaign carries (the v1 create
            // row above mints its own), so it comes back as the single failed request —
            // which neither a router refusal nor the V2 version, whose every route is
            // `/v2/`-prefixed, can produce for this path.
            "v1 GetCampaignStateBatch",
            "POST",
            "/campaigns-state".to_string(),
            json!({"campaignIds": ["000000000000"]}),
            200,
            Expect::BatchMissing("000000000000"),
        ),
        (
            // v1 implements this one too, and its answer comes from ITS own onboarding
            // store: a job it has only just started, where the V2 version — whose own
            // record for this instance settled before these rows ran — would report a
            // finished one.
            "v1 StartInstanceOnboardingJob",
            "PUT",
            format!("/connect-instance/{V2_INSTANCE}/onboarding"),
            json!({"encryptionConfig": {"enabled": false}}),
            200,
            Expect::JobJustStarted,
        ),
        (
            // v1 implements its dial plane, so this answers from ITS store: the id named
            // here is one no v1 campaign carries, so the batch comes back as v1's own
            // run-state not-found. `expirationTime` is the RFC 3339 date-time string the
            // member's `@timestampFormat("date-time")` declares.
            "v1 PutDialRequestBatch",
            "PUT",
            "/campaigns/000000000000/dial-requests".to_string(),
            json!({"dialRequests": [{
                "clientToken": "token-1",
                "phoneNumber": "+15550100",
                "expirationTime": "2099-01-01T00:00:00Z",
                "attributes": {}
            }]}),
            404,
            Expect::Error("ResourceNotFoundException"),
        ),
        (
            // v1 implements its tag plane, so this answers from ITS store: the ARN names a
            // campaign id v1 holds nothing under, and v1's tag plane reports that miss with
            // the wire code the recorded tag refusals of this service carry.
            "v1 ListTagsForResource for a campaign no store holds",
            "GET",
            format!("/tags/{ENCODED_ARN}"),
            Value::Null,
            404,
            Expect::Error("NotFoundException"),
        ),
    ];

    for (case, method, uri, body, expected_status, expected) in rows {
        let (status, payload) = call(&router, REGION, method, &uri, &body).await;
        let code = error_code(&payload);
        let shape = error_shape(&payload);
        for refusal in ROUTER_REFUSALS {
            assert_ne!(
                code, refusal,
                "case {case:?}: {uri} must be claimed by exactly one API version, got the \
                 router's {refusal}: {status} {payload}"
            );
        }
        match expected {
            // The SHAPE name, compared exactly: `ResourceNotFoundException` ends with
            // `NotFoundException`, so a suffix test could not tell V2's own tag-plane
            // refusal from the campaign-plane one, which is the discrimination these rows
            // rest on.
            Expect::Error(expected_code) => assert!(
                status == expected_status && shape == expected_code,
                "case {case:?}: expected HTTP {expected_status} {expected_code} from the one \
                 version that owns {uri}, got {status} {code}: {payload}"
            ),
            Expect::Member(member) => {
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status} from the one version that \
                     owns {uri}, got {status} {payload}"
                );
                assert!(
                    payload.get(member).is_some(),
                    "case {case:?}: expected the claiming version's {member} in the response, \
                     got {payload}"
                );
            }
            Expect::BatchMissing(id) => {
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status} from the one version that \
                     owns {uri}, got {status} {payload}"
                );
                let failed = payload
                    .get("failedRequests")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let reported: Vec<(&str, &str)> = failed
                    .iter()
                    .map(|entry| {
                        (
                            entry["campaignId"].as_str().unwrap_or_default(),
                            entry["failureCode"].as_str().unwrap_or_default(),
                        )
                    })
                    .collect();
                assert_eq!(
                    reported,
                    vec![(id, "ResourceNotFound")],
                    "case {case:?}: expected the claiming version's store to report the \
                     requested id as its one failed request, got {payload}"
                );
                assert_eq!(
                    payload
                        .get("successfulRequests")
                        .and_then(Value::as_array)
                        .map_or(usize::MAX, Vec::len),
                    0,
                    "case {case:?}: expected no state to be reported for an id that version's \
                     store does not hold, got {payload}"
                );
            }
            Expect::JobJustStarted => {
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status} from the one version that \
                     owns {uri}, got {status} {payload}"
                );
                assert_eq!(
                    payload
                        .pointer("/connectInstanceOnboardingJobStatus/status")
                        .and_then(Value::as_str),
                    Some(V1_ONBOARDING_IN_PROGRESS),
                    "case {case:?}: expected the claiming version's own store to report a job \
                     it has only just started, got {payload}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_campaign_created_through_one_version_belongs_to_that_version_alone() {
    let router = given_both_versions().await;

    // Create through V2, with a member only the V2 model carries.
    let (status, created) = call(&router, REGION, "PUT", "/v2/campaigns", &v2_create()).await;
    assert_eq!(
        status, 200,
        "V2 CreateCampaign: expected 200, got {status} {created}"
    );
    let v2_id = created["id"]
        .as_str()
        .expect("V2 CreateCampaign returns the minted id")
        .to_string();

    // The V2 reader serves it, and reports the V2-only member back.
    let (status, read) = call(
        &router,
        REGION,
        "GET",
        &format!("/v2/campaigns/{v2_id}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (status, read.pointer("/campaign/channelSubtypeConfig").is_some()),
        (200, true),
        "case \"V2 DescribeCampaign of a V2 campaign\": the V2 version must serve its own \
         campaign, got {status} {read}"
    );

    // The same id on v1's route reaches v1, whose own store has no such campaign: v1's
    // modelled 404, not a router refusal and not V2's answer.
    let (status, refused) = call(
        &router,
        REGION,
        "GET",
        &format!("/campaigns/{v2_id}"),
        &Value::Null,
    )
    .await;
    assert!(
        status == 404 && error_shape(&refused) == "ResourceNotFoundException",
        "case \"v1 DescribeCampaign of a V2 campaign id\": expected v1's own 404, got {status} \
         {}: {refused}",
        error_code(&refused)
    );

    // And symmetrically: a v1 campaign is unknown to V2.
    let (status, created) = call(&router, REGION, "PUT", "/campaigns", &v1_create()).await;
    assert_eq!(
        status, 200,
        "v1 CreateCampaign: expected 200, got {status} {created}"
    );
    let v1_id = created["id"]
        .as_str()
        .expect("v1 CreateCampaign returns the minted id")
        .to_string();
    let (status, read) = call(
        &router,
        REGION,
        "GET",
        &format!("/campaigns/{v1_id}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (status, read.pointer("/campaign/dialerConfig").is_some()),
        (200, true),
        "case \"v1 DescribeCampaign of a v1 campaign\": the v1 version must serve its own \
         campaign, got {status} {read}"
    );
    let (status, refused) = call(
        &router,
        REGION,
        "GET",
        &format!("/v2/campaigns/{v1_id}"),
        &Value::Null,
    )
    .await;
    assert!(
        status == 404 && error_shape(&refused) == "ResourceNotFoundException",
        "case \"V2 DescribeCampaign of a v1 campaign id\": expected V2's own 404, got {status} \
         {}: {refused}",
        error_code(&refused)
    );
}

#[tokio::test]
async fn a_path_neither_version_models_is_refused_only_for_want_of_a_claimant() {
    let router = router_with_the_other_api_version();

    // The claim is exact segment equality, so a near miss of either version's space is
    // claimed by neither — and THAT is the only reason routing may fail.
    for (case, uri) in [
        ("a third API version's prefix", "/v3/campaigns"),
        ("a longer segment the V2 prefix starts", "/v22/campaigns"),
        ("a segment that merely contains a modelled one", "/my-campaigns"),
    ] {
        let (status, payload) = call(&router, REGION, "PUT", uri, &v2_create()).await;
        let code = error_code(&payload);
        assert_ne!(
            code, "AmbiguousService",
            "case {case:?}: an unmodelled path must not be reported as contended, got {status} \
             {payload}"
        );
        assert!(
            status == 404 && code == "UnknownService",
            "case {case:?}: expected the router's no-claimant refusal for a path neither version \
             models, got {status} {code}: {payload}"
        );
    }
}

/// The premise both `can_handle` seams rest on, read from the generated, model-derived
/// constants: each version publishes the first segments its restJson1 operations bind,
/// the two sets share nothing — which is what lets the path conjunct separate two
/// services that share a signing name — and neither claims the root path.
#[test]
fn the_two_path_spaces_the_claim_rests_on_are_disjoint() {
    let first = v1::ROUTE_PATH_SEGMENTS;
    let second = v2::ROUTE_PATH_SEGMENTS;
    assert_eq!(
        v1::ROUTE_KEY,
        v2::ROUTE_KEY,
        "the two API versions are expected to SHARE one signing name; that is why the path \
         conjunct exists"
    );
    assert!(
        !first.is_empty() && !second.is_empty(),
        "each version must publish the first segments its routes bind: v1 {first:?}, V2 {second:?}"
    );
    for segment in second {
        assert!(
            !first.contains(segment),
            "the two versions' path spaces must be disjoint, but both claim {segment:?}: \
             v1 {first:?}, V2 {second:?}"
        );
    }
    assert!(
        !first.contains(&emulator_server::ROOT_PATH_SEGMENT)
            && !second.contains(&emulator_server::ROOT_PATH_SEGMENT),
        "neither restJson1 version binds the root path, so neither may claim it: v1 {first:?}, \
         V2 {second:?}"
    );
}
