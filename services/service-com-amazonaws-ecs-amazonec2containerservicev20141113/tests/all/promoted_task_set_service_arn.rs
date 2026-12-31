// SPDX-License-Identifier: CC0-1.0

//! The service a PROMOTED task set names, driven end to end over the wire.
//!
//! RULE: `UpdateServicePrimaryTaskSet` answers with the task set as the store holds it, so
//! `TaskSet$serviceArn` is the ARN that task set STORES — the cluster-less
//! `arn:aws:ecs:<region>:<account>:service/<name>` a caller-created task set carries — and not
//! a value the promotion re-derives from the service it belongs to. The reads that report that
//! same task set apart from its service (`DescribeTaskSets`) answer the identical value, so a
//! client that promotes a task set and then reads it back reads one ARN; the answers that
//! project a task set as part of the SERVICE's own record (`CreateTaskSet`, and the task sets
//! inside `DescribeServices`) carry the service's own `service/<cluster>/<name>` ARN, which is
//! what those recorded answers show.
//!
//! The rows span what the rule generalises over — the cluster and service names (their
//! lengths, digits and interior hyphens), the service's `desiredCount`, the task set's scale
//! and how many task sets the service holds when one of them is promoted — because the stored
//! ARN is composed from the service's own name and nothing else, and a promotion that
//! recomposed it from the cluster would differ on every row.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct and a response that is not computed
//! from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, list, ok, register_capacity, register_definition, service, string, ACCOUNT,
    SIGNED_REGION,
};
use crate::task_sets::{create_external_service, describe_task_sets};

/// The task definition family every task set below runs.
const FAMILY: &str = "promotedtsfamily";

/// The ARN a task set STORES for the service it exists in: the cluster-less form
/// (`state::unqualified_service_arn`), spelled out here rather than read off the crate so a
/// recomposed value fails.
fn stored_service_arn(service_name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{service_name}")
}

/// The ARN the SERVICE itself carries, which names its cluster as well
/// (`state::service_arn`): the contrast the rule is stated against.
fn qualified_service_arn(cluster: &str, service_name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{cluster}/{service_name}")
}

/// One row of the table: a cluster, the service inside it and what it holds.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The cluster the service is created in.
    cluster: &'static str,
    /// The service whose task-set composition the promotion changes.
    service_name: &'static str,
    /// The service's `desiredCount`, which the task set's computed count is derived from.
    desired: i64,
    /// The percentage each task set of this row is created at.
    scale: f64,
    /// How many task sets the service holds when the promotion runs.
    task_sets: usize,
}

/// `CreateTaskSet` in `service_name`, answering the `taskSet` it created.
async fn create_task_set(
    router: &MultiServiceRouter,
    cluster: &str,
    service_name: &str,
    scale: f64,
    case: &str,
) -> Value {
    let created = ok(
        router,
        "CreateTaskSet",
        json!({
            "cluster": cluster,
            "service": service_name,
            "taskDefinition": FAMILY,
            "launchType": "EC2",
            "scale": { "value": scale, "unit": "PERCENT" },
        }),
        case,
    )
    .await;
    created["taskSet"].clone()
}

#[tokio::test]
async fn a_promotion_reports_the_service_arn_the_task_set_stores() {
    let router = service();
    let rows = [
        Row {
            case: "a one-task service holding a single task set",
            cluster: "promo-ts-cluster",
            service_name: "promo-ts-svc",
            desired: 1,
            scale: 100.0,
            task_sets: 1,
        },
        Row {
            case: "a two-task service whose second task set is promoted",
            cluster: "promo2",
            service_name: "promo-ts-service-2",
            desired: 2,
            scale: 50.0,
            task_sets: 2,
        },
        Row {
            case: "names carrying digits and interior hyphens",
            cluster: "promo-ts-cluster-3-b",
            service_name: "promo-ts-svc-3-b",
            desired: 1,
            scale: 25.0,
            task_sets: 3,
        },
    ];

    for row in rows {
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        register_capacity(&router, row.cluster, case).await;
        register_definition(&router, FAMILY, case).await;
        let created_service =
            create_external_service(&router, row.cluster, row.service_name, row.desired, case)
                .await;

        // The service's own ARN names its cluster, which is what the stored value below is
        // asserted against: the two forms differ in every row.
        let service_arn = string(&created_service, "serviceArn", case);
        let qualified = qualified_service_arn(row.cluster, row.service_name);
        assert_eq!(
            service_arn, qualified,
            "case {case:?}: expected the service to carry {qualified:?}, got {service_arn:?}"
        );
        let stored = stored_service_arn(row.service_name);
        assert_ne!(
            stored, qualified,
            "case {case:?}: the two ARN forms must differ for the rule to say anything"
        );

        // The task sets this row's service holds. The create projects a task set as part of
        // the SERVICE's record, so it names the service by the service's own ARN.
        let mut ids = Vec::new();
        for _nth in 0..row.task_sets {
            let created = create_task_set(&router, row.cluster, row.service_name, row.scale, case)
                .await;
            assert_eq!(
                string(&created, "serviceArn", case),
                qualified,
                "case {case:?}: expected the create to name the service by its own ARN, got \
                 {created}"
            );
            ids.push(string(&created, "id", case));
        }

        // The promotion: the LAST task set created is made the service's primary one, and the
        // answer carries the ARN that task set stores.
        let promoted_id = ids.last().cloned().unwrap_or_default();
        let promoted = ok(
            &router,
            "UpdateServicePrimaryTaskSet",
            json!({
                "cluster": row.cluster,
                "service": row.service_name,
                "primaryTaskSet": promoted_id.clone(),
            }),
            case,
        )
        .await;
        let promoted = promoted["taskSet"].clone();
        assert_eq!(
            string(&promoted, "id", case),
            promoted_id,
            "case {case:?}: expected the promotion to answer with the task set it promoted, got \
             {promoted}"
        );
        assert_eq!(
            string(&promoted, "serviceArn", case),
            stored,
            "case {case:?}: expected the promotion to report the stored service ARN {stored:?}, \
             got {promoted}"
        );
        assert_eq!(
            string(&promoted, "status", case),
            "PRIMARY",
            "case {case:?}: expected the promoted task set to serve the service's traffic, got \
             {promoted}"
        );

        // ROUND TRIP: the read that reports that same task set apart from its service answers
        // the identical ARN, so the promotion reported what the store holds.
        let read = describe_task_sets(
            &router,
            row.cluster,
            row.service_name,
            Some(vec![promoted_id.clone()]),
            false,
            case,
        )
        .await;
        let described = list(&read, "taskSets", case);
        assert_eq!(
            described.len(),
            1,
            "case {case:?}: expected exactly the promoted task set back, got {read}"
        );
        assert_eq!(
            string(&described[0], "serviceArn", case),
            stored,
            "case {case:?}: expected the read-back to carry the same stored ARN, got {read}"
        );

        // And the service's own projection of its task sets still names the service by the
        // ARN the SERVICE carries, so the two surfaces are not one value.
        let described_service = ok(
            &router,
            "DescribeServices",
            json!({ "cluster": row.cluster, "services": [row.service_name] }),
            case,
        )
        .await;
        let services = list(&described_service, "services", case);
        let inside = list(&services[0], "taskSets", case);
        for task_set in &inside {
            assert_eq!(
                string(task_set, "serviceArn", case),
                qualified,
                "case {case:?}: expected a task set inside the service to name it by the \
                 service's own ARN, got {described_service}"
            );
        }
    }
}
