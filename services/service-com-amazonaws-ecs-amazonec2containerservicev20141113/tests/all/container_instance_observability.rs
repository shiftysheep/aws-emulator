// SPDX-License-Identifier: CC0-1.0

//! The capacity a cluster holds is observable through EVERY reader that reports it, driven
//! end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rule under test
//!
//! > A container instance registered into a cluster is reported by every reader of that
//! > cluster at the same instant: `Cluster$registeredContainerInstancesCount` counts it,
//! > `ListContainerInstances` answers with its ARN, and an attribute `PutAttributes` applies
//! > to that ARN is reported back by `ListAttributes` — the three read ONE store, so what a
//! > caller discovers through one of them is a handle the other two agree about.
//!
//! What the model says, member by member:
//!
//! * `Cluster$registeredContainerInstancesCount`: "The number of container instances
//!   registered into the cluster. This includes container instances in both ACTIVE and
//!   DRAINING status."
//! * `ListContainerInstances`: "Returns a list of container instances in a specified
//!   cluster", answering with `containerInstanceArns`.
//! * `PutAttributes`: "Create or update an attribute on an Amazon ECS resource. If the
//!   attribute doesn't exist, it's created. If the attribute exists, its value is replaced
//!   with the specified value."
//! * `ListAttributes`: "When you specify a target type and cluster, ListAttributes returns a
//!   list of attribute objects, one for each attribute on each resource."
//!
//! # What the rows span
//!
//! The table differs along what the rule generalises over: HOW MANY instances the cluster
//! holds (none, one, several), how many attributes each of them is given, and whether an
//! attribute carries a value at all — `PutAttributes` takes an `Attribute` whose `value` is
//! optional. Every row then writes one of its attributes a second time with another value, so
//! the replacement half of the write's own sentence is read back too.
//!
//! The empty row is the control the counting rule needs: a cluster nothing registered into is
//! reported with nothing by all three readers, so a row that reports capacity is reporting
//! what was registered rather than a constant.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{count, create_cluster, list, ok, register_instance, service};
// The attribute listing's own reader, shared with the suite that owns `ListAttributes`:
// one reduction of a listed attribute to the (target, name, value) a client keys on.
use crate::list_attributes::{list_attributes, Listed};

/// One row: the case, the cluster its agents register into, the EC2 instance ids those
/// agents present, and the attributes written against every ARN the listing reports, as a
/// name and the value the entry carries (`None` for an entry carrying none).
type Row = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [(&'static str, Option<&'static str>)],
);

/// `registeredContainerInstancesCount` as `DescribeClusters` reports it for `cluster`.
async fn registered_count(router: &MultiServiceRouter, cluster: &str, case: &str) -> i64 {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    let clusters = list(&body, "clusters", case);
    assert_eq!(
        clusters.len(),
        1,
        "case {case:?}: expected the one cluster back, got {body}"
    );
    count(&clusters[0], "registeredContainerInstancesCount", case)
}

/// The container-instance ARNs `ListContainerInstances` answers with for `cluster`, sorted
/// so a comparison does not depend on the order the store was walked.
async fn listed_instances(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Vec<String> {
    let body = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster }),
        case,
    )
    .await;
    let mut arns: Vec<String> = list(&body, "containerInstanceArns", case)
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an ARN, got {body}"))
                .to_string()
        })
        .collect();
    arns.sort();
    arns
}

