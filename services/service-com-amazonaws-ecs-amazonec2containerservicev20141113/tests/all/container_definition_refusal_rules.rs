// SPDX-License-Identifier: CC0-1.0

//! What a REGISTRATION's container definitions are held to before a revision exists, and what
//! a refused registration leaves behind, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rules under test, each over the whole class rather than the one request each defect was
//! found on:
//!
//! > 1. `systemControls` is "a list of NAMESPACED kernel parameters to set in the container",
//! >    and `SystemControl$value` publishes the set those are drawn from — the IPC parameters
//! >    it names one by one, plus anything under `fs.mqueue.` or `net.` — so an entry outside
//! >    it is refused with the sentence that enumerates that set.
//! > 2. The two waits Amazon ECS holds a container's start and stop for publish a range for
//! >    the capacity Amazon ECS owns ("The valid values for Fargate are 2-120 seconds"), and a
//! >    registration that REQUIRES Fargate is refused outside it; a container's `restartPolicy`
//! >    publishes its own period range ("a minimum of 60 seconds and a maximum of 1800
//! >    seconds") and its own cap on ignored exit codes ("a maximum of 50"), whatever launch
//! >    type the task runs on.
//! > 3. A dependency that waits for another container to END (`COMPLETE`, `SUCCESS` — each
//! >    documented "This condition can't be set on an essential container") must name a
//! >    container the task can outlive.
//! > 4. `placementConstraints` holds at most ten entries ("You can specify up to 10 constraints
//! >    for each task").
//! > 5. A registration Amazon ECS refuses mints NO revision: the family's next accepted
//! >    registration is the next revision in order, and `ListTaskDefinitions` enumerates only
//! >    the accepted ones.
//!
//! The members the TASK's own network namespace owns are tabled in
//! [`crate::awsvpc_container_namespace_members`]; rule 5 weighs one of those refusals too,
//! because what the counter does is the same whichever rule refused the registration.
//!
//! The tables span the catalog entry and its case, each published bound and the value one past
//! it, the dependency condition and the essential flag, and the
//! list length at and over its cap. Nothing here reaches into the state struct: a refusal is
//! weighed against the listing of the family it would have created, and an accepted
//! registration is read back through `DescribeTaskDefinition`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service, string};

/// The refusal class `RegisterTaskDefinition` models for a request it can build no revision
/// from.
const CLIENT_EXCEPTION: &str = "ClientException";

/// One container definition: a name, an image and a memory limit, plus whatever `extra`
/// members the row adds.
fn container(name: &str, extra: Value) -> Value {
    let mut definition = json!({
        "name": name,
        "image": "public.ecr.aws/docker/library/busybox:1.36",
        "memory": 128,
    });
    crate::ecs_wire::with_members(&mut definition, extra);
    definition
}

/// The ARNs of the revisions the account holds for `family`, as `ListTaskDefinitions` reports
/// them — what proves a refused registration created none and an accepted one created exactly
/// its own.
async fn revisions(router: &MultiServiceRouter, family: &str, case: &str) -> Vec<String> {
    let listed = ok(
        router,
        "ListTaskDefinitions",
        json!({ "familyPrefix": family }),
        case,
    )
    .await;
    list(&listed, "taskDefinitionArns", case)
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected ARN strings, got {arn}"))
                .to_string()
        })
        .collect()
}

/// Register `request`, expecting the refusal class this suite is about, and answer the
/// message it carried.
async fn refused_with(router: &MultiServiceRouter, request: Value, case: &str) -> String {
    let (code, message) = refusal(router, "RegisterTaskDefinition", request, case).await;
    assert_eq!(
        code, CLIENT_EXCEPTION,
        "case {case:?}: expected a {CLIENT_EXCEPTION}, got {code:?} with {message:?}"
    );
    message
}

