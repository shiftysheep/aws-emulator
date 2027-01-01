// SPDX-License-Identifier: CC0-1.0

//! The AMI SELECTION a compute environment carries: what `computeResources.ec2Configuration`
//! stores, and what an environment that states none is created with.
//!
//! Two RULES under test, both over `CreateComputeEnvironment` and read back through
//! `DescribeComputeEnvironments`:
//!
//! * **an `ec2Configuration` entry's `imageType` is stored as the request wrote it, whatever its
//!   length.** The model declares `@length(min: 1, max: 256)` on the member
//!   (`smithy_query(query="shape",shape="Ec2Configuration")`), but AWS Batch does not hold the
//!   value to that bound: a create carrying image types at and past it is accepted, settles
//!   `VALID`, and reads every value back verbatim. What the member still is is `@required`, which
//!   is a different rule — an entry that states none is refused, because there is no selection to
//!   store.
//! * **an environment Batch orchestrates with Amazon EKS that states no `ec2Configuration` at all
//!   is created with the EKS default selection.** `Ec2Configuration`'s own doc: "If
//!   `Ec2Configuration` isn't specified, the default is `ECS_AL2023` … for EC2 (ECS) compute
//!   environments and `EKS_AL2023` … for EKS compute environments", so the read reports that
//!   image type at the Kubernetes version the environment's nodes join — and an environment that
//!   stated a selection of its own keeps exactly the one it stated.
//!
//! The rows differ along what each rule generalises over: for the first, the LENGTH of the value
//! (the modelled minimum, one short of the maximum, the maximum itself, one past it, far past it),
//! its ALPHABET (ASCII and non-ASCII, whose characters and bytes differ in number) and the compute
//! type of the environment carrying it (every `CRType` an AMI selection can arrive on, the two
//! Fargate spellings included), so no row's verdict comes from the one recorded value; for the
//! second, whether the create stated a selection and which orchestration it asked for.
//!
//! An `ec2Configuration` on FARGATE capacity is part of the first rule: the member's doc advises
//! against stating it there, but guidance is not a modelled constraint and no error is modelled
//! for the combination, so the create is accepted and the entries are stored and read back like
//! any other compute type's (`state::fargate_inapplicable_compute_resource_detail` names the
//! members a Fargate create IS held to, and the AMI selection is not one of them).
//!
//! Nothing here asserts on the wall clock: the settle is polled for the CONDITION
//! (`crate::job_lifecycle::poll_interval`) under a generous number of looks.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{
    batch_service_role, describe_compute_environment, error_code, poll_interval, Batch,
};

/// The maximum length the model declares for `Ec2Configuration$imageType`
/// (`smithy_query(query="shape",shape="Ec2Configuration")`: `@length(min: 1, max: 256)`), which
/// the rows sit at and around. Written out here rather than imported, so the rule is asserted
/// against the model's number and not against the implementation's.
const MODELLED_IMAGE_TYPE_MAX: usize = 256;

/// How many times [`until_valid`] looks before it gives up: each look waits one
/// [`poll_interval`], a tenth of a clock-owed span, so this is many spans of headroom on a
/// loaded machine.
const VALID_POLLS: usize = 240;

/// Poll `name` until `DescribeComputeEnvironments` reports it `VALID` and answer that record.
async fn until_valid(batch: &Batch, case: &str, name: &str) -> Value {
    for _ in 0..VALID_POLLS {
        let detail = describe_compute_environment(batch, name).await;
        if detail["status"].as_str() == Some(state::STATUS_VALID) {
            return detail;
        }
        tokio::time::sleep(poll_interval()).await;
    }
    let detail = describe_compute_environment(batch, name).await;
    panic!("case {case}: expected the compute environment to settle VALID, got {detail}");
}

/// The `ec2Configuration` entries `DescribeComputeEnvironments` reports for `name`.
async fn described_entries(batch: &Batch, name: &str) -> Vec<Value> {
    describe_compute_environment(batch, name).await["computeResources"]["ec2Configuration"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A create of the `MANAGED` environment `name` whose compute resources are `resources`.
async fn create(batch: &Batch, name: &str, resources: Value) -> (u16, Value) {
    batch
        .call(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": name,
                "type": "MANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "computeResources": resources,
            }),
        )
        .await
}

