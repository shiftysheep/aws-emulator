// SPDX-License-Identifier: CC0-1.0

//! What an idempotency token CLAIMS, and what the service answers a request that bears a token
//! another request already spent — driven end to end over the wire the service speaks,
//! `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: a `ClientToken` is idempotent only for the REQUEST it was first given
//! with. A later call carrying that token with the same parameters is answered with what the
//! first one did and nothing is stored; a later call carrying it with ANY different parameter
//! is not that request at all, and is refused HTTP 400 `IdempotentParameterMismatch` — in the
//! sentence the ANSWERING operation's own surface words that class with — rather than being
//! answered with the first request's resource or performing the work a second time.
//!
//! The comparison covers every member of the request that decides what it does, so each row
//! below differs from the first request in ANOTHER member: a size, a type, a flag, a source
//! resource, a scoping list's entries, a tag set. The rows also span the SURFACES the sentence
//! is a fact of — the volume copy, the older volume create, the Reachability Analyzer start and
//! the secondary network actions, the last of which names the request's own token in its
//! message — so neither one recorded call nor one operation is the specification.
//!
//! What a token names when the request IS identical is covered beside each slice's own suite
//! (`super::secondary_networks`, `super::network_insights_analyses`); the rows here assert it
//! again only where a conflict row would otherwise be indistinguishable from a token that was
//! never honoured at all.

use ec2::ops::types::SECONDARY_NETWORK_TYPE_VALUES;
use ec2::state::{
    COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE, IDEMPOTENT_PARAMETER_MISMATCH,
    IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE, NETWORK_INSIGHTS_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
    RESOURCE_TYPE_NETWORK_INSIGHTS_ANALYSIS, SECONDARY_NETWORK_CLIENT_TOKEN_MISMATCH_PREFIX,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::wire::{param, Param};

/// The Region every call here is signed for. Nothing in the rule depends on it: whether two
/// requests are the same request, and how a conflict between them is worded, are facts of the
/// operation rather than of the Region.
const REGION: &str = "us-west-2";

/// The HTTP status EC2 answers an idempotency conflict with.
const CONFLICT_STATUS: u16 = 400;

/// One call signed for [`REGION`].
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert that `action` refused `params` as an idempotency conflict worded `message`, and
/// answer the body it refused with.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    message: &str,
) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, CONFLICT_STATUS,
        "case {case:?}: expected HTTP {CONFLICT_STATUS} from {action}, got {status} with body \
         {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, IDEMPOTENT_PARAMETER_MISMATCH,
        "case {case:?}: expected the code {IDEMPOTENT_PARAMETER_MISMATCH:?} from {action}, got \
         {code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?} from {action}, got {answered:?}"
    );
    body
}

/// `(name, value)` form fields, as the harness takes them.
fn params(fields: &[(&str, &str)]) -> Vec<Param> {
    fields
        .iter()
        .map(|(name, value)| param(name, value))
        .collect()
}

/// The `TagSpecifications` form fields that tag the resource an action creates.
fn tagging(resource_type: &str, key: &str, value: &str) -> Vec<Param> {
    vec![
        param("TagSpecification.1.ResourceType", resource_type),
        param("TagSpecification.1.Tag.1.Key", key),
        param("TagSpecification.1.Tag.1.Value", value),
    ]
}

// ---------------------------------------------------------------------------
// The EBS volume surface: one token map, two minting operations
// ---------------------------------------------------------------------------

/// The Availability Zone the volumes below are created in, read off the Region's own zone table
/// rather than written out here.
fn a_zone() -> String {
    ec2::state::availability_zones_in_region(REGION)[0]
        .zone_name
        .clone()
}

/// One `CreateVolume` call with `extra` beside the zone, as the volume id it minted.
async fn create_volume(case: &str, router: &MultiServiceRouter, extra: &[(&str, &str)]) -> String {
    let mut fields = vec![param("AvailabilityZone", &a_zone())];
    fields.extend(params(extra));
    let body = ok(case, router, "CreateVolume", &fields).await;
    element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: a created volume must report its id, got {body}"))
}

/// Every volume id the account holds, through the operation that reports the store.
async fn volume_ids(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(case, router, "DescribeVolumes", &[]).await;
    elements(&body, "volumeId")
}