#[tokio::test]
async fn a_system_control_outside_the_published_namespaces_is_refused() {
    let router = service();

    // (the namespace the entry carries, whether a container may set it). The catalog is
    // `SystemControl$value`'s own — the IPC parameters it names plus anything under
    // `fs.mqueue.` or `net.` — so rows the reported defect did not cite are here too.
    let rows: &[(&str, bool)] = &[
        ("net.ipv4.tcp_keepalive_time", true),
        ("net.core.somaxconn", true),
        ("fs.mqueue.msg_max", true),
        ("kernel.shmmax", true),
        ("kernel.shm_rmid_forced", true),
        ("kernel.sem", true),
        ("vm.swappiness", false),
        ("vm.max_map_count", false),
        ("fs.file-max", false),
        ("kernel.threads-max", false),
        ("NET.ipv4.ip_forward", false),
    ];

    for (index, (namespace, allowed)) in rows.iter().enumerate() {
        let family = format!("sysctl{index}");
        let definition = container(
            "tuner",
            json!({ "systemControls": [{ "namespace": namespace, "value": "1" }] }),
        );
        let request = json!({
            "family": &family,
            "containerDefinitions": [definition],
        });
        if *allowed {
            let body = ok(&router, "RegisterTaskDefinition", request, namespace).await;
            let arn = string(&body["taskDefinition"], "taskDefinitionArn", namespace);
            assert!(
                arn.ends_with(&format!("{family}:1")),
                "case {namespace:?}: expected the family's first revision, got {arn:?}"
            );
            continue;
        }
        let message = refused_with(&router, request, namespace).await;
        let expected = format!(
            "The 'systemControls' namespace {namespace} must start with ipc prefix \
             'fs.mqueue.' or network prefix 'net.' or be one of: [kernel.msgmax, \
             kernel.msgmnb, kernel.msgmni, kernel.sem, kernel.shmall, kernel.shmmax, \
             kernel.shmmni, kernel.shm_rmid_forced]'. Change the value and try again."
        );
        assert_eq!(
            message, expected,
            "case {namespace:?}: expected {expected:?}, got {message:?}"
        );
        let held = revisions(&router, &family, namespace).await;
        assert!(
            held.is_empty(),
            "case {namespace:?}: a refused registration creates no revision, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_fargate_container_wait_is_held_to_its_published_range() {
    let router = service();

    // (the seconds the member carries, the sentence the refusal carries, if any): each
    // published bound, the value one past it, and a value well inside the range.
    let rows: &[(i64, Option<&str>)] = &[
        (1, Some("below")),
        (2, None),
        (30, None),
        (120, None),
        (121, Some("above")),
    ];

    for (index, (seconds, outside)) in rows.iter().enumerate() {
        // (the member, the wait as the refusal names it)
        for (member, wait) in [("startTimeout", "start"), ("stopTimeout", "stop")] {
            let family = format!("fargatewait{member}{index}");
            let case = format!("{member} of {seconds} seconds");
            let mut extra = json!({});
            extra[member] = json!(seconds);
            let request = json!({
                "family": &family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "containerDefinitions": [container("app", extra)],
            });
            let Some(end) = outside else {
                let body = ok(&router, "RegisterTaskDefinition", request, &case).await;
                let arn = string(&body["taskDefinition"], "taskDefinitionArn", &case);
                assert!(
                    arn.ends_with(&format!("{family}:1")),
                    "case {case:?}: expected the family's first revision, got {arn:?}"
                );
                continue;
            };
            let message = refused_with(&router, request, &case).await;
            let expected = if *end == "below" {
                format!("Granular {wait} timeout on container 'app' must be at least 2 seconds.")
            } else {
                format!(
                    "Tasks using the Fargate launch type must have a container {wait} timeout \
                     of less than 120 seconds."
                )
            };
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            let held = revisions(&router, &family, &case).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a refused registration creates no revision, got {held:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_restart_policy_is_held_to_its_published_bounds() {
    let router = service();

    // (case, the policy the container declares, the member the refusal names, if any): each
    // published bound of the period, the value one past it, and the cap on the exit codes
    // the policy ignores.
    let ignored: Vec<i64> = (0..50).collect();
    let too_many: Vec<i64> = (0..51).collect();
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "a period one below the minimum",
            json!({ "enabled": true, "restartAttemptPeriod": 59 }),
            Some("restartAttemptPeriod"),
        ),
        (
            "the minimum period",
            json!({ "enabled": true, "restartAttemptPeriod": 60 }),
            None,
        ),
        (
            "the documented default period",
            json!({ "enabled": true, "restartAttemptPeriod": 300 }),
            None,
        ),
        (
            "the maximum period",
            json!({ "enabled": true, "restartAttemptPeriod": 1800 }),
            None,
        ),
        (
            "a period one above the maximum",
            json!({ "enabled": true, "restartAttemptPeriod": 1801 }),
            Some("restartAttemptPeriod"),
        ),
        (
            "a policy that restarts nothing, outside the period range",
            json!({ "enabled": false, "restartAttemptPeriod": 10 }),
            Some("restartAttemptPeriod"),
        ),
        (
            "the most exit codes a policy may ignore",
            json!({ "enabled": true, "ignoredExitCodes": ignored }),
            None,
        ),
        (
            "one exit code past that cap",
            json!({ "enabled": true, "ignoredExitCodes": too_many }),
            Some("ignoredExitCodes"),
        ),
    ];

    for (index, (case, policy, refused_member)) in rows.iter().enumerate() {
        let family = format!("restartpolicy{index}");
        let request = json!({
            "family": &family,
            "containerDefinitions": [container("app", json!({ "restartPolicy": policy }))],
        });
        let Some(member) = refused_member else {
            let body = ok(&router, "RegisterTaskDefinition", request, case).await;
            let arn = string(&body["taskDefinition"], "taskDefinitionArn", case);
            assert!(
                arn.ends_with(&format!("{family}:1")),
                "case {case:?}: expected the family's first revision, got {arn:?}"
            );
            continue;
        };
        let message = refused_with(&router, request, case).await;
        // A value outside a published RANGE is refused with both of that range's bounds; a
        // list longer than a published CAP names that cap, counted in entries.
        let expected = if *member == "restartAttemptPeriod" {
            format!("The '{member}' setting for container 'app' must be between 60 and 1800.")
        } else {
            format!("'{member}' for container 'app' exceeds the maximum limit of 50 values")
        };
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let held = revisions(&router, &family, case).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused registration creates no revision, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_dependency_that_waits_for_an_end_names_a_container_the_task_can_outlive() {
    let router = service();

    // (the condition the dependency carries, whether the container it names is essential,
    //  whether the registration is refused). Every condition of `ContainerCondition`, against
    //  both readings of the container's own `essential` member.
    let rows: &[(&str, bool, bool)] = &[
        ("START", true, false),
        ("START", false, false),
        ("HEALTHY", true, false),
        ("HEALTHY", false, false),
        ("COMPLETE", true, true),
        ("COMPLETE", false, false),
        ("SUCCESS", true, true),
        ("SUCCESS", false, false),
    ];

    for (index, (condition, essential, refused)) in rows.iter().enumerate() {
        let family = format!("dependson{index}");
        let case = format!("{condition} on an essential={essential} container");
        // Probed, so a `HEALTHY` row is about the essential flag alone.
        let sidecar = container(
            "sidecar",
            json!({
                "essential": essential,
                "healthCheck": { "command": ["CMD-SHELL", "exit 0"] },
            }),
        );
        let app = container(
            "app",
            json!({
                "dependsOn": [{ "containerName": "sidecar", "condition": condition }],
            }),
        );
        let request = json!({
            "family": &family,
            "containerDefinitions": [sidecar, app],
        });
        if *refused {
            let message = refused_with(&router, request, &case).await;
            assert_eq!(
                message,
                "A dependency container with SUCCESS or COMPLETE condition cannot be an \
                 essential container",
                "case {case:?}: expected the fixed sentence, got {message:?}"
            );
            let held = revisions(&router, &family, &case).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a refused registration creates no revision, got {held:?}"
            );
            continue;
        }
        let body = ok(&router, "RegisterTaskDefinition", request, &case).await;
        let arn = string(&body["taskDefinition"], "taskDefinitionArn", &case);
        assert!(
            arn.ends_with(&format!("{family}:1")),
            "case {case:?}: expected the family's first revision, got {arn:?}"
        );
    }
}

/// `type` and `expression` for one task-definition placement constraint, numbered so a list
/// of them carries no repeated entry.
fn placement_constraint(ordinal: usize) -> Value {
    json!({
        "type": "memberOf",
        "expression": format!("attribute:ecs.instance-slot == {ordinal}"),
    })
}

#[tokio::test]
async fn a_registration_states_at_most_ten_placement_constraints() {
    let router = service();

    // (how many constraints the registration states, whether it is refused): the cap, the
    // length one past it, and lengths inside it.
    let rows: &[(usize, bool)] = &[(0, false), (1, false), (10, false), (11, true), (12, true)];

    for (count, refused) in rows {
        let family = format!("constraints{count}");
        let case = format!("{count} placement constraints");
        let constraints: Vec<Value> = (0..*count).map(placement_constraint).collect();
        let request = json!({
            "family": &family,
            "containerDefinitions": [container("app", json!({}))],
            "placementConstraints": constraints,
        });
        if *refused {
            let message = refused_with(&router, request, &case).await;
            assert_eq!(
                message, "maximum number of constraints is 10.",
                "case {case:?}: expected the sentence stating the published maximum, got \
                 {message:?}"
            );
            let held = revisions(&router, &family, &case).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a refused registration creates no revision, got {held:?}"
            );
            continue;
        }
        let body = ok(&router, "RegisterTaskDefinition", request, &case).await;
        let arn = string(&body["taskDefinition"], "taskDefinitionArn", &case);
        let described = ok(
            &router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": &arn }),
            &case,
        )
        .await;
        let stored = list(&described["taskDefinition"], "placementConstraints", &case);
        assert_eq!(
            stored.len(),
            *count,
            "case {case:?}: expected the constraints back as registered, got {described}"
        );
    }
}

#[tokio::test]
async fn refused_registrations_leave_the_family_revision_numbering_to_the_accepted_ones() {
    let router = service();
    let family = "refusedrevisions";

    // A registration of each refused class this suite covers, interleaved with the accepted
    // ones, so what the family numbers is only what Amazon ECS persisted.
    let refusals: &[(&str, Value)] = &[
        (
            "an awsvpc container with hosts-file entries",
            json!({
                "family": family,
                "networkMode": "awsvpc",
                "containerDefinitions": [container(
                    "app",
                    json!({ "extraHosts": [{ "hostname": "db", "ipAddress": "10.0.0.8" }] }),
                )],
            }),
        ),
        (
            "a kernel parameter outside the published namespaces",
            json!({
                "family": family,
                "containerDefinitions": [container(
                    "app",
                    json!({ "systemControls": [{ "namespace": "vm.swappiness", "value": "1" }] }),
                )],
            }),
        ),
        (
            "an eleventh placement constraint",
            json!({
                "family": family,
                "containerDefinitions": [container("app", json!({}))],
                "placementConstraints": (0..11).map(placement_constraint).collect::<Vec<Value>>(),
            }),
        ),
    ];
    let accepted = json!({
        "family": family,
        "networkMode": "bridge",
        "containerDefinitions": [container("app", json!({}))],
    });

    for (case, request) in refusals {
        refused_with(&router, request.clone(), case).await;
        let held = revisions(&router, family, case).await;
        assert!(
            held.is_empty(),
            "case {case:?}: no revision of {family} exists yet, got {held:?}"
        );
    }
    let first = ok(&router, "RegisterTaskDefinition", accepted.clone(), "the first revision").await;
    assert_eq!(
        first["taskDefinition"]["revision"],
        json!(1),
        "case \"the first revision\": expected revision 1 after three refusals, got {first}"
    );
    for (case, request) in refusals {
        refused_with(&router, request.clone(), case).await;
    }
    let second = ok(
        &router,
        "RegisterTaskDefinition",
        accepted,
        "the second revision",
    )
    .await;
    assert_eq!(
        second["taskDefinition"]["revision"],
        json!(2),
        "case \"the second revision\": expected revision 2, got {second}"
    );
    let held = revisions(&router, family, "the family listing").await;
    let expected: Vec<String> = (1..=2).map(|revision| format!("{family}:{revision}")).collect();
    let tails: Vec<String> = held
        .iter()
        .map(|arn| {
            arn.rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        tails, expected,
        "case \"the family listing\": expected only the accepted revisions, got {held:?}"
    );
}
