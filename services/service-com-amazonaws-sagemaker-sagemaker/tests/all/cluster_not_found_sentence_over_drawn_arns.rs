// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a HyperPod cluster-not-found refusal states, asserted over DRAWN cluster
//! ARNs rather than over a handful of written ones.
//!
//! RULE: whichever well-formed `ClusterArn` a request carries, an operation addressed to the
//! cluster RESOURCE answers a cluster this account does not hold with the modelled
//! `ResourceNotFound` (HTTP 400, the only error these operations declare: smithy_query
//! query="operation" operation="DescribeCluster,AttachClusterNodeVolume") carrying the ARN
//! lookup's own fixed sentence — that lookup's class, a colon and a space, then the condition
//! — and the sentence varies with NOTHING the ARN carries: not the partition, not the Region,
//! not the account and not the 12-character cluster id, none of which it echoes. The two
//! refusals that share that one code stay distinct from it: a node REFERENCE that resolves to
//! no node states the node lookup's sentence (whichever half of the reference was
//! unresolvable), and the node-inventory LISTING, whose subject is the nodes rather than the
//! cluster, states the condition alone.
//!
//! Why it matters on the wire: SageMaker reuses the one code `ResourceNotFound` for every
//! missing subject, so a client tells "no such cluster" from "no such node" by the MESSAGE —
//! a substring test for the class, a split on `": "`, or a parse of the class out of the
//! sentence. A refusal whose wording depends on which ARN arrived matches such a test for
//! some clusters and not for others, which is worse than not matching at all: the arm that
//! misses falls through to generic error handling.
//!
//! The rule is an INVARIANT over the whole space the `ClusterArn` pattern admits
//! (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$`), not a list of
//! named shapes, so the cases are DRAWN rather than written: `proptest`'s generator draws the
//! partition, the Region, all twelve account digits and all twelve characters of the cluster
//! id, and each drawn ARN is put to every implemented operation that resolves a cluster
//! identifier. Each case is asserted outside the generator's runner, as the whole round of
//! wire calls it is, so a failure names the ARN that was drawn (and the seed that drew it)
//! rather than being shrunk. The sibling `cluster_lookup_refusal_sentence` suite asserts the
//! same rule on written rows and owns the wording, the request bodies and the assertion this
//! suite draws cases for; what is drawn here is the ARN SPACE. The seed is a constant every
//! assertion names, so a failing draw is reached again by running the test again; nothing is
//! written to disk.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! on the harness the `inference_deployment_lifecycle` suite stands up, and the cluster this
//! account DOES hold comes from the node suites' own fixture, which polls for the CONDITION
//! the clock owes rather than waiting a span out.

use serde_json::json;

use crate::cluster_lookup_refusal_sentence::{
    arn_cluster_sentence, assert_refused, cluster_operations, CLUSTER_NODE_NOT_FOUND,
};
use crate::hyperpod_cluster_node_replacement::in_service_cluster;
use crate::inference_deployment_lifecycle::{str_field, Emulator};

/// The generator's seed, 32 bytes, named by every assertion below so a failure says which
/// draw produced it and the same draw is reached by running the test again.
const SEED: &str = "sagemaker-cluster-not-found-arns";

/// The seed's length is what the generator's ChaCha algorithm takes, so it is held at compile
/// time rather than by an assertion a run has to reach.
const _: () = assert!(SEED.len() == 32);

/// How many ARNs are drawn: enough that the draw reaches well past the points a written
/// table names, and BOUNDED, because each one is put to every operation that resolves a
/// cluster identifier, so a case is a round of wire calls rather than one.
const DRAWN_CASES: usize = 24;

/// The name of the cluster the account DOES hold throughout, so every refusal below is about
/// the ARN that was drawn and not about an empty store.
const HELD: &str = "hyperpod-drawn";

