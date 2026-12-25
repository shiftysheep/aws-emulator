// SPDX-License-Identifier: CC0-1.0

//! The HEALTH a `DescribeContainerInstances` reports for a container instance, driven end to
//! end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rule under test
//!
//! `DescribeContainerInstances$include` is what asks for a container instance's optional
//! fields — "if `TAGS` is specified, the tags are included in the response. If
//! `CONTAINER_INSTANCE_HEALTH` is specified, the container instance health is included in the
//! response. If this field is omitted, tags and container instance health status aren't
//! included in the response" — and `ContainerInstance$healthStatus` is "an object representing
//! the health status of the container instance", whose `overallStatus` is "an aggregate status
//! of all container instance health checks". So:
//!
//! > **Each optional field a describe's `include` names is answered out of what this service
//! > holds about that instance, and the ones it does not name are left out.** The health it
//! > names is the AGENT's own reporting: a host whose agent is reporting in has its container
//! > runtime check `OK`, and a host whose agent is not reporting has no reading of any check
//! > at all, which is `INSUFFICIENT_DATA`.
//!
//! # What the rows span
//!
//! The table differs along what the rule generalises over: WHICH optional fields the request
//! names — neither, each on its own, and both together, in either order — against the one
//! registered host, so what each field set carries and what it leaves out is read off the same
//! instance. The case after the table differs along the other half of the rule: the state of
//! the host's AGENT, by stopping the machine under it through Amazon EC2's own API and letting
//! its connection time out.

use serde_json::{json, Value};

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until,
    register_instance, service, string, SIGNED_REGION,
};

/// `InstanceHealthCheckType$CONTAINER_RUNTIME`, the check the agent on a host reports.
const CONTAINER_RUNTIME: &str = "CONTAINER_RUNTIME";

/// The two `InstanceHealthCheckState` values a host of this emulator is in.
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// One row: the `include` the request names, and whether each optional field comes back.
struct Row {
    case: &'static str,
    include: Option<Vec<&'static str>>,
    tags: bool,
    health: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no include at all",
            include: None,
            tags: false,
            health: false,
        },
        Row {
            case: "an empty include",
            include: Some(Vec::new()),
            tags: false,
            health: false,
        },
        Row {
            case: "the tags alone",
            include: Some(vec!["TAGS"]),
            tags: true,
            health: false,
        },
        Row {
            case: "the health alone",
            include: Some(vec!["CONTAINER_INSTANCE_HEALTH"]),
            tags: false,
            health: true,
        },
        Row {
            case: "both, the health first",
            include: Some(vec!["CONTAINER_INSTANCE_HEALTH", "TAGS"]),
            tags: true,
            health: true,
        },
        Row {
            case: "both, the tags first",
            include: Some(vec!["TAGS", "CONTAINER_INSTANCE_HEALTH"]),
            tags: true,
            health: true,
        },
    ]
}

/// The cluster and the machine of the table below.
const CLUSTER: &str = "instancehealth";
const INSTANCE_ID: &str = "i-0instancehealth01";

