// SPDX-License-Identifier: CC0-1.0

//! The analysis fixtures two sibling Compute Optimizer suites of this target share — and the
//! husk of the page-tail suite that used to live beside them.
//!
//! What it drove: the page tail every BOUNDARY-paged reader of Compute Optimizer shares — a page
//! starts at the item the request's `nextToken` names, reports at most the places `maxResults`
//! asks for, hands out a token exactly while the selected sequence continues, and refuses a value
//! no walk of that reader minted with the one sentence this service words for it — over eight
//! readers, with every service that owns the analysed resources mounted on one engine.
//!
//! Why the tests are gone rather than kept: that rule is pinned, over a WIDER table, by the suite
//! of the crate that owns it —
//! `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/shared_paging_rules.rs`
//! walks the twelve paginated readers of this service (a superset of the eight here) over the page
//! sizes the rule generalises over, asserts the token each walk mints resumes that walk and no
//! other, and asserts the one refusal sentence, driving every reader over the same wire through
//! that crate's harness; its neighbours
//! `offset_paged_resume_on_the_assembled_emulator.rs` and the per-reader
//! `*_page_boundary.rs` suites pin the resume half against live inventory. This target, by
//! contrast, links every service crate of the workspace into ONE binary, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures — a
//! binary that does not link blocks every release. So the duplicate copy of a rule another suite
//! already pins is what gives way.
//!
//! What stays here is only what OTHER suites of this target call: the Auto Scaling groups the
//! summaries suite analyses and the CloudWatch series the live-inventory paging suite seeds. They
//! live in one place so no two suites can differ in what the analysis is computed over.

use std::sync::Arc;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use service_com_amazonaws_ec2_amazonec2 as ec2;

/// The Region every request of the suites below is signed for: the SigV4 credential scope is what
/// routes a request and names the regional endpoint it addressed.
const REGION: &str = "us-east-1";

/// The one account this emulator presents, and so the account that owns every resource here.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Availability Zone the analysed resources are in, and so the Region they are reported at.
const VOLUME_ZONE: &str = "us-east-1a";

