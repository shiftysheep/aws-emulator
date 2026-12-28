// SPDX-License-Identifier: CC0-1.0

//! What ONE discovered-resource read observes of the account it reports.
//!
//! The rule pinned here: **the observation a read of the discovered-resource inventory
//! performs for its own answer covers exactly the resources that read ASKS ABOUT — a read
//! narrowed to resource ids reads those resources alone, and one that narrows by nothing or
//! by a resource name reads the whole type — so what such a read costs does not depend on how
//! many other resources of the type the account holds.** It is the rule the reads about a
//! NAMED resource already follow (`GetResourceConfigHistory`, `BatchGetResourceConfig`
//! observe that resource alone).
//!
//! What a read RECORDED is read back through `GetDiscoveredResourceCounts`, which reports the
//! inventory as it stands and observes nothing itself — so the count after one read is the
//! resources that read observed. Every row runs against an account holding NO configuration
//! recorder, whose discovered-resource inventory is exactly what its reads have observed
//! ("the results consist of resources that Config has discovered"): no recorder's clock owes
//! a pass for such an account, so nothing but the read under test writes the inventory.
//!
//! The rows differ along how the read narrows (one id, several ids, an id of a resource the
//! account does not hold, no narrowing, a resource name) and along the resource type it is
//! about, which is what the rule generalises over. Config, Lambda and Amazon S3 are mounted
//! on one engine, as the bring-up suite beside this one mounts them.

use serde_json::json;

use crate::config_bring_up_converges::{
    Emulator, BUCKET_RESOURCE_TYPE, FUNCTION_RESOURCE_TYPE,
};

/// How many buckets and functions each row's account holds beside the ones its read names.
const HELD: usize = 5;

/// The bucket `index` of the account a row is read over.
fn bucket(index: usize) -> String {
    format!("narrowed-bucket-{index}")
}

/// The function `index` of the account a row is read over.
fn function(index: usize) -> String {
    format!("narrowed-function-{index}")
}

/// An account holding [`HELD`] buckets and [`HELD`] functions, all created through the owning
/// service's own API and none of them through Config, with NO configuration recorder.
async fn account_holding_resources(case: &str) -> Emulator {
    let emulator = Emulator::new();
    for index in 0..HELD {
        emulator.create_bucket(case, &bucket(index)).await;
        let (status, created) = emulator
            .lambda(
                "POST",
                "/2015-03-31/functions",
                Some(&json!({
                    "FunctionName": function(index),
                    // A role of ANOTHER account: what this suite is about is which resources
                    // a read observes, not the execution role Lambda resolves.
                    "Role": "arn:aws:iam::123456789012:role/narrowed-read-subject",
                    "Runtime": "python3.13",
                    "Handler": "lambda_function.lambda_handler",
                    "Code": { "ZipFile": "" },
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: creating {} must succeed, got {status} with {created}",
            function(index)
        );
    }
    emulator
}

/// One discovered-resource read observes the resources it asks about and no others.
#[tokio::test]
async fn a_read_observes_exactly_the_resources_it_asks_about() {
    // (case, resource type, the narrowing the read carries, the ids it must report, how many
    // resources of that type the read must leave recorded)
    let cases: [(&str, &str, serde_json::Value, Vec<String>, i64); 6] = [
        (
            "narrowed to one bucket id",
            BUCKET_RESOURCE_TYPE,
            json!({ "resourceIds": [bucket(2)] }),
            vec![bucket(2)],
            1,
        ),
        (
            "narrowed to two bucket ids",
            BUCKET_RESOURCE_TYPE,
            json!({ "resourceIds": [bucket(0), bucket(4)] }),
            vec![bucket(0), bucket(4)],
            2,
        ),
        (
            "narrowed to an id the account does not hold",
            BUCKET_RESOURCE_TYPE,
            json!({ "resourceIds": ["narrowed-bucket-absent"] }),
            Vec::new(),
            0,
        ),
        (
            "narrowed to one function id",
            FUNCTION_RESOURCE_TYPE,
            json!({ "resourceIds": [function(1)] }),
            vec![function(1)],
            1,
        ),
        (
            "narrowed by nothing",
            BUCKET_RESOURCE_TYPE,
            json!({}),
            (0..HELD).map(bucket).collect(),
            HELD as i64,
        ),
        (
            "narrowed by a resource name",
            BUCKET_RESOURCE_TYPE,
            json!({ "resourceName": bucket(3) }),
            vec![bucket(3)],
            HELD as i64,
        ),
    ];

    for (case, resource_type, narrowing, mut reported, recorded) in cases {
        let emulator = account_holding_resources(case).await;
        let mut request = json!({ "resourceType": resource_type });
        for (member, value) in narrowing.as_object().expect("the narrowing is an object") {
            request[member] = value.clone();
        }

        let mut listed: Vec<String> = emulator
            .discovered(case, &request)
            .await
            .into_iter()
            .map(|(_, resource_id)| resource_id)
            .collect();
        listed.sort();
        reported.sort();
        assert_eq!(
            listed, reported,
            "case {case:?}: expected the read to report {reported:?}, got {listed:?}"
        );

        let counted = emulator.discovered_counts(case, resource_type).await;
        assert_eq!(
            counted, recorded,
            "case {case:?}: expected the read to leave {recorded} resource(s) of \
             {resource_type} recorded, got {counted}"
        );
        // Whatever the read was about, it observed nothing of the OTHER type: a read about
        // one type is not a read of the account.
        let other = if resource_type == BUCKET_RESOURCE_TYPE {
            FUNCTION_RESOURCE_TYPE
        } else {
            BUCKET_RESOURCE_TYPE
        };
        let untouched = emulator.discovered_counts(case, other).await;
        assert_eq!(
            untouched, 0,
            "case {case:?}: a read about {resource_type} must observe no {other}, got \
             {untouched}"
        );
    }
}
