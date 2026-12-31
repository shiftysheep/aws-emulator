// SPDX-License-Identifier: CC0-1.0

//! What `CreateCluster` makes of `EncryptionConfig$resources`, the member that names
//! what a cluster's secret encryption covers.
//!
//! Two rules, each asserted over a TABLE rather than one recorded request:
//!
//! * the member has ONE supported value
//!   (`smithy_query(query="shape", shape="com.amazonaws.eks#EncryptionConfig")`:
//!   "the only supported value is `secrets`"), so an entry that names no resource is
//!   stored and reported with that value — the cluster always says what is encrypted;
//! * an entry naming anything else is refused 400 `InvalidParameterException` with the
//!   one fixed sentence this API states for that member, ahead of the rules about the
//!   subnets the control plane would be placed in, and no cluster is left behind.
//!
//! The rows differ along what the rules generalise over: whether `resources` is
//! supplied at all, whether it is supplied empty, the form of the KMS key reference
//! beside it, and which unsupported value is named.

use service_com_amazonaws_eks_awswesleyfrontend::state::UNSUPPORTED_ENCRYPTION_RESOURCE;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, Answer};

const REGION: &str = "us-west-2";

/// A KMS key ARN in the cluster's own Region, one of the two forms `Provider$keyArn`
/// documents ("Amazon Resource Name (ARN) or alias of the KMS key").
fn key_arn() -> String {
    format!("arn:aws:kms:{REGION}:000000000000:key/9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d")
}

/// `CreateCluster` with `encryption_config` on the smallest request this service takes.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    subnet_ids: &[&str],
    encryption_config: serde_json::Value,
) -> Answer {
    let body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": subnet_ids },
        "encryptionConfig": encryption_config,
    });
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

async fn describe(router: &MultiServiceRouter, name: &str) -> Answer {
    call(router, REGION, "GET", &format!("/clusters/{name}"), "").await
}

/// The two subnets, in two Availability Zones, every accepted row below places its
/// control plane in.
const SUBNETS: [&str; 2] = ["subnet-aaaa1111", "subnet-bbbb2222"];

