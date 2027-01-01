// SPDX-License-Identifier: CC0-1.0

//! The ATTACH of an `awsvpc` task's elastic network interface is part of that task's own
//! LAUNCH — driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test, over the class rather than over one request:
//!
//! > Amazon ECS creates the elastic network interface an `awsvpc` task is allocated and
//! > attaches it while the task provisions, one documented `Attachment$status` at a time, so
//! > every such task reaches `RUNNING` with that attachment `ATTACHED` and its connectivity
//! > `CONNECTED` — whoever hosts it, a container instance registered to the cluster as much as
//! > the infrastructure Amazon Web Services manages, and whichever launch placed it. The
//! > container agent on a host of this account ACKNOWLEDGES that attach
//! > (`SubmitAttachmentStateChanges` is "sent to acknowledge that an attachment changed states"
//! > and its one accepted status is `ATTACHED`), and such a report applies to the attachment it
//! > names — but no task's launch is held waiting for one, because a task whose host reports
//! > nothing would otherwise provision for a report that never comes.
//!
//! The docs the rule is read off:
//!
//! * `Attachment$status`: "The status of the attachment. Valid values are `PRECREATED`,
//!   `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`, `DETACHED`, `DELETED`, and `FAILED`"
//!   (`smithy_query(query="doc", shape="Attachment", member="status")`).
//! * `SubmitAttachmentStateChanges`: "Sent to acknowledge that an attachment changed states",
//!   input `{cluster, attachments}` -> `{acknowledgment}`.
//! * `RegisterTaskDefinition$networkMode`: "If the network mode is `awsvpc`, the task is
//!   allocated an elastic network interface".
//! * `Task$connectivity`/`$connectivityAt`: a task is `CONNECTED` once the networking it runs
//!   with is in place.
//!
//! The rows differ along which launch path placed the task (`RunTask`, `StartTask`, a
//! service's own scheduler) and along WHOSE agent would complete the attach — the agent of a
//! container instance registered to the cluster, and the infrastructure Amazon Web Services
//! manages, which runs none of this account's.
//!
//! Every wait here is a wait for a CONDITION, never for a span, and nothing reaches into the
//! state struct: every value asserted is read back through `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cluster_with_capacity, list, ok, poll_until, register_capacity,
    service, string,
};
use crate::task_lifecycle::container;

/// The image every container below starts from; irrelevant to these rules, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// `Attachment$type` of the interface an `awsvpc` task is allocated.
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// The `Attachment$status` an interface that is in place carries — the one state change an
/// agent's report may name.
const ATTACHED: &str = "ATTACHED";

/// Which launch placed the task of one row.
#[derive(Clone, Copy)]
enum Launch {
    RunTask,
    StartTask,
    CreateService,
}

/// Register one `awsvpc` revision of `family`, Fargate-compatible when `fargate`.
async fn register_definition(
    router: &MultiServiceRouter,
    family: &str,
    fargate: bool,
    case: &str,
) {
    let mut request = json!({
        "family": family,
        "networkMode": "awsvpc",
        "containerDefinitions": [container("app", IMAGE)],
    });
    if fargate {
        request["cpu"] = json!("256");
        request["memory"] = json!("512");
        request["requiresCompatibilities"] = json!(["FARGATE"]);
    }
    ok(router, "RegisterTaskDefinition", request, case).await;
}

/// One task of `family`, launched into `cluster` through `path` with the launch type
/// `launch_type`, and the ARN it was placed under.
async fn launch(
    router: &MultiServiceRouter,
    path: Launch,
    cluster: &str,
    family: &str,
    launch_type: &str,
    case: &str,
) -> String {
    match path {
        Launch::RunTask => {
            let body = ok(
                router,
                "RunTask",
                json!({
                    "cluster": cluster,
                    "taskDefinition": family,
                    "count": 1,
                    "launchType": launch_type,
                    "networkConfiguration": awsvpc_network_configuration(),
                }),
                case,
            )
            .await;
            string(&list(&body, "tasks", case)[0], "taskArn", case)
        }
        Launch::StartTask => {
            let host = register_capacity(router, cluster, case).await;
            let body = ok(
                router,
                "StartTask",
                json!({
                    "cluster": cluster,
                    "taskDefinition": family,
                    "containerInstances": [host],
                    "networkConfiguration": awsvpc_network_configuration(),
                }),
                case,
            )
            .await;
            string(&list(&body, "tasks", case)[0], "taskArn", case)
        }
        Launch::CreateService => {
            let service_name = format!("svc{family}");
            ok(
                router,
                "CreateService",
                json!({
                    "cluster": cluster,
                    "serviceName": service_name,
                    "taskDefinition": family,
                    "desiredCount": 1,
                    "launchType": launch_type,
                    "networkConfiguration": awsvpc_network_configuration(),
                }),
                case,
            )
            .await;
            // The scheduler places the task; a listing names it once it has.
            let listed = poll_until(
                case,
                "the service's scheduler to place its task",
                || {
                    ok(
                        router,
                        "ListTasks",
                        json!({ "cluster": cluster, "serviceName": service_name.as_str() }),
                        case,
                    )
                },
                |body| !list(body, "taskArns", case).is_empty(),
            )
            .await;
            list(&listed, "taskArns", case)[0]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a task ARN, got {listed}"))
                .to_string()
        }
    }
}