/// A `CopyVolumes` call for `source` under `client_token`, with `extra` on top.
fn copy_params(client_token: &str, source: &str, extra: Vec<Param>) -> Vec<Param> {
    let mut fields = vec![
        param("ClientToken", client_token),
        param("SourceVolumeId", source),
    ];
    fields.extend(extra);
    fields
}

/// A volume COPY replayed under its token with any different parameter is refused in the
/// sentence the copy words that class with, and no second copy is made — while the identical
/// replay of the same token keeps answering the copy it made.
///
/// The rows differ in WHICH member the second request changed: the size it asks for, the type
/// it asks for, the performance it provisions, whether it encrypts, which volume it copies and
/// which tags it assigns.
#[tokio::test]
async fn a_volume_copy_replayed_with_other_parameters_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let source = create_volume("the copied volume", &router, &[("Size", "8")]).await;
    let other_source = create_volume("another volume to copy", &router, &[("Size", "8")]).await;

    // Each row's own token, so one row's conflict cannot be another row's replay. The extras
    // are what the SECOND request adds or changes.
    let rows: Vec<(&str, Vec<Param>, Vec<Param>)> = vec![
        (
            "a copy of another size under the token of the first",
            Vec::new(),
            params(&[("Size", "16")]),
        ),
        (
            "a copy of another volume type",
            Vec::new(),
            params(&[("VolumeType", "gp3")]),
        ),
        (
            "a copy provisioning more IOPS",
            params(&[("VolumeType", "gp3")]),
            params(&[("VolumeType", "gp3"), ("Iops", "4000")]),
        ),
        (
            "a copy provisioning more throughput",
            params(&[("VolumeType", "gp3")]),
            params(&[("VolumeType", "gp3"), ("Throughput", "250")]),
        ),
        (
            "a copy the first request did not encrypt",
            Vec::new(),
            params(&[("Encrypted", "true")]),
        ),
        (
            "a copy carrying a tag the first request did not assign",
            Vec::new(),
            tagging(ec2::state::VOLUME_TAGGABLE_RESOURCE, "Name", "second"),
        ),
    ];

    for (index, (case, first, changed)) in rows.into_iter().enumerate() {
        let token = format!("copy-token-{index}");
        let body = ok(
            case,
            &router,
            "CopyVolumes",
            &copy_params(&token, &source, first.clone()),
        )
        .await;
        let copied = element(&body, "volumeId")
            .unwrap_or_else(|| panic!("case {case:?}: a copy must report its id, got {body}"));

        // The SAME request under the same token is the replay it claims to be, so what the row
        // asserts below is about the DIFFERENT request rather than about the token being seen
        // twice.
        let body = ok(
            case,
            &router,
            "CopyVolumes",
            &copy_params(&token, &source, first),
        )
        .await;
        assert_eq!(
            element(&body, "volumeId").as_deref(),
            Some(copied.as_str()),
            "case {case:?}: an identical replay answers the copy the token made, got {body}"
        );

        let held = volume_ids(case, &router).await;
        refused(
            case,
            &router,
            "CopyVolumes",
            &copy_params(&token, &source, changed),
            COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
        )
        .await;
        assert_eq!(
            volume_ids(case, &router).await,
            held,
            "case {case:?}: a refused copy stores no volume"
        );
    }

    // The SOURCE is a member of the request like any other: the same token naming another
    // volume to copy is another request.
    let case = "a copy of another volume under a spent token";
    let token = "copy-token-source";
    ok(
        case,
        &router,
        "CopyVolumes",
        &copy_params(token, &source, Vec::new()),
    )
    .await;
    let held = volume_ids(case, &router).await;
    refused(
        case,
        &router,
        "CopyVolumes",
        &copy_params(token, &other_source, Vec::new()),
        COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
    )
    .await;
    assert_eq!(
        volume_ids(case, &router).await,
        held,
        "case {case:?}: a refused copy stores no volume"
    );
}