// ---------------------------------------------------------------------------
// RULE: `EncryptionConfig$resources` has one supported value, so an entry that
// names no resource is stored with it — the configuration a cluster answers with and
// reports on a later read always names what is encrypted, whatever the request spelled
// out.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_entry_that_names_no_resource_is_stored_as_encrypting_secrets() {
    let router = emulator();

    let alias_arn = format!("arn:aws:kms:{REGION}:000000000000:alias/eks-secrets");
    let rows: Vec<(&str, serde_json::Value, serde_json::Value)> = vec![
        (
            "resources omitted, a key ARN",
            serde_json::json!([{ "provider": { "keyArn": key_arn() } }]),
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "resources omitted, an alias ARN",
            serde_json::json!([{ "provider": { "keyArn": alias_arn.clone() } }]),
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": alias_arn.clone() },
            }]),
        ),
        (
            "resources omitted, a bare alias name",
            serde_json::json!([{ "provider": { "keyArn": "alias/eks-secrets" } }]),
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": "alias/eks-secrets" },
            }]),
        ),
        (
            "resources supplied empty",
            serde_json::json!([{ "resources": [], "provider": { "keyArn": key_arn() } }]),
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "resources supplied as the one supported value",
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": key_arn() },
            }]),
            serde_json::json!([{
                "resources": ["secrets"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
    ];

    for (index, (case, requested, expected)) in rows.iter().enumerate() {
        let name = format!("enc-default-{index}");
        let created = create(&router, &name, &SUBNETS, requested.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        assert_eq!(
            created.cluster()["encryptionConfig"],
            *expected,
            "case {case:?}: expected {expected:?} from CreateCluster, got {:?}",
            created.cluster()["encryptionConfig"]
        );

        // And the same configuration reads back off the cluster: it is what was
        // STORED, not something the answer dressed up.
        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeCluster, got {described:?}"
        );
        assert_eq!(
            described.cluster()["encryptionConfig"],
            *expected,
            "case {case:?}: expected {expected:?} from DescribeCluster, got {:?}",
            described.cluster()["encryptionConfig"]
        );
    }

    // The control: a create that names NO configuration at all is not given one —
    // the default fills in the resources of a configuration that exists, it does not
    // invent one.
    let body = serde_json::json!({
        "name": "enc-default-none",
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": SUBNETS },
    });
    let created = call(&router, REGION, "POST", "/clusters", &body.to_string()).await;
    assert_eq!(
        created.status, 200,
        "case \"no encryptionConfig at all\": expected 200 from CreateCluster, got {created:?}"
    );
    let described = describe(&router, "enc-default-none").await;
    assert_eq!(
        described.cluster()["encryptionConfig"],
        serde_json::Value::Null,
        "case \"no encryptionConfig at all\": expected no configuration, got {:?}",
        described.cluster()["encryptionConfig"]
    );
}

// ---------------------------------------------------------------------------
// RULE: an `encryptionConfig` naming a resource this API does not encrypt is refused
// 400 `InvalidParameterException` with one fixed sentence that echoes nothing the
// request carried, ahead of the rules about the subnets the control plane would be
// placed in, and nothing is written.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_unsupported_resource_is_refused_with_the_fixed_sentence() {
    let router = emulator();

    // The sentence as Amazon EKS words it, anchored once so a re-wording of the
    // constant the rows are keyed by is caught on the wire text itself.
    assert_eq!(
        UNSUPPORTED_ENCRYPTION_RESOURCE, "Invalid k8s resource for encryption",
        "the unsupported-resource sentence must stay the one Amazon EKS states"
    );

    // The rows differ along WHICH unsupported value is named, how many entries in the
    // list name it, and whether the rest of the request would pass: the last row names
    // a single subnet, which cannot place a control plane in two Availability Zones, so
    // it says this refusal is reached first.
    let rows: Vec<(&str, &[&str], serde_json::Value)> = vec![
        (
            "another Kubernetes resource",
            &SUBNETS,
            serde_json::json!([{
                "resources": ["configmaps"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "a resource that is not a Kubernetes one at all",
            &SUBNETS,
            serde_json::json!([{
                "resources": ["pods"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "the supported value in another casing",
            &SUBNETS,
            serde_json::json!([{
                "resources": ["Secrets"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "the supported value beside an unsupported one",
            &SUBNETS,
            serde_json::json!([{
                "resources": ["secrets", "configmaps"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
        (
            "an unsupported resource with no provider named",
            &SUBNETS,
            serde_json::json!([{ "resources": ["configmaps"] }]),
        ),
        (
            "an unsupported resource beside a subnet list that places no control plane",
            &["subnet-aaaa1111"],
            serde_json::json!([{
                "resources": ["configmaps"],
                "provider": { "keyArn": key_arn() },
            }]),
        ),
    ];

    for (index, (case, subnet_ids, requested)) in rows.iter().enumerate() {
        let name = format!("enc-unsupported-{index}");
        let refused = create(&router, &name, subnet_ids, requested.clone()).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400 from CreateCluster, got {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidParameterException",
            "case {case:?}: expected InvalidParameterException, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            UNSUPPORTED_ENCRYPTION_RESOURCE,
            "case {case:?}: expected the fixed sentence {UNSUPPORTED_ENCRYPTION_RESOURCE:?}, \
             got {:?}",
            refused.message()
        );
        // The sentence quotes nothing the request carried: neither the value it named
        // nor the member path it arrived under.
        for echoed in ["configmaps", "pods", "Secrets", "encryptionConfig", "resources"] {
            assert!(
                !refused.message().contains(echoed),
                "case {case:?}: the sentence must not echo {echoed:?}, got {:?}",
                refused.message()
            );
        }

        // And nothing was written: no cluster is left under that name.
        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused create must leave no cluster, got {described:?}"
        );
    }

    // The same request with the one supported value is still created, which is what
    // says the refusals above were about `resources` alone.
    let accepted = create(
        &router,
        "enc-unsupported-control",
        &SUBNETS,
        serde_json::json!([{
            "resources": ["secrets"],
            "provider": { "keyArn": key_arn() },
        }]),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"the supported value\": expected 200 from CreateCluster, got {accepted:?}"
    );
}