#[tokio::test]
async fn each_optional_field_is_answered_only_where_the_request_names_it() {
    let router = service();
    let case = "the described host";
    create_cluster(&router, CLUSTER, case).await;
    let arn = register_instance(&router, CLUSTER, INSTANCE_ID, case).await;
    ok(
        &router,
        "TagResource",
        json!({
            "resourceArn": arn,
            "tags": [{ "key": "Role", "value": "container-host" }],
        }),
        case,
    )
    .await;

    for row in rows() {
        let case = row.case;
        let mut request = json!({ "cluster": CLUSTER, "containerInstances": [arn] });
        if let Some(include) = row.include.as_ref() {
            request["include"] = json!(include);
        }
        let body = ok(&router, "DescribeContainerInstances", request.clone(), case).await;
        let host = list(&body, "containerInstances", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the host back, got {body}"));
        // The tags member is serialized either way, as the real service's own container
        // instances carry it: a caller that did not name `TAGS` is told NONE — an empty list —
        // rather than nothing ([`crate::container_agent_update`] is that rule's own suite).
        assert_eq!(
            host["tags"],
            if row.tags {
                json!([{ "key": "Role", "value": "container-host" }])
            } else {
                json!([])
            },
            "case {case:?}: expected the tags {}, got {host}",
            if row.tags { "reported" } else { "left out" }
        );
        assert_eq!(
            host["healthStatus"].is_null(),
            !row.health,
            "case {case:?}: expected the health status {}, got {host}",
            if row.health { "reported" } else { "left out" }
        );
        if row.health {
            let health = host["healthStatus"].clone();
            assert_eq!(
                string(&health, "overallStatus", case),
                OK,
                "case {case:?}: expected an agent-connected host to aggregate to OK, got {health}"
            );
            let details = list(&health, "details", case);
            assert_eq!(
                details.len(),
                1,
                "case {case:?}: expected the one check this host reports, got {health}"
            );
            let detail = details[0].clone();
            assert_eq!(
                (
                    string(&detail, "type", case),
                    string(&detail, "status", case),
                    detail["statusReason"].as_str(),
                ),
                (CONTAINER_RUNTIME.to_string(), OK.to_string(), None),
                "case {case:?}: expected the container runtime check to report OK, got {detail}"
            );
            assert_eq!(
                (
                    detail["lastUpdated"].as_f64(),
                    detail["lastStatusChange"].as_f64(),
                ),
                (
                    host["registeredAt"].as_f64(),
                    host["registeredAt"].as_f64(),
                ),
                "case {case:?}: expected the reading to be stamped with the instant the agent \
                 began reporting, got {detail} against {host}"
            );
        }
        // The read REPORTS: asking again answers exactly the same instance.
        let again = ok(&router, "DescribeContainerInstances", request, case).await;
        assert_eq!(
            again, body,
            "case {case:?}: the second read answered what the first did not"
        );
    }
}

#[tokio::test]
async fn a_host_whose_agent_stopped_reporting_has_no_reading_of_its_checks() {
    let case = "a host whose machine was stopped";
    const STOPPED_CLUSTER: &str = "instancehealth-stopped";
    let router = emulator_with_ec2();
    create_cluster(&router, STOPPED_CLUSTER, case).await;

    // The machine, launched through Amazon EC2's own API with the user data that configures
    // the container agent with the cluster: the registration that follows is the agent's own.
    let user_data = {
        use base64::Engine as _;

        base64::engine::general_purpose::STANDARD.encode(format!(
            "#!/bin/bash\necho ECS_CLUSTER={STOPPED_CLUSTER} >> /etc/ecs/ecs.config\n"
        ))
    };
    let launched = ec2_form(
        &router,
        "RunInstances",
        &[
            ("ImageId", "ami-00000000000000003"),
            ("InstanceType", "t3.micro"),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
            ("Placement.AvailabilityZone", &format!("{SIGNED_REGION}a")),
        ],
        case,
    )
    .await;
    let instance = ec2_element(&launched, "instanceId", case);

    let listed = poll_until(
        case,
        "the launched machine to register as a container instance",
        || {
            ok(
                &router,
                "ListContainerInstances",
                json!({ "cluster": STOPPED_CLUSTER }),
                case,
            )
        },
        |body| !body["containerInstanceArns"].as_array().is_none_or(Vec::is_empty),
    )
    .await;
    let arn = list(&listed, "containerInstanceArns", case)
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: expected the host's ARN, got {listed}"));

    // While the agent is reporting, the host's one check reads OK.
    let described = ok(
        &router,
        "DescribeContainerInstances",
        json!({
            "cluster": STOPPED_CLUSTER,
            "containerInstances": [arn],
            "include": ["CONTAINER_INSTANCE_HEALTH"],
        }),
        case,
    )
    .await;
    assert_eq!(
        described["containerInstances"][0]["healthStatus"]["overallStatus"].as_str(),
        Some(OK),
        "case {case:?}: expected the running host to aggregate to OK, got {described}"
    );

    // The machine stops, so its agent stops reporting once the connection times out, and
    // nothing has a reading of its checks any more.
    ec2_form(
        &router,
        "StopInstances",
        &[("InstanceId.1", instance.as_str())],
        case,
    )
    .await;
    let settled = poll_until(
        case,
        "the host's agent to stop reporting",
        || {
            ok(
                &router,
                "DescribeContainerInstances",
                json!({
                    "cluster": STOPPED_CLUSTER,
                    "containerInstances": [arn],
                    "include": ["CONTAINER_INSTANCE_HEALTH"],
                }),
                case,
            )
        },
        |body| body["containerInstances"][0]["agentConnected"].as_bool() == Some(false),
    )
    .await;
    let host = settled["containerInstances"][0].clone();
    let health = host["healthStatus"].clone();
    assert_eq!(
        (
            string(&health, "overallStatus", case),
            list(&health, "details", case),
        ),
        (INSUFFICIENT_DATA.to_string(), Vec::<Value>::new()),
        "case {case:?}: expected a host nothing reports for to carry no reading at all, got \
         {host}"
    );
}