/// The compute resources of `compute_type`, carrying `entries` as their AMI selection.
fn resources(compute_type: &str, entries: Value) -> Value {
    json!({
        "type": compute_type,
        "maxvCpus": 16,
        "subnets": ["subnet-ami-selection"],
        "securityGroupIds": ["sg-ami-selection"],
        "ec2Configuration": entries,
    })
}

/// RULE: an `ec2Configuration` entry's `imageType` is stored and read back verbatim whatever its
/// length — the modelled `@length(max: 256)` is not a bound this service holds the member to —
/// while an entry that states no `imageType` at all is refused, the member being `@required`.
#[tokio::test]
async fn an_image_type_is_stored_whatever_its_length() {
    let batch = Batch::new();

    // (case, the value the entry carries, the compute type of the environment carrying it). The
    // lengths are the modelled minimum, one short of the modelled maximum, the maximum itself,
    // one past it and far past it; two rows carry non-ASCII text, whose characters and bytes
    // differ in number, and the rows are split across every compute type an AMI selection can
    // arrive on, both Fargate spellings included.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a documented image type",
            "ECS_AL2023".to_string(),
            "EC2",
        ),
        (
            "one character, the modelled minimum",
            "A".to_string(),
            "EC2",
        ),
        (
            "one character short of the modelled maximum",
            "B".repeat(MODELLED_IMAGE_TYPE_MAX - 1),
            "SPOT",
        ),
        (
            "exactly the modelled maximum",
            "C".repeat(MODELLED_IMAGE_TYPE_MAX),
            "SPOT",
        ),
        (
            "one character past the modelled maximum",
            "D".repeat(MODELLED_IMAGE_TYPE_MAX + 1),
            "SPOT",
        ),
        (
            "far past the modelled maximum",
            "E".repeat(MODELLED_IMAGE_TYPE_MAX * 4),
            "EC2",
        ),
        (
            "non-ASCII text past the modelled maximum in characters",
            "é".repeat(MODELLED_IMAGE_TYPE_MAX + 1),
            "EC2",
        ),
        (
            "non-ASCII text past the modelled maximum in bytes alone",
            "✦".repeat(MODELLED_IMAGE_TYPE_MAX / 2),
            "SPOT",
        ),
        (
            "exactly the modelled maximum, on Fargate capacity",
            "F".repeat(MODELLED_IMAGE_TYPE_MAX),
            "FARGATE",
        ),
        (
            "one character past the modelled maximum, on Fargate Spot capacity",
            "G".repeat(MODELLED_IMAGE_TYPE_MAX + 1),
            "FARGATE_SPOT",
        ),
    ];

    for (index, (case, value, compute_type)) in rows.iter().enumerate() {
        let name = format!("ce-image-type-{index}");
        // Two entries, so the member is judged wherever it arrives in the list and not only at
        // its head: a documented selection beside the row's own value.
        let (status, answered) = create(
            &batch,
            &name,
            resources(
                compute_type,
                json!([{"imageType": "ECS_AL2023"}, {"imageType": value}]),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: an imageType of {} characters must be accepted, got {status} {answered}",
            value.chars().count()
        );

        let settled = until_valid(&batch, case, &name).await;
        let entries = settled["computeResources"]["ec2Configuration"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            entries.len(),
            2,
            "case {case}: expected the two entries the create carried, got {settled}"
        );
        assert_eq!(
            entries[1]["imageType"].as_str(),
            Some(value.as_str()),
            "case {case}: expected the imageType the create carried, got {settled}"
        );
    }

    // The member is `@required`, which the length rule does not touch: an entry that names no
    // image type describes no selection at all, so the create is refused and nothing is stored.
    let name = "ce-image-type-absent";
    let (status, answered) = create(&batch, name, resources("EC2", json!([{}]))).await;
    assert_eq!(
        status, 400,
        "case an entry naming no imageType: expected the create to be refused, got {status} \
         {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "ClientException",
        "case an entry naming no imageType: expected this service's client refusal, got {answered}"
    );
    let described = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
    assert_eq!(
        described["computeEnvironments"].as_array().map(Vec::len),
        Some(0),
        "case an entry naming no imageType: a refused create stores no compute environment, got \
         {described}"
    );
}