/// Put Auto Scaling groups into the store that OWNS them — Amazon EC2 Auto Scaling's own group
/// store — each holding one of the account's analysed Amazon EC2 instances, so Compute Optimizer
/// has more than one group to page over.
///
/// A group is a resource Amazon EC2 Auto Scaling owns, so a fixture that needs the account to
/// have one writes it there, exactly as a fixture that needs an instance writes one into Amazon
/// EC2's store: the recommendation reader then analyses the groups the account really owns.
///
/// `pub(crate)` because `tests/all/` is ONE crate root and the summaries suite needs the same
/// groups: a suite that writes its own would drift in what the analysis is computed over.
pub(crate) fn register_auto_scaling_groups(
    engine: &Arc<engine::InMemoryEngine>,
    members: &[(&str, &str)],
) {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the engine bears Amazon EC2 Auto Scaling's state");
    let mut store = state.lock();
    for (index, (name, instance_id)) in members.iter().enumerate() {
        let group_id = format!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f{index}");
        store.groups.insert(
            (*name).to_string(),
            autoscaling::state::StoredGroup {
                name: (*name).to_string(),
                arn: autoscaling::state::group_arn(REGION, &group_id, name),
                region: REGION.to_string(),
                launch_configuration_name: None,
                launch_template: Some(autoscaling::ops::types::LaunchTemplateSpecification {
                    launch_template_name: Some(format!("{name}-template")),
                    ..Default::default()
                }),
                mixed_instances_policy: None,
                requirements_instance_type: None,
                min_size: 1,
                max_size: 4,
                desired_capacity: 1,
                default_cooldown: autoscaling::state::DEFAULT_COOLDOWN_SECONDS,
                availability_zones: vec![VOLUME_ZONE.to_string()],
                availability_zone_ids: None,
                load_balancer_names: None,
                target_group_arns: None,
                // Attached to nothing, so the group's create made no attachment that the
                // Elastic Load Balancing health check is waived for.
                attached_at_create: std::collections::BTreeSet::new(),
                health_check_type: autoscaling::state::DEFAULT_HEALTH_CHECK_TYPE.to_string(),
                health_check_grace_period: None,
                placement_group: None,
                vpc_zone_identifier: None,
                termination_policies: vec![
                    autoscaling::state::DEFAULT_TERMINATION_POLICY.to_string(),
                ],
                new_instances_protected_from_scale_in: false,
                service_linked_role_arn: format!(
                    "arn:aws:iam::{ACCOUNT}:role/aws-service-role/autoscaling.amazonaws.com/\
                     AWSServiceRoleForAutoScaling"
                ),
                max_instance_lifetime: None,
                capacity_rebalance: None,
                context: None,
                desired_capacity_type: None,
                default_instance_warmup: None,
                traffic_sources: None,
                instance_maintenance_policy: None,
                availability_zone_distribution: None,
                availability_zone_impairment_policy: None,
                capacity_reservation_specification: None,
                instance_lifecycle_policy: None,
                operator: None,
                deletion_protection: None,
                tags: Vec::new(),
                status: None,
                created_time: std::time::SystemTime::now(),
                instances: vec![autoscaling::state::StoredInstance {
                    instance_id: (*instance_id).to_string(),
                    availability_zone: VOLUME_ZONE.to_string(),
                    lifecycle_state: autoscaling::state::LIFECYCLE_IN_SERVICE.to_string(),
                    health_status: autoscaling::state::HEALTH_STATUS_HEALTHY.to_string(),
                    launch_configuration_name: None,
                    launch_template: None,
                    // The type Amazon EC2 holds for the same instance, which is the type this
                    // group launches.
                    instance_type: instance_type_of(engine, instance_id),
                    image_id: None,
                    protected_from_scale_in: false,
                    launched_at: std::time::SystemTime::now(),
                    launch_sequence: index as u64,
                    transition_due: None,
                    health_check_due: None,
                    pending_lifecycle_actions: Vec::new(),
                    held_step: None,
                    load_balancer_registration_withheld: false,
                    arrived_from: autoscaling::state::LifecycleEndpoint::Ec2,
                }],
                cooldown_until: None,
                cooldown_started: None,
                pending_capacity: None,
                owes_launch: false,
                launch_retry_due: None,
                lifecycle_hooks: autoscaling::state::LifecycleHooks::default(),
                notification_configurations:
                    autoscaling::state::NotificationConfigurations::default(),
                warm_pool: None,
                suspended_processes: autoscaling::state::SuspendedProcesses::default(),
                scheduled_actions: autoscaling::state::ScheduledActions::default(),
                enabled_metrics: autoscaling::state::EnabledMetrics::default(),
                refused_registrations: autoscaling::state::RefusedRegistrations::default(),
            },
        );
    }
}

/// The instance type Amazon EC2 holds for `instance_id`, read from the store that owns the
/// instance so a group's member and Amazon EC2's own record cannot state two types.
fn instance_type_of(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) -> Option<String> {
    let state = ec2::state::service_state(&**engine).expect("the engine bears Amazon EC2's state");
    let store = state.lock();
    store
        .instances
        .get(instance_id)
        .map(|record| record.instance_type.clone())
}

/// Write datapoints straight into the CloudWatch metric store, the way the AWS service that
/// OWNS the metric writes them: `PutMetricData` refuses a namespace beginning with `AWS/`, and
/// the utilization Compute Optimizer analyses is exactly such a series.
///
/// `pub(crate)` because `tests/all/` is ONE crate root and the live-inventory paging suite
/// seeds the same kind of series: a suite that writes its own seeder can drift in what
/// utilization it publishes, so this one is shared instead.
pub(crate) fn seed_series(
    engine: &Arc<engine::InMemoryEngine>,
    namespace: &str,
    metric_name: &str,
    dimensions: &[(&str, &str)],
    unit: Option<&str>,
    at_secs: f64,
    values: &[f64],
) {
    let key = cloudwatch::MetricKey {
        namespace: namespace.to_string(),
        metric_name: metric_name.to_string(),
        dimensions: dimensions
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
    };
    let data: Vec<cloudwatch::StoredDatum> = values
        .iter()
        .map(|value| cloudwatch::StoredDatum {
            timestamp_secs: at_secs,
            sample_count: 1.0,
            sum: *value,
            minimum: *value,
            maximum: *value,
            unit: unit.map(ToString::to_string),
            // The default `StorageResolution` of a published datum.
            storage_resolution: 60,
        })
        .collect();
    engine
        .state::<cloudwatch::ComAmazonawsCloudwatchGraniteserviceversion20100801State>()
        .lock()
        .append_datapoints(key, data)
        .expect("the metric store has room for the seeded series");
}