/// Both operations that mint an EBS volume share ONE token map, so a token spent on either is
/// judged against the volume it minted — and the SENTENCE a conflict is worded with is the
/// answering operation's: the copy words it its own way, the older create words it the way EC2
/// words the class on its resource creates.
///
/// The rows differ in what the second request changed: which snapshot the volume restores,
/// whether it restores one at all, and which OPERATION is replaying the token.
#[tokio::test]
async fn one_volume_token_is_judged_across_both_minting_operations() {
    let (router, _engine) = super::ec2_query::emulator();
    let source = create_volume("the snapshotted volume", &router, &[("Size", "8")]).await;

    // Two snapshots of one volume: a create that restores either is a different request, and
    // the ids are the store's own rather than written out here.
    let mut snapshots = Vec::new();
    for index in 0..2 {
        let case = format!("snapshot {index}");
        let body = ok(
            &case,
            &router,
            "CreateSnapshot",
            &[param("VolumeId", &source)],
        )
        .await;
        snapshots.push(
            element(&body, "snapshotId")
                .unwrap_or_else(|| panic!("case {case:?}: a snapshot must report its id")),
        );
    }

    let zone = a_zone();
    let rows: Vec<(&str, Vec<Param>, Vec<Param>)> = vec![
        (
            "a create restoring another snapshot under a spent token",
            params(&[("AvailabilityZone", &zone), ("SnapshotId", &snapshots[0])]),
            params(&[("AvailabilityZone", &zone), ("SnapshotId", &snapshots[1])]),
        ),
        (
            "a create restoring a snapshot where the first created an empty volume",
            params(&[("AvailabilityZone", &zone), ("Size", "8")]),
            params(&[
                ("AvailabilityZone", &zone),
                ("Size", "8"),
                ("SnapshotId", &snapshots[0]),
            ]),
        ),
    ];

    for (index, (case, first, changed)) in rows.into_iter().enumerate() {
        let token = format!("create-token-{index}");
        let mut tokened = vec![param("ClientToken", &token)];
        tokened.extend(first);
        ok(case, &router, "CreateVolume", &tokened).await;

        let mut tokened = vec![param("ClientToken", &token)];
        tokened.extend(changed);
        let held = volume_ids(case, &router).await;
        refused(
            case,
            &router,
            "CreateVolume",
            &tokened,
            IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
        )
        .await;
        assert_eq!(
            volume_ids(case, &router).await,
            held,
            "case {case:?}: a refused create stores no volume"
        );
    }

    // Across the two operations: a token spent on a create names no copy, so the copy refuses
    // it — in the copy's own sentence, which is NOT the one the create answers.
    let case = "a copy replaying the token a create spent";
    let token = "shared-token";
    ok(
        case,
        &router,
        "CreateVolume",
        &params(&[
            ("ClientToken", token),
            ("AvailabilityZone", &zone),
            ("Size", "8"),
        ]),
    )
    .await;
    let held = volume_ids(case, &router).await;
    let body = refused(
        case,
        &router,
        "CopyVolumes",
        &copy_params(token, &source, Vec::new()),
        COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
    )
    .await;
    assert_ne!(
        error_message(&body),
        IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
        "case {case:?}: the copy words the class its own way, got {body}"
    );
    assert_eq!(
        volume_ids(case, &router).await,
        held,
        "case {case:?}: a refused copy stores no volume"
    );
}

// ---------------------------------------------------------------------------
// The Reachability Analyzer surface
// ---------------------------------------------------------------------------

/// One `CreateNetworkInsightsPath` of the account, as its id.
async fn create_path(router: &MultiServiceRouter, client_token: &str, source: &str) -> String {
    let body = ok(
        client_token,
        router,
        "CreateNetworkInsightsPath",
        &params(&[
            ("ClientToken", client_token),
            ("Source", source),
            ("Destination", "i-0123456789abcdef0"),
            ("Protocol", "tcp"),
        ]),
    )
    .await;
    element(&body, "networkInsightsPathId")
        .unwrap_or_else(|| panic!("a created path must report its id, got {body}"))
}

/// Every analysis id the account holds, through the operation that reports the store.
async fn analysis_ids(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(case, router, "DescribeNetworkInsightsAnalyses", &[]).await;
    elements(&body, "networkInsightsAnalysisId")
}

