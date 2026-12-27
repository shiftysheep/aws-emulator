// SPDX-License-Identifier: CC0-1.0

//! The SECURITY GROUPS the machines of a managed Amazon EC2 compute environment come up behind,
//! read where they are observable: the instances Amazon EC2 holds for the environment.
//!
//! # The rule under test
//!
//! > A managed Amazon EC2 compute environment names the security groups of its instances in TWO
//! > places — "the Amazon EC2 security groups that are associated with instances launched in the
//! > compute environment. One or more security groups must be specified, either in
//! > `securityGroupIds` or using a launch template referenced in `launchTemplate`"
//! > (`smithy_query(query="doc",shape="ComputeResource",member="securityGroupIds")`) — and a
//! > machine it launches comes up behind the UNION of the two: every group either source names is
//! > on the instance and on its primary network interface, and a group both name is held once.
//!
//! No client call stands between the environment and those instances: Batch launches them, so
//! each row creates its environment and then POLLS Amazon EC2 for the machine carrying the
//! environment's own tag, exactly as a client waiting for its capacity does.
//!
//! # What the rows span
//!
//! WHICH source names groups (the environment alone, the launch template alone, both), HOW MANY
//! each names, whether the two name the SAME group, and a template that declares none at all —
//! so no row's verdict comes from one recorded arrangement. Every row's environment also states
//! an `instanceTypes` of its own against a template that states another type, which Batch
//! overrides ("the instances types that can be launched",
//! `smithy_query(query="doc",shape="ComputeResource",member="instanceTypes")`), so the rows pin
//! that the groups COMBINE while the type does not.
//!
//! Nothing here asserts on the wall clock: every wait looks again for the CONDITION under a
//! generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The `/16` the suite's VPC is carved out of, and the `/24` its one subnet takes.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNET_CIDR: &str = "10.93.1.0/24";

/// The type every row's environment states, and the one its launch template states instead —
/// which Batch overrides, the recorded behaviour this suite pins beside the group union.
const ENVIRONMENT_INSTANCE_TYPE: &str = "c5.large";
const TEMPLATE_INSTANCE_TYPE: &str = "t3.micro";

/// The tag key every row's environment propagates to its machines, which is how a row finds the
/// instance ITS environment launched.
const CASE_TAG: &str = "batch-security-group-case";

/// How long a poll below gives the clocks: far above the spans Batch and Amazon EC2 give the
/// moves between a created environment and a launched machine.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row: which groups each source names, and the ones the launched machine has to hold.
///
/// The entries are LABELS, not ids: a label names one group this suite creates for the row, so a
/// label both sources carry is one and the same group.
struct Row {
    case: &'static str,
    /// The labels `computeResources.securityGroupIds` names.
    environment: &'static [&'static str],
    /// The labels the environment's launch template declares, and `None` for a row whose
    /// environment names no launch template at all.
    template: Option<&'static [&'static str]>,
    /// The labels the instance and its primary interface have to hold, as a set.
    held: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "both sources name a group",
        environment: &["environment"],
        template: Some(&["template"]),
        held: &["environment", "template"],
    },
    Row {
        case: "only the launch template names groups",
        environment: &[],
        template: Some(&["template"]),
        held: &["template"],
    },
    Row {
        case: "only the environment names groups",
        environment: &["environment"],
        template: None,
        held: &["environment"],
    },
    Row {
        case: "a group both sources name is held once",
        environment: &["shared"],
        template: Some(&["shared"]),
        held: &["shared"],
    },
    Row {
        case: "two groups from the environment beside one from the template",
        environment: &["environment-a", "environment-b"],
        template: Some(&["template"]),
        held: &["environment-a", "environment-b", "template"],
    },
    Row {
        case: "a launch template that declares no group of its own",
        environment: &["environment"],
        template: Some(&[]),
        held: &["environment"],
    },
];

/// AWS Batch, Amazon ECS and Amazon EC2 on ONE shared engine: the environment is Batch's, the
/// cluster behind it is Amazon ECS's, and the machines, their launch templates, the subnet they
/// are placed in and the security groups they come up behind are Amazon EC2's.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 credential scope naming `service`, which is what routes the request. The key id and
/// signature are not credentials: this harness runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// The parsed body of a response, or the text it carried when that is not JSON.
fn decoded(payload: &[u8]) -> Value {
    if payload.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(payload).into_owned()))
}