/// The whole attribute listing of `cluster`'s container-instance targets, sorted.
async fn carried_attributes(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Vec<Listed> {
    let (mut listed, next_token) = list_attributes(
        router,
        json!({ "cluster": cluster, "targetType": "container-instance" }),
        case,
    )
    .await;
    assert!(
        next_token.is_none(),
        "case {case:?}: every attribute of this cluster fits one page, so the listing ends \
         it, got a nextToken"
    );
    listed.sort();
    listed
}

/// One `Attributes` entry of a write: the attribute `name` on the resource at `target_id`,
/// carrying `value` when the row gave one.
fn write_entry(target_id: &str, name: &str, value: Option<&str>) -> Value {
    let mut entry = json!({ "name": name, "targetId": target_id });
    if let Some(value) = value {
        entry["value"] = json!(value);
    }
    entry
}

#[tokio::test]
async fn every_reader_of_a_cluster_reports_the_instances_registered_into_it() {
    let router = service();

    let rows: [Row; 4] = [
        ("a cluster no agent registered into", "fleetempty", &[], &[]),
        (
            "one instance carrying one attribute",
            "fleetone",
            &["i-0aaaaaaaaaaaaaaa1"],
            &[("stack", Some("blue"))],
        ),
        (
            "three instances carrying two attributes each",
            "fleetthree",
            &[
                "i-0bbbbbbbbbbbbbbb1",
                "i-0bbbbbbbbbbbbbbb2",
                "i-0bbbbbbbbbbbbbbb3",
            ],
            &[("stack", Some("green")), ("slot", Some("a-1"))],
        ),
        (
            "one instance carrying an attribute with no value",
            "fleetbare",
            &["i-0ccccccccccccccc1"],
            &[("stack", None)],
        ),
    ];

    for (case, cluster, instance_ids, attributes) in rows {
        create_cluster(&router, cluster, case).await;

        // Before any agent registered, all three readers report an empty cluster — the
        // control the counting rule needs.
        assert_eq!(
            registered_count(&router, cluster, case).await,
            0,
            "case {case:?}: a cluster nothing registered into counts no instance"
        );
        assert_eq!(
            listed_instances(&router, cluster, case).await,
            Vec::<String>::new(),
            "case {case:?}: a cluster nothing registered into lists no instance"
        );
        assert_eq!(
            carried_attributes(&router, cluster, case).await,
            Vec::<Listed>::new(),
            "case {case:?}: a cluster with no target carries no attribute"
        );

        let mut registered: Vec<String> = Vec::new();
        for instance_id in instance_ids {
            registered.push(register_instance(&router, cluster, instance_id, case).await);
        }
        registered.sort();

        // The counter moves with the registrations, and the listing is where a client
        // DISCOVERS the ARN of what it just provisioned.
        assert_eq!(
            registered_count(&router, cluster, case).await,
            registered.len() as i64,
            "case {case:?}: expected the cluster to count its {} registration(s)",
            registered.len()
        );
        let discovered = listed_instances(&router, cluster, case).await;
        assert_eq!(
            discovered, registered,
            "case {case:?}: expected ListContainerInstances to answer with every registered \
             instance's ARN"
        );

        // Every attribute of the row, written against every ARN the LISTING reported: the
        // handle the write takes is the one the previous reader handed out.
        let written: Vec<Value> = discovered
            .iter()
            .flat_map(|arn| {
                attributes
                    .iter()
                    .map(move |(name, value)| write_entry(arn, name, *value))
            })
            .collect();
        if !written.is_empty() {
            let applied = ok(
                &router,
                "PutAttributes",
                json!({ "cluster": cluster, "attributes": written.clone() }),
                case,
            )
            .await;
            assert_eq!(
                list(&applied, "attributes", case).len(),
                written.len(),
                "case {case:?}: expected the write to report every attribute it applied: \
                 {applied}"
            );
        }

        // "One for each attribute on each resource": exactly what was written, against the
        // target it was written on, and nothing else — a registration of this suite reports
        // no attribute of its own.
        let mut expected: Vec<Listed> = discovered
            .iter()
            .flat_map(|arn| {
                attributes.iter().map(move |(name, value)| {
                    (
                        arn.clone(),
                        (*name).to_string(),
                        value.unwrap_or_default().to_string(),
                    )
                })
            })
            .collect();
        expected.sort();
        assert_eq!(
            carried_attributes(&router, cluster, case).await,
            expected,
            "case {case:?}: expected every attribute written against a registered instance \
             back through ListAttributes"
        );

        // "If the attribute exists, its value is replaced with the specified value": the
        // second write of one entry leaves ONE attribute of that name, carrying the new
        // value, and touches no other target.
        let (Some(target), Some((name, _))) = (discovered.first(), attributes.first()) else {
            continue;
        };
        let replacement = "amber";
        ok(
            &router,
            "PutAttributes",
            json!({
                "cluster": cluster,
                "attributes": [write_entry(target, name, Some(replacement))],
            }),
            case,
        )
        .await;
        let mut replaced = expected.clone();
        for entry in &mut replaced {
            if (&entry.0, &entry.1) == (target, &(*name).to_string()) {
                entry.2 = replacement.to_string();
            }
        }
        replaced.sort();
        assert_eq!(
            carried_attributes(&router, cluster, case).await,
            replaced,
            "case {case:?}: expected the re-written attribute to carry {replacement:?} and \
             appear once"
        );

        // And none of those writes changed what the cluster counts: an attribute is on the
        // instance, it is not capacity.
        assert_eq!(
            registered_count(&router, cluster, case).await,
            registered.len() as i64,
            "case {case:?}: an attribute write is not a registration"
        );
    }
}