/// A path analysis replayed under its token with any different parameter is refused in the
/// sentence that surface words the class with, and no second analysis is started.
///
/// The rows differ in WHICH member the second request changed: the path it analyses, the
/// accounts the path may traverse, the ARNs it must traverse, the ARNs it must ignore, and the
/// tags it assigns — the members beyond the path id that the first request's own answer carries.
#[tokio::test]
async fn a_path_analysis_replayed_with_other_parameters_is_refused() {
    let (router, engine) = super::ec2_query::emulator();
    // The ends the paths below name have to resolve, so the account holds a resource under
    // each of them (`super::path_endpoint_estate` owns that estate).
    super::path_endpoint_estate::hold_path_endpoints(&router, &engine, REGION).await;
    let path = create_path(&router, "path-one", "igw-0123456789abcdef0").await;
    let other_path = create_path(&router, "path-two", "i-0fedcba9876543210").await;

    let account = ::engine::emulator_account_id().to_string();
    let an_arn = format!("arn:aws:ec2:{REGION}:{account}:instance/i-0123456789abcdef0");
    let another_arn = format!("arn:aws:ec2:{REGION}:{account}:instance/i-0fedcba9876543210");

    let rows: Vec<(&str, Vec<Param>, Vec<Param>)> = vec![
        (
            "a start naming another path",
            vec![param("NetworkInsightsPathId", &path)],
            vec![param("NetworkInsightsPathId", &other_path)],
        ),
        (
            "a start scoped to an account the first did not name",
            vec![param("NetworkInsightsPathId", &path)],
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.extend(indexed("AdditionalAccount", &["111122223333"]));
                fields
            },
        ),
        (
            "a start scoped to another account than the first",
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.extend(indexed("AdditionalAccount", &["111122223333"]));
                fields
            },
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.extend(indexed("AdditionalAccount", &["444455556666"]));
                fields
            },
        ),
        (
            "a start that must traverse another resource",
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.push(param("FilterInArn.1", &an_arn));
                fields
            },
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.push(param("FilterInArn.1", &another_arn));
                fields
            },
        ),
        (
            "a start that must ignore a resource the first did not",
            vec![param("NetworkInsightsPathId", &path)],
            vec![
                param("NetworkInsightsPathId", &path),
                param("FilterOutArn.1", &an_arn),
            ],
        ),
        (
            "a start assigning another tag",
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.extend(tagging(
                    RESOURCE_TYPE_NETWORK_INSIGHTS_ANALYSIS,
                    "Name",
                    "first",
                ));
                fields
            },
            {
                let mut fields = vec![param("NetworkInsightsPathId", &path)];
                fields.extend(tagging(
                    RESOURCE_TYPE_NETWORK_INSIGHTS_ANALYSIS,
                    "Name",
                    "second",
                ));
                fields
            },
        ),
    ];

    for (index, (case, first, changed)) in rows.into_iter().enumerate() {
        let token = format!("analysis-token-{index}");
        let tokened = |fields: &[Param]| {
            let mut all = vec![param("ClientToken", &token)];
            all.extend(fields.iter().cloned());
            all
        };
        let body = ok(
            case,
            &router,
            "StartNetworkInsightsAnalysis",
            &tokened(&first),
        )
        .await;
        let started = element(&body, "networkInsightsAnalysisId")
            .unwrap_or_else(|| panic!("case {case:?}: a start must report its id, got {body}"));

        // The same request under the same token is the replay it claims to be.
        let body = ok(
            case,
            &router,
            "StartNetworkInsightsAnalysis",
            &tokened(&first),
        )
        .await;
        assert_eq!(
            element(&body, "networkInsightsAnalysisId").as_deref(),
            Some(started.as_str()),
            "case {case:?}: an identical replay answers the analysis the token started, got {body}"
        );

        let held = analysis_ids(case, &router).await;
        refused(
            case,
            &router,
            "StartNetworkInsightsAnalysis",
            &tokened(&changed),
            NETWORK_INSIGHTS_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
        )
        .await;
        assert_eq!(
            analysis_ids(case, &router).await,
            held,
            "case {case:?}: a refused start stores no analysis"
        );
    }
}

// ---------------------------------------------------------------------------
// The secondary network surface: the sentence names the request's own token
// ---------------------------------------------------------------------------