/// One task as `DescribeTasks` reports it — the stored record, not the answer of the call
/// that placed it.
async fn describe_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the one task back, got {body}"))
}

/// The one attachment an `awsvpc` task holds.
fn only_attachment(task: &Value, case: &str) -> Value {
    let attachments = list(task, "attachments", case);
    assert_eq!(
        attachments.len(),
        1,
        "case {case:?}: expected the one interface an awsvpc task is allocated, got {task}"
    );
    attachments[0].clone()
}

/// That same task once it is running on an interface that is in place, looked for until it is.
async fn running_on_its_interface(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        "the task to run with the interface it was allocated attached",
        || describe_task(router, cluster, task_arn, case),
        |task| {
            task["lastStatus"] == json!("RUNNING")
                && task["attachments"][0]["status"] == json!(ATTACHED)
        },
    )
    .await
}

#[tokio::test]
async fn an_awsvpc_task_comes_up_with_its_interface_attached_whoever_hosts_it() {
    // The rows span the launch paths that place a task of this service and WHOSE agent would
    // complete the attach: the agent of a container instance registered to the cluster, which
    // nothing here has report, and the infrastructure Amazon Web Services manages, which runs
    // no agent of this account at all. Neither is left provisioning.
    let rows: [(&str, Launch, &str, bool); 4] = [
        ("RunTask on a registered container instance", Launch::RunTask, "EC2", false),
        ("StartTask on a registered container instance", Launch::StartTask, "EC2", false),
        ("a service's own scheduler", Launch::CreateService, "EC2", false),
        (
            "RunTask on the infrastructure Amazon Web Services manages",
            Launch::RunTask,
            "FARGATE",
            true,
        ),
    ];

    for (index, (case, path, launch_type, fargate)) in rows.into_iter().enumerate() {
        // A cluster of its own per row, so one row's task cannot take the capacity another's
        // needs and no row's clock is another's.
        let router = service();
        let cluster = format!("agentattach{index}");
        cluster_with_capacity(&router, &cluster, case).await;
        let family = format!("agentattachfam{index}");
        register_definition(&router, &family, fargate, case).await;
        let task_arn = launch(&router, path, &cluster, &family, launch_type, case).await;

        let running = running_on_its_interface(&router, &cluster, &task_arn, case).await;
        assert_eq!(
            (
                only_attachment(&running, case)["type"].as_str(),
                running["connectivity"].as_str(),
            ),
            (Some(ELASTIC_NETWORK_INTERFACE), Some("CONNECTED")),
            "case {case:?}: expected a running task on an attached interface, got {running}"
        );
    }
}

#[tokio::test]
async fn an_agents_acknowledgement_applies_to_the_attachment_it_names() {
    // The other half of the rule: the report the agent on the host sends is taken, applies to
    // the attachment it named, and the task it belongs to runs on that interface. The rows span
    // the launch paths whose task is placed on a container instance of this account, which is
    // what runs such an agent.
    let rows: [(&str, Launch); 2] = [("RunTask", Launch::RunTask), ("StartTask", Launch::StartTask)];

    for (index, (case, path)) in rows.into_iter().enumerate() {
        let router = service();
        let cluster = format!("agentreport{index}");
        cluster_with_capacity(&router, &cluster, case).await;
        let family = format!("agentreportfam{index}");
        register_definition(&router, &family, false, case).await;
        let task_arn = launch(&router, path, &cluster, &family, "EC2", case).await;

        // The attachment the agent reports on is the one the placement allocated, read off the
        // task rather than off the answer of the call that placed it.
        let attachment_id = string(
            &only_attachment(&describe_task(&router, &cluster, &task_arn, case).await, case),
            "id",
            case,
        );
        let acknowledged = ok(
            &router,
            "SubmitAttachmentStateChanges",
            json!({
                "cluster": cluster,
                "attachments": [{ "attachmentArn": attachment_id, "status": ATTACHED }],
            }),
            case,
        )
        .await;
        assert_eq!(
            acknowledged["acknowledgment"].as_str(),
            Some("ACK"),
            "case {case:?}: the agent is told its report was taken, got {acknowledged}"
        );
        let reported =
            only_attachment(&describe_task(&router, &cluster, &task_arn, case).await, case);
        assert_eq!(
            (reported["id"].as_str(), reported["status"].as_str()),
            (Some(attachment_id.as_str()), Some(ATTACHED)),
            "case {case:?}: expected the attachment the report named to hold ATTACHED, got \
             {reported}"
        );

        // And the task, whose launch was waiting for that networking, comes up on it.
        let running = running_on_its_interface(&router, &cluster, &task_arn, case).await;
        assert_eq!(
            (
                only_attachment(&running, case)["status"].as_str(),
                running["connectivity"].as_str(),
            ),
            (Some(ATTACHED), Some("CONNECTED")),
            "case {case:?}: a running task's interface stays the one the agent attached, got \
             {running}"
        );
    }
}