/// RULE: an environment Batch orchestrates with Amazon EKS that states no `ec2Configuration` is
/// created with the EKS default image type, reported at the Kubernetes version its nodes join;
/// an environment that stated a selection keeps exactly the one it stated, and an environment
/// Batch orchestrates with Amazon ECS is given no selection it did not ask for.
#[tokio::test]
async fn an_eks_environment_that_states_no_selection_is_created_with_the_eks_default() {
    let batch = Batch::new();
    let cluster = format!(
        "arn:aws:eks:us-east-1:{}:cluster/batch-ami-selection",
        engine::EMULATOR_ACCOUNT_ID
    );

    /// One row: what the create stated, and what the read must report for it.
    struct Row {
        case: &'static str,
        /// Whether the environment is bound to an Amazon EKS cluster.
        eks: bool,
        /// The `ec2Configuration` the create carried, absent where the row states none.
        stated: Option<Value>,
        /// The entries the read must report.
        expected: Vec<Value>,
    }

    // The version an entry that names none is reported at: the one the nodes join, which with no
    // Amazon EKS mounted to answer for the cluster is the newest version Batch supports
    // (`state::latest_supported_kubernetes_version`).
    let version = state::latest_supported_kubernetes_version();
    let rows = [
        Row {
            case: "an EKS environment stating no selection",
            eks: true,
            stated: None,
            expected: vec![json!({
                "imageType": state::EKS_DEFAULT_IMAGE_TYPE,
                "imageKubernetesVersion": &version,
            })],
        },
        Row {
            case: "an EKS environment stating an empty selection",
            eks: true,
            stated: Some(json!([])),
            expected: vec![json!({
                "imageType": state::EKS_DEFAULT_IMAGE_TYPE,
                "imageKubernetesVersion": &version,
            })],
        },
        Row {
            case: "an EKS environment stating its own selection",
            eks: true,
            stated: Some(json!([{"imageType": "EKS_AL2", "imageKubernetesVersion": "1.33"}])),
            expected: vec![json!({"imageType": "EKS_AL2", "imageKubernetesVersion": "1.33"})],
        },
        Row {
            case: "an ECS environment stating no selection",
            eks: false,
            stated: None,
            expected: Vec::new(),
        },
        Row {
            case: "an ECS environment stating its own selection",
            eks: false,
            stated: Some(json!([{"imageType": "ECS_AL2023"}])),
            expected: vec![json!({"imageType": "ECS_AL2023"})],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let name = format!("ce-default-ami-{index}");
        let mut compute_resources = json!({
            "type": "EC2",
            "maxvCpus": 16,
            "subnets": ["subnet-ami-default"],
            "securityGroupIds": ["sg-ami-default"],
        });
        if let Some(stated) = &row.stated {
            compute_resources["ec2Configuration"] = stated.clone();
        }
        let mut request = json!({
            "computeEnvironmentName": &name,
            "type": "MANAGED",
            "state": "ENABLED",
            "serviceRole": batch_service_role(),
            "computeResources": compute_resources,
        });
        if row.eks {
            request["eksConfiguration"] = json!({
                "eksClusterArn": &cluster,
                "kubernetesNamespace": "batch-jobs",
            });
        }
        let (status, answered) = batch.call("/v1/createcomputeenvironment", request).await;
        assert_eq!(
            status, 200,
            "case {}: expected the create to be accepted, got {status} {answered}",
            row.case
        );
        until_valid(&batch, row.case, &name).await;

        let entries = described_entries(&batch, &name).await;
        assert_eq!(
            entries, row.expected,
            "case {}: expected the AMI selection {:?}, got {entries:?}",
            row.case, row.expected
        );
    }
}