/// The network type every row that does not vary it is created with: the first value of the
/// modelled `SecondaryNetworkType` enum (`smithy_query(query="shape",
/// shape="SecondaryNetworkType")`, re-exported as [`SECONDARY_NETWORK_TYPE_VALUES`]).
fn a_network_type() -> &'static str {
    SECONDARY_NETWORK_TYPE_VALUES
        .first()
        .expect("the modelled SecondaryNetworkType enum has at least one value")
}

/// A `CreateSecondaryNetwork` call for `cidr_block` under `client_token`.
fn network_params(client_token: &str, cidr_block: &str) -> Vec<Param> {
    params(&[
        ("ClientToken", client_token),
        ("Ipv4CidrBlock", cidr_block),
        ("NetworkType", a_network_type()),
    ])
}

/// The secondary network actions word an idempotency conflict by naming the TOKEN the request
/// carried: the fixed text of the class, then that request's own token — so the message varies
/// with the request rather than carrying any one run's value.
///
/// The rows differ in the token's own form and in which member the second request changed, and
/// cover both actions of the resource that read a token: the create and the delete.
#[tokio::test]
async fn a_secondary_network_conflict_names_the_token_the_request_carried() {
    let (router, _engine) = super::ec2_query::emulator();

    for (index, token) in [
        "network-token",
        "a",
        "token.with-punctuation_and~tilde",
        "tōken-with-non-ascii",
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("a create replayed under ClientToken={token:?}");
        let block = format!("10.{index}.0.0/16");
        let other_block = format!("10.{}.0.0/16", index + 100);
        ok(
            &case,
            &router,
            "CreateSecondaryNetwork",
            &network_params(token, &block),
        )
        .await;
        let expected = format!("{SECONDARY_NETWORK_CLIENT_TOKEN_MISMATCH_PREFIX}{token}");
        let body = refused(
            &case,
            &router,
            "CreateSecondaryNetwork",
            &network_params(token, &other_block),
            &expected,
        )
        .await;
        assert!(
            elements(&body, "secondaryNetworkId").is_empty(),
            "case {case:?}: a refused create reports no network, got {body}"
        );
        assert_ne!(
            error_message(&body),
            IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
            "case {case:?}: this surface words the class its own way, got {body}"
        );
    }

    // The DELETE reads a token of its own, and words a conflict the same way: a token that
    // named one network's deletion, replayed naming another network, is another request.
    let case = "a delete replayed naming another network";
    let first = ok(
        case,
        &router,
        "CreateSecondaryNetwork",
        &params(&[
            ("Ipv4CidrBlock", "172.16.0.0/16"),
            ("NetworkType", a_network_type()),
        ]),
    )
    .await;
    let second = ok(
        case,
        &router,
        "CreateSecondaryNetwork",
        &params(&[
            ("Ipv4CidrBlock", "172.17.0.0/16"),
            ("NetworkType", a_network_type()),
        ]),
    )
    .await;
    let first_id = element(&first, "secondaryNetworkId")
        .unwrap_or_else(|| panic!("case {case:?}: a created network reports its id, got {first}"));
    let second_id = element(&second, "secondaryNetworkId")
        .unwrap_or_else(|| panic!("case {case:?}: a created network reports its id, got {second}"));

    let token = "delete-token";
    ok(
        case,
        &router,
        "DeleteSecondaryNetwork",
        &params(&[("SecondaryNetworkId", &first_id), ("ClientToken", token)]),
    )
    .await;
    let expected = format!("{SECONDARY_NETWORK_CLIENT_TOKEN_MISMATCH_PREFIX}{token}");
    refused(
        case,
        &router,
        "DeleteSecondaryNetwork",
        &params(&[("SecondaryNetworkId", &second_id), ("ClientToken", token)]),
        &expected,
    )
    .await;

    // The network the refused delete named is untouched: a later delete of it, under its own
    // token, is accepted.
    ok(
        "the network a refused delete named",
        &router,
        "DeleteSecondaryNetwork",
        &params(&[
            ("SecondaryNetworkId", &second_id),
            ("ClientToken", "another-delete-token"),
        ]),
    )
    .await;
}
