// SPDX-License-Identifier: CC0-1.0

//! An EKS Auto Mode `CreateCluster` refused for its node role leaves the cluster plane
//! EXACTLY as it was: the name it asked for is in no reader of that plane, and nothing a
//! later create needs was consumed.
//!
//! RULE: a `CreateCluster` refused for a value that resolves to no resource writes no
//! cluster at all, so the plane a client enumerates holds exactly the clusters whose
//! creates were ACCEPTED — `ListClusters` reports those and only those, on every page of
//! the walk, and the refused name is reported as the absence it is. For an Auto Mode
//! create the value in question is `computeConfig.nodeRoleArn`, "The ARN of the IAM Role
//! EKS will assign to EC2 Managed Instances in your EKS Auto Mode cluster"
//! (`ComputeConfigRequest$nodeRoleArn`): IAM holding no role of that ARN earns HTTP 400
//! `InvalidParameterException` carrying the sentence this service states for that class.
//!
//! Why this is worth pinning beside the suites that assert the refusal itself: those read
//! the refused name back through `DescribeCluster`, which a cluster half-written into the
//! plane's INDEX — listed, counted against the store, but not resolvable by name — would
//! still answer `ResourceNotFoundException` for. A client that enumerates clusters, or one
//! that creates up to the account's limit, sees that half-write and nothing else does. So
//! this suite asserts the plane as a WHOLE, across the readers a client enumerates with,
//! and asserts it after each refused call is REPEATED, which is what accumulates a
//! per-call leak if there is one.
//!
//! The rows, the IAM setup and the refusal's own assertions are the ONE Auto Mode table
//! this crate has (`crate::auto_mode_create_reaches_a_verdict_on_the_first_call`), so the
//! two suites cannot drift apart: whether IAM holds the node role (one it holds, one it
//! held until the role was deleted, one it never held), the path the role sits under, how
//! many node pools the compute capability names, the `authenticationMode` asked for, and
//! whether `bootstrapSelfManagedAddons` is asked for, off, or left out. IAM is mounted
//! beside this service (`crate::wire::emulator_with_identity`) because the refusal is
//! grounded in what IAM holds.
//!
//! Nothing here waits a span out or asserts on elapsed time.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::auto_mode_create_reaches_a_verdict_on_the_first_call::{
    assert_node_role_refusal, auto_mode_request, create_cluster_role, settle_node_role, Held, ROWS,
};
use crate::cluster_lifecycle::{create, describe, list, names_of};
use crate::wire::{emulator_with_identity, error_code};

/// How many times each refused row is CALLED: more than once, so a plane that gained
/// something per call has gained it more than once by the time the plane is read.
const REFUSED_ATTEMPTS: usize = 3;

/// Every cluster name the plane reports, walked in pages of `page_size` (`None` for a walk
/// that names no page size at all) — the reader a client enumerating clusters uses, which
/// a cluster written into the index but not resolvable by name would still report.
async fn listed_names(router: &MultiServiceRouter, page_size: Option<u32>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut parameters: Vec<String> = Vec::new();
        if let Some(size) = page_size {
            parameters.push(format!("maxResults={size}"));
        }
        if let Some(value) = &token {
            parameters.push(format!("nextToken={value}"));
        }
        let answer = list(router, &parameters.join("&")).await;
        assert_eq!(
            answer.status, 200,
            "the cluster plane must be enumerable at page size {page_size:?}, got {answer:?}"
        );
        seen.extend(names_of(&answer));
        pages += 1;
        assert!(
            pages <= ROWS.len() + 1,
            "paging at page size {page_size:?} did not terminate after {pages} pages"
        );
        match answer.body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_owned()),
            None => return seen,
        }
    }
}

/// RULE: see the module docs — the plane holds exactly the clusters whose creates were
/// accepted.
#[tokio::test]
async fn a_refused_auto_mode_create_leaves_the_cluster_plane_unchanged() {
    let router = emulator_with_identity();
    create_cluster_role(&router).await;

    // What the plane reports before any create: nothing, so what it reports afterwards is
    // this session's accepted creates and nothing it came with.
    assert!(
        listed_names(&router, None).await.is_empty(),
        "setup: a fresh plane lists no cluster"
    );

    let mut accepted: BTreeSet<String> = BTreeSet::new();
    for row in ROWS {
        let case = row.case;
        settle_node_role(&router, row).await;

        if row.held == Held::Yes {
            let answer = create(&router, &auto_mode_request(row)).await;
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                (200, ""),
                "case {case:?}: a request breaking no rule must be served, got {answer:?}"
            );
            accepted.insert(row.cluster.to_string());
        } else {
            // The refused arm, CALLED more than once: a plane that gained an entry per
            // call has gained several by the time it is read below.
            for attempt in 1..=REFUSED_ATTEMPTS {
                let answer = create(&router, &auto_mode_request(row)).await;
                assert_node_role_refusal(&format!("{case}, attempt {attempt}"), &answer);
            }
            let read = describe(&router, row.cluster).await;
            assert_eq!(
                (read.status, error_code(&read).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a refused create must store no cluster, got {read:?}"
            );
            assert_eq!(
                read.message(),
                format!("No cluster found for name: {}.", row.cluster),
                "case {case:?}: expected the not-found sentence naming the cluster, got {read:?}"
            );
        }

        // After every row, the plane reports exactly the accepted clusters: a refused
        // create adds nothing, and an accepted one adds itself once.
        let listed = listed_names(&router, None).await;
        let unique: BTreeSet<String> = listed.iter().cloned().collect();
        assert_eq!(
            unique.len(),
            listed.len(),
            "case {case:?}: the plane must report each cluster once, got {listed:?}"
        );
        assert_eq!(
            unique, accepted,
            "case {case:?}: the plane must hold exactly the accepted clusters, got {listed:?}"
        );
    }

    // The table has to hold both arms for the assertions above to mean anything.
    assert!(
        !accepted.is_empty() && accepted.len() < ROWS.len(),
        "the table must hold both an accepted and a refused arm, accepted {accepted:?} \
         of {} rows",
        ROWS.len()
    );

    // And on the paged walk a client with a small page size makes, where a refused name
    // would otherwise be free to sit on a later page. The sizes span both modelled bounds
    // of `ListClustersRequest$maxResults` (range 1 to 100) and the exact count of what the
    // plane holds.
    let count = u32::try_from(accepted.len()).expect("the accepted clusters fit a page size");
    let page_sizes: BTreeSet<u32> = [1, count, 100].into_iter().collect();
    for page_size in page_sizes {
        let listed = listed_names(&router, Some(page_size)).await;
        let unique: BTreeSet<String> = listed.iter().cloned().collect();
        assert_eq!(
            unique.len(),
            listed.len(),
            "case maxResults={page_size}: a name was repeated across pages, got {listed:?}"
        );
        assert_eq!(
            unique, accepted,
            "case maxResults={page_size}: the walk must yield exactly the accepted \
             clusters, got {listed:?}"
        );
    }
}
