// SPDX-License-Identifier: CC0-1.0

//! The SUBNETS a cluster launch may name, end to end over the wire.
//!
//! THE RULE: `JobFlowInstancesConfig$Ec2SubnetIds` "applies to clusters that use the instance
//! fleet configuration. When multiple Amazon EC2 subnet IDs are specified, Amazon EMR
//! evaluates them and launches instances in the optimal subnet" — the LIST is a set of
//! candidates for Amazon EMR to choose between, and choosing is something it does for an
//! instance FLEET: such a cluster reports the one subnet it was launched into
//! (`Ec2InstanceAttributes$Ec2SubnetId`) beside the candidates it was given
//! (`$RequestedEc2SubnetIds`, "Amazon EMR chooses the Amazon EC2 subnet with the best fit
//! from among the list"). A cluster whose capacity is stated as instance GROUPS, or in the
//! uniform instance-count-and-node-types form, runs in exactly ONE subnet: a launch of either
//! kind that names several is refused with HTTP 400 and `ValidationException`, and no cluster
//! is created for it, while one subnet — named in either member — is the single placement and
//! is served.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, and what a served
//! launch placed its cluster in is only ever read back through `DescribeCluster`.
//!
//! The rows differ along what the rule generalises over: the capacity form the launch states
//! (instance groups, instance fleets, the uniform form), how many subnets the list carries
//! (none, one, two, three) and which member names them.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};
use crate::refusal_messages::message;

/// The sentence Amazon EMR refuses a multi-subnet launch of a cluster that is not configured
/// with instance fleets with — fixed text, naming neither the subnets nor their number.
const SINGLE_SUBNET_SENTENCE: &str =
    "Only one subnet may be specified for clusters configured with instance groups or \
     instance count, master and slave instance type. Revise the configuration and resubmit.";

/// The instance type every collection below asks for, and the release every launch names.
const INSTANCE_TYPE: &str = "m5.xlarge";
const RELEASE_LABEL: &str = "emr-6.15.0";

/// Subnet ids of the documented shape. No Amazon EC2 is mounted here, so nothing resolves
/// them: what a served launch reports is the placement it RECORDED, which is this rule's
/// subject (whether the subnet exists is `tests/all/launch_reference_validation.rs`).
const SUBNETS: [&str; 3] = [
    "subnet-0a1b2c3d4e5f60001",
    "subnet-0a1b2c3d4e5f60002",
    "subnet-0a1b2c3d4e5f60003",
];

/// The three capacity forms `JobFlowInstancesConfig` states a cluster's capacity in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Groups,
    Fleets,
    Uniform,
}

impl Form {
    fn label(self) -> &'static str {
        match self {
            Self::Groups => "instance groups",
            Self::Fleets => "instance fleets",
            Self::Uniform => "instance count and node types",
        }
    }

    /// The `Instances` members that state this form's capacity.
    fn capacity(self) -> Value {
        match self {
            Self::Groups => json!({
                "InstanceGroups": [{
                    "Name": "primary",
                    "InstanceRole": "MASTER",
                    "InstanceType": INSTANCE_TYPE,
                    "InstanceCount": 1,
                }],
            }),
            Self::Fleets => json!({
                "InstanceFleets": [{
                    "InstanceFleetType": "MASTER",
                    "TargetOnDemandCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": INSTANCE_TYPE }],
                }],
            }),
            Self::Uniform => json!({
                "InstanceCount": 1,
                "MasterInstanceType": INSTANCE_TYPE,
            }),
        }
    }
}

/// One row: the capacity form, the subnets the launch names and how, and what the launch
/// earns.
struct Row {
    /// How many subnets `Ec2SubnetIds` carries, and `None` for a launch that omits the member.
    candidates: Option<usize>,
    /// Whether the launch names the single `Ec2SubnetId` member as well.
    names_single: bool,
    form: Form,
}