/// One AWS Batch call that must be served: `POST /v1/<operation>` with a JSON body.
async fn batch(router: &MultiServiceRouter, uri: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = decoded(response.into_body().as_ref());
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {uri}, got {status} with {answered}"
    );
    answered
}

/// One Amazon EC2 call that must be served: an `ec2Query` service, so a form body naming the
/// action, answered as XML. Each value is percent-encoded with the maintained encoder.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
    case: &str,
) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(
            &::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ec2"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EC2 {action}, got {status} with {text}"
    );
    text
}

/// One form parameter of such a call.
fn parameter(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// The text of the first `<name>` element of an XML answer.
fn element(xml: &str, name: &str, case: &str) -> String {
    elements(xml, name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} in {xml}"))
}

/// The text of EVERY `<name>` element of an XML answer, in the order they appear.
fn elements(xml: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut found: Vec<String> = Vec::new();
    let mut rest = xml;
    while let Some(from) = rest.find(&open) {
        rest = &rest[from + open.len()..];
        let Some(to) = rest.find(&close) else {
            break;
        };
        found.push(rest[..to].to_string());
        rest = &rest[to + close.len()..];
    }
    found
}

/// The whole `<name>…</name>` span of an XML answer, its own tags included, or the empty text
/// when the answer carries none.
fn span(xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let Some(from) = xml.find(&open) else {
        return String::new();
    };
    let Some(to) = xml[from..].find(&close) else {
        return String::new();
    };
    xml[from..from + to + close.len()].to_string()
}

/// The groups an instance report holds: the ones on the INSTANCE (`groupSet`) and the ones on its
/// network interfaces (`networkInterfaceSet`), each as a sorted set of group ids.
///
/// The interface span is taken out before the instance's own groups are read, so neither list is
/// read out of the other's part of the report whichever order the two members are rendered in.
fn reported_groups(instances: &str) -> (Vec<String>, Vec<String>) {
    let interfaces = span(instances, "networkInterfaceSet");
    let instance_only = if interfaces.is_empty() {
        instances.to_string()
    } else {
        instances.replace(&interfaces, "")
    };
    (
        sorted_set(&elements(&instance_only, "groupId")),
        sorted_set(&elements(&interfaces, "groupId")),
    )
}

/// `values` as a sorted set.
fn sorted_set(values: &[String]) -> Vec<String> {
    let mut held: Vec<String> = values.to_vec();
    held.sort();
    held.dedup();
    held
}

/// The VPC and the subnet every row's machines are placed in, created through Amazon EC2's own
/// API so the ids are ones that service minted and holds.
async fn network(router: &MultiServiceRouter) -> (String, String) {
    let case = "network";
    let vpc = element(
        &ec2(
            router,
            "CreateVpc",
            &[parameter("CidrBlock", VPC_CIDR)],
            case,
        )
        .await,
        "vpcId",
        case,
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                parameter("VpcId", &vpc),
                parameter("CidrBlock", SUBNET_CIDR),
                parameter("AvailabilityZone", &format!("{REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    (vpc, subnet)
}

/// A security group of `vpc` named for `label`, created through Amazon EC2's own API.
async fn security_group(
    router: &MultiServiceRouter,
    vpc: &str,
    name: &str,
    case: &str,
) -> String {
    element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                parameter("GroupName", name),
                parameter("GroupDescription", "a group the machines of this suite come up behind"),
                parameter("VpcId", vpc),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    )
}

/// A launch template declaring `groups` and an instance type of its own, created through Amazon
/// EC2's own API, and answered as the name a compute environment names it by.
async fn launch_template(
    router: &MultiServiceRouter,
    name: &str,
    groups: &[String],
    case: &str,
) -> String {
    let mut params = vec![
        parameter("LaunchTemplateName", name),
        parameter("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
    ];
    for (position, group_id) in groups.iter().enumerate() {
        params.push(parameter(
            &format!("LaunchTemplateData.SecurityGroupId.{}", position + 1),
            group_id,
        ));
    }
    let created = ec2(router, "CreateLaunchTemplate", &params, case).await;
    element(&created, "launchTemplateName", case)
}

/// Create the managed Amazon EC2 compute environment of one row, and answer the group ids each
/// of its labels names.
async fn create_environment(
    router: &MultiServiceRouter,
    row: &Row,
    index: usize,
    vpc: &str,
    subnet: &str,
) -> Vec<(&'static str, String)> {
    let case = row.case;
    // One group per label the row names on either source, so a label both sources carry is one
    // group and the row can tell a UNION from a replacement.
    let mut labels: Vec<&'static str> = row
        .environment
        .iter()
        .chain(row.template.unwrap_or_default())
        .copied()
        .collect();
    labels.sort_unstable();
    labels.dedup();
    let mut groups: Vec<(&'static str, String)> = Vec::new();
    for label in labels {
        let name = format!("batch-sg-{index}-{label}");
        groups.push((label, security_group(router, vpc, &name, case).await));
    }
    let group_id = |label: &str| -> String {
        groups
            .iter()
            .find(|(held, _)| *held == label)
            .map(|(_, group_id)| group_id.clone())
            .unwrap_or_else(|| panic!("case {case:?}: no group was created for {label:?}"))
    };

    let mut resources = json!({
        "type": "EC2",
        "minvCpus": 2,
        "desiredvCpus": 2,
        "maxvCpus": 2,
        "instanceTypes": [ENVIRONMENT_INSTANCE_TYPE],
        "subnets": [subnet],
        "tags": { CASE_TAG: case_label(index) },
    });
    if !row.environment.is_empty() {
        resources["securityGroupIds"] = json!(row
            .environment
            .iter()
            .map(|label| group_id(label))
            .collect::<Vec<String>>());
    }
    if let Some(declared) = row.template {
        let declared: Vec<String> = declared.iter().map(|label| group_id(label)).collect();
        let name = launch_template(
            router,
            &format!("batch-sg-template-{index}"),
            &declared,
            case,
        )
        .await;
        resources["launchTemplate"] = json!({
            "launchTemplateName": name,
            "version": "$Latest",
        });
    }
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": format!("batch-sg-environment-{index}"),
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": resources,
        }),
        case,
    )
    .await;
    groups
}

/// The tag value the machines of row `index` carry.
fn case_label(index: usize) -> String {
    format!("case-{index}")
}

/// The instance report of the one machine row `index` launched, waited for until Amazon EC2
/// holds it: the launch is Batch's and falls due on the clock, so this polls for the CONDITION.
async fn launched_instance(router: &MultiServiceRouter, index: usize, case: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ec2(
            router,
            "DescribeInstances",
            &[
                parameter("Filter.1.Name", &format!("tag:{CASE_TAG}")),
                parameter("Filter.1.Value.1", &case_label(index)),
            ],
            case,
        )
        .await;
        if described.contains("<instanceId>") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the environment to launch one machine, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a machine a managed Amazon EC2 compute environment launches comes up behind the UNION of
/// the groups the environment's `securityGroupIds` names and the ones its launch template
/// declares — on the instance and on its primary network interface — while the environment's
/// `instanceTypes` still overrides the type that template states.
#[tokio::test]
async fn a_machine_holds_the_groups_both_sources_name() {
    let router = router();
    let (vpc, subnet) = network(&router).await;

    // Every environment is created first, so the rows' clocks run together rather than one row
    // waiting out the next's.
    let mut created: Vec<Vec<(&'static str, String)>> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        created.push(create_environment(&router, row, index, &vpc, &subnet).await);
    }

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let groups = &created[index];
        let expected: Vec<String> = sorted_set(
            &row.held
                .iter()
                .map(|label| {
                    groups
                        .iter()
                        .find(|(held, _)| held == label)
                        .map(|(_, group_id)| group_id.clone())
                        .unwrap_or_else(|| panic!("case {case:?}: no group for {label:?}"))
                })
                .collect::<Vec<String>>(),
        );

        let instance = launched_instance(&router, index, case).await;
        let (on_instance, on_interfaces) = reported_groups(&instance);
        assert_eq!(
            on_instance, expected,
            "case {case:?}: expected the instance to hold the groups {expected:?} \
             ({:?} from the environment, {:?} from the launch template), got {on_instance:?} in \
             {instance}",
            row.environment, row.template
        );
        assert_eq!(
            on_interfaces, expected,
            "case {case:?}: expected the primary network interface to hold the groups \
             {expected:?}, got {on_interfaces:?} in {instance}"
        );
        assert_eq!(
            element(&instance, "instanceType", case),
            ENVIRONMENT_INSTANCE_TYPE,
            "case {case:?}: expected the environment's own instance type, got {instance}"
        );
    }
}