/// The partitions a drawn ARN names, i.e. the `aws[a-z\-]*` token the `ClusterArn` pattern
/// admits: the commercial partition and the isolated ones AWS publishes ARNs for.
const PARTITIONS: [&str; 6] = [
    "aws",
    "aws-cn",
    "aws-us-gov",
    "aws-iso",
    "aws-iso-b",
    "aws-iso-f",
];

/// The Regions a drawn ARN names, from the `[a-z0-9\-]*` token the same pattern admits —
/// commercial, China, GovCloud and a digit-carrying local zone's Region.
const REGIONS: [&str; 6] = [
    "us-east-1",
    "eu-west-1",
    "ap-southeast-2",
    "cn-north-1",
    "us-gov-west-1",
    "us-west-2-lax-1",
];

/// The characters a drawn cluster id is built from, i.e. the `[a-z0-9]` the pattern's
/// `cluster/[a-z0-9]{12}` admits.
const ID_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

/// How many characters that id holds (`[a-z0-9]{12}`).
const ID_LENGTH: usize = 12;

/// How many digits the account holds (`[0-9]{12}`).
const ACCOUNT_DIGITS: usize = 12;

/// The drawn ARNs. Nothing is written to disk — failure persistence is off and a drawn case
/// is the ARN its parts spell.
fn drawn_arns() -> Vec<String> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, SEED.as_bytes()),
    );
    let strategy = (
        0..PARTITIONS.len(),
        0..REGIONS.len(),
        proptest::collection::vec(0u32..10, ACCOUNT_DIGITS),
        proptest::collection::vec(0..ID_ALPHABET.len(), ID_LENGTH),
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (partition, region, digits, id) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {SEED:?}: case {case} could not be drawn: {error}")
                })
                .current();
            let account: String = digits
                .iter()
                .map(|digit| char::from_digit(*digit, 10).expect("a decimal digit"))
                .collect();
            let id: String = id.iter().map(|index| char::from(ID_ALPHABET[*index])).collect();
            format!(
                "arn:{}:sagemaker:{}:{account}:cluster/{id}",
                PARTITIONS[partition], REGIONS[region]
            )
        })
        .collect()
}

/// THE RULE: every drawn ARN that names no cluster of this account is refused the modelled
/// not-found carrying the ARN lookup's own sentence, from every operation addressed to the
/// cluster resource — while the node reader keeps the node lookup's sentence and the
/// node-inventory listing the condition alone.
#[tokio::test]
async fn every_drawn_arn_naming_no_cluster_is_refused_the_same_sentence() {
    let emulator = Emulator::new();
    let (held_arn, _nodes) =
        in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;

    for (index, arn) in drawn_arns().into_iter().enumerate() {
        assert_ne!(
            arn, held_arn,
            "seed {SEED:?}: case {index}: the drawn ARN must name no cluster this account \
             holds, got {arn:?}"
        );
        let case = format!("seed {SEED} case {index} {arn}");
        for (operation, body) in cluster_operations(&arn) {
            assert_refused(
                &emulator,
                &case,
                operation,
                &body,
                arn_cluster_sentence(operation),
            )
            .await;
        }
        // The node READER resolves the whole node REFERENCE, so a drawn ARN under it is the
        // node lookup's sentence rather than the cluster's: that is the distinction a caller
        // reads the two conditions of one request apart by.
        assert_refused(
            &emulator,
            &case,
            "DescribeClusterNode",
            &json!({ "ClusterName": &arn, "NodeId": "i-00000000" }),
            CLUSTER_NODE_NOT_FOUND,
        )
        .await;
    }

    // The cluster the account DOES hold is still served by either form of its identifier, so
    // the refusals above are the drawn identifier failing to resolve and not the lookups
    // refusing everything — and nothing above deleted it.
    for identifier in [HELD.to_string(), held_arn.clone()] {
        let described = emulator
            .ok("DescribeCluster", &json!({ "ClusterName": identifier }))
            .await;
        assert_eq!(
            str_field(&described, "ClusterArn"),
            held_arn,
            "seed {SEED:?}: case the held cluster by {identifier:?}: it must be served, got \
             {described}"
        );
    }
}