impl Row {
    /// The subnets this row's launch lists, in request order.
    fn listed(&self) -> Vec<&'static str> {
        self.candidates
            .map(|count| SUBNETS[..count].to_vec())
            .unwrap_or_default()
    }

    /// Whether Amazon EMR refuses this launch: a cluster that is not configured with instance
    /// fleets is launched into one subnet, so a candidate LIST of more than one is more
    /// placements than it has.
    fn refused(&self) -> bool {
        self.form != Form::Fleets && self.candidates.unwrap_or(0) > 1
    }

    /// The `RunJobFlow` request it sends.
    fn request(&self, name: &str) -> Value {
        let mut instances = json!({ "KeepJobFlowAliveWhenNoSteps": true });
        for (member, value) in self
            .form
            .capacity()
            .as_object()
            .cloned()
            .unwrap_or_default()
        {
            instances[member] = value;
        }
        if let Some(count) = self.candidates {
            instances["Ec2SubnetIds"] = json!(SUBNETS[..count]);
        }
        if self.names_single {
            instances["Ec2SubnetId"] = json!(SUBNETS[0]);
        }
        json!({
            "Name": name,
            "ReleaseLabel": RELEASE_LABEL,
            "JobFlowRole": INSTANCE_PROFILE,
            "ServiceRole": SERVICE_ROLE,
            "Instances": instances,
        })
    }

    fn case(&self) -> String {
        format!(
            "{} with {} listed subnet(s){}",
            self.form.label(),
            self.candidates
                .map_or_else(|| "no".to_string(), |count| count.to_string()),
            if self.names_single {
                " and Ec2SubnetId"
            } else {
                ""
            }
        )
    }
}

fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for form in [Form::Groups, Form::Fleets, Form::Uniform] {
        for candidates in [None, Some(0), Some(1), Some(2), Some(3)] {
            rows.push(Row {
                candidates,
                names_single: false,
                form,
            });
        }
        // The single member names the one placement outright, whichever form the capacity
        // took: it is a cluster in one subnet and is served.
        rows.push(Row {
            candidates: None,
            names_single: true,
            form,
        });
    }
    rows
}

/// How many clusters this account holds, as `ListClusters` reports them.
async fn cluster_count(emr: &Emr) -> usize {
    emr.ok("ListClusters", json!({})).await["Clusters"]
        .as_array()
        .map_or(0, Vec::len)
}

/// THE RULE over the whole table.
#[tokio::test]
async fn only_an_instance_fleet_launch_may_name_several_subnets() {
    let emr = Emr::new();

    for row in rows() {
        let case = row.case();
        let held = cluster_count(&emr).await;
        let (status, payload) = emr.call("RunJobFlow", row.request(&case)).await;

        if row.refused() {
            assert_refused(&case, status, &payload, "ValidationException");
            let said = message(&case, &payload);
            assert_eq!(
                said, SINGLE_SUBNET_SENTENCE,
                "case {case:?}: expected {SINGLE_SUBNET_SENTENCE:?}, got {payload}"
            );
            assert_eq!(
                cluster_count(&emr).await,
                held,
                "case {case:?}: a refused launch creates no cluster"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: the launch must be served, got {status} with {payload}"
        );
        let cluster_id = payload["JobFlowId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: RunJobFlow answers a JobFlowId, got {payload}"))
            .to_string();
        let cluster = emr.describe_cluster(&cluster_id).await;
        let attributes = at(&cluster, &["Ec2InstanceAttributes"]).clone();

        // The ONE subnet the cluster runs in: the single member where the launch named it,
        // and otherwise the first candidate of the list it was given.
        let listed = row.listed();
        let expected_one = if row.names_single {
            Some(SUBNETS[0])
        } else {
            listed.first().copied()
        };
        assert_eq!(
            attributes["Ec2SubnetId"].as_str(),
            expected_one,
            "case {case:?}: expected Ec2SubnetId {expected_one:?}, got {cluster}"
        );

        // And the candidates it was GIVEN: the list where it named one, and otherwise the one
        // subnet it named outright.
        let expected_requested: Vec<&str> = if row.candidates.is_some() {
            listed
        } else if row.names_single {
            vec![SUBNETS[0]]
        } else {
            Vec::new()
        };
        let requested: Vec<&str> = attributes["RequestedEc2SubnetIds"]
            .as_array()
            .map(|ids| ids.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            requested, expected_requested,
            "case {case:?}: expected RequestedEc2SubnetIds {expected_requested:?}, got {cluster}"
        );
    }
}
