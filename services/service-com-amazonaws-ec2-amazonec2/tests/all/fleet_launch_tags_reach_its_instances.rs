// SPDX-License-Identifier: CC0-1.0

//! The tags a FLEET's launch source asks for on the resources its launches create reach those
//! resources — end to end over the wire the service speaks (`ec2Query`, through the shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: **"the tags to apply to the resources that are created during instance
//! launch" (`RequestLaunchTemplateData$TagSpecifications`) are applied per resource type to the
//! resources of that type a launch from that version creates, whoever made the launch** — so an
//! instance a fleet places from a launch-template version carries the version's `instance`
//! entries and the volume that launch creates carries its `volume` entries, exactly as they do
//! for a `RunInstances` naming the same version ([`super::launch_tags_reach_the_created_resources`]
//! is that reading from the launch's own side). A fleet that describes its launches with its own
//! launch specifications instead carries them the same way, from the one resource type such a
//! specification may tag: "currently, the only resource type that is supported is `instance`"
//! (`SpotFleetTagSpecification$ResourceType`). Where the fleet's REQUEST names `instance` tags
//! too, both sources reach the instance and the request — the nearer source — wins a key both
//! spell.
//!
//! The rows span what the rule generalises over: which fleet API placed the launch
//! (`RequestSpotFleet` and `CreateFleet`), which source described it (a launch-template version
//! and a fleet's own launch specification), which purchase option the pool places under (Spot,
//! through a Spot Instance request, and On-Demand, launched directly), which documented resource
//! types the source names, how many tags an entry carries and whether one of them carries the
//! empty value, how much capacity the fleet places, and whether the pool is narrowed by an
//! override. No row is the specification: every id and every expectation is read back out of the
//! emulator's own state.
//!
//! THE RULE'S BOUND, in the second suite below: the resources a launch creates RETAIN its
//! entries, so a launch source may not ask a resource to carry more tags than a resource may hold
//! ("each resource can have up to 50 tags") nor a tag longer than EC2 documents — the fleet
//! request naming such a source is refused, exactly as a `RunInstances` from the same
//! launch-template version is. Each bound is driven at its published value, one past it, on more
//! than one resource type, and from both launch sources and both fleet APIs.

use std::collections::BTreeMap;
use std::time::Instant;

use ec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use ec2::state::{MAX_TAGS_PER_RESOURCE, MAX_TAG_VALUE_CHARS};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, element, elements, error_code, filters, indexed, poll_deadline, POLL_INTERVAL,
};
use super::wire::{child, child_text, document, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The ARN of the IAM role a Spot Fleet request grants the fleet; the account is this
/// emulator's, since the Spot Fleet service assumes the role on the caller's behalf.
const FLEET_ROLE: &str = "arn:aws:iam::000000000000:role/aws-ec2-spot-fleet-tagging-role";

/// The instance type every pool of this suite launches.
const INSTANCE_TYPE: &str = "t3.micro";

/// One `(name, value)` request parameter.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One `SpotFleetRequestConfig.<member>` parameter.
fn c(member: &str, value: &str) -> (String, String) {
    p(&format!("SpotFleetRequestConfig.{member}"), value)
}

/// An AMI of the published catalog a fresh account can already see: read out of the service's
/// OWN state rather than written here, because a launch must name an image the account resolves.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// One call that must be served, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The `<list>.N.*` fields of a tag-specification list, under `prefix` — the launch data's own
/// prefix for a launch template, and the empty one for a request's own list. `list` is the key
/// the member is serialised under, which is the member's `@ec2QueryName` where it carries one
/// (`TagSpecificationSet` on `SpotFleetLaunchSpecification`) and its capitalised `@xmlName`
/// otherwise (`TagSpecification`).
fn tag_specifications(
    prefix: &str,
    list: &str,
    entries: &[(&str, &[(&str, &str)])],
) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (index, (resource_type, tags)) in (1..).zip(entries) {
        if tags.is_empty() {
            continue;
        }
        params.push(p(
            &format!("{prefix}{list}.{index}.ResourceType"),
            resource_type,
        ));
        for (at, (key, value)) in (1..).zip(*tags) {
            params.push(p(&format!("{prefix}{list}.{index}.Tag.{at}.Key"), key));
            params.push(p(&format!("{prefix}{list}.{index}.Tag.{at}.Value"), value));
        }
    }
    params
}

/// The tags one reported item carries: the `(key, value)` pairs of its own `tagSet`.
fn tags_of(item: roxmltree::Node<'_, '_>) -> BTreeMap<String, String> {
    set_items(item, "tagSet")
        .into_iter()
        .map(|tag| {
            (
                child_text(tag, "key").unwrap_or_default(),
                child_text(tag, "value").unwrap_or_default(),
            )
        })
        .collect()
}

/// The `(id -> tags)` map a report carries: the entries of its `<{set}>` list, each keyed by the
/// `<{id}>` member it reports. Read off the TREE so each entry's own `tagSet` stays with it.
fn reported_tag_sets(
    case: &str,
    body: &str,
    set: &str,
    id: &str,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let parsed = document(case, body);
    let Some(list) = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == set)
    else {
        return BTreeMap::new();
    };
    list.children()
        .filter(roxmltree::Node::is_element)
        .filter_map(|item| Some((child_text(item, id)?, tags_of(item))))
        .collect()
}

/// The tags `DescribeInstances` reports for `instance_id` — the reader a client inspecting a
/// fleet's instance uses.
async fn instance_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, String> {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &indexed("InstanceId", &[instance_id]),
    )
    .await;
    reported_tag_sets(case, &body, "instancesSet", "instanceId")
        .remove(instance_id)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeInstances reports {instance_id}"))
}

/// The `(volume id -> tags)` map `DescribeVolumes` reports for the volumes attached to
/// `instance_id`.
async fn volume_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let body = ok(
        router,
        case,
        "DescribeVolumes",
        &filters(&[("attachment.instance-id", &[instance_id])]),
    )
    .await;
    reported_tag_sets(case, &body, "volumeSet", "volumeId")
}

/// One launch template whose version carries `entries`, as its `LaunchTemplateId`.
async fn launch_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    entries: &[(&str, &[(&str, &str)])],
) -> String {
    let mut params = vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", &image_id()),
        p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
    ];
    params.extend(tag_specifications(
        "LaunchTemplateData.",
        "TagSpecification",
        entries,
    ));
    let created = ok(router, case, "CreateLaunchTemplate", &params).await;
    element(&created, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no launchTemplateId in {created}"))
}

/// One subnet of a VPC of this account, for the row whose override narrows its pool to one.
async fn subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = ok(router, case, "CreateVpc", &[p("CidrBlock", "10.83.0.0/16")]).await;
    let vpc_id =
        element(&vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId in {vpc}"));
    let created = ok(
        router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", &vpc_id),
            p("CidrBlock", "10.83.1.0/24"),
            p("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    element(&created, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: no subnetId in {created}"))
}

/// The instances `DescribeSpotFleetInstances` reports as active for `fleet_id`.
async fn active_instances(router: &MultiServiceRouter, case: &str, fleet_id: &str) -> Vec<String> {
    let body = ok(
        router,
        case,
        "DescribeSpotFleetInstances",
        &[p("SpotFleetRequestId", fleet_id)],
    )
    .await;
    let parsed = document(case, &body);
    let Some(set) = child(parsed.root_element(), "activeInstanceSet") else {
        return Vec::new();
    };
    set.children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .filter_map(|item| child_text(item, "instanceId"))
        .collect()
}

/// Look again until the fleet reports `wanted` active instances, or [`poll_deadline`] passes:
/// what is waited on is the fleet's own report, never a span of time — a Spot Fleet's capacity
/// is fulfilled by the service's clock, and all the deadline bounds is a hang.
async fn placed_instances(
    router: &MultiServiceRouter,
    case: &str,
    fleet_id: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let reported = active_instances(router, case, fleet_id).await;
        if reported.len() == wanted {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the fleet {fleet_id} never reported {wanted} active instance(s), \
             last reported {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Which fleet API one row places its capacity with, and how it describes the launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placed {
    /// `RequestSpotFleet` with `LaunchTemplateConfigs`: the pool is a launch-template version,
    /// narrowed by an override naming a subnet where the row asks for one.
    SpotFleetFromTemplate { with_a_subnet_override: bool },
    /// `RequestSpotFleet` with the fleet's own `LaunchSpecifications`, whose one taggable
    /// resource is the instance.
    SpotFleetFromSpecification,
    /// `CreateFleet` from a launch-template version, placing capacity of the named purchase
    /// option: a Spot pool goes through a Spot Instance request, an On-Demand pool is launched
    /// directly, and the two are the two arms of the fleet's placement.
    Ec2Fleet { capacity_type: &'static str },
}

/// One row: what the launch source declares, how the capacity is placed, and what each resource
/// the launch creates must end up carrying.
struct Row {
    case: &'static str,
    placed: Placed,
    /// How many units of capacity the fleet asks for, which is one instance per unit here.
    capacity: usize,
    /// The `instance` entries the LAUNCH SOURCE declares.
    source_instance_tags: &'static [(&'static str, &'static str)],
    /// The `volume` entries it declares, where it can declare any.
    source_volume_tags: &'static [(&'static str, &'static str)],
    /// The `instance` entries the fleet's own REQUEST declares beside them.
    request_instance_tags: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        // One unit of Spot capacity from a template that tags both the instance and the volume
        // the launch creates: the recorded shape, where only the launch template can tag what
        // the fleet launches.
        Row {
            case: "a Spot Fleet pool from a template tagging its instance and its volume",
            placed: Placed::SpotFleetFromTemplate {
                with_a_subnet_override: false,
            },
            capacity: 1,
            source_instance_tags: &[("owner", "the-launch-template")],
            source_volume_tags: &[("owner", "the-templates-volume")],
            request_instance_tags: &[],
        },
        // Two units, from a pool an override narrows to a subnet, with two instance tags — one
        // of them carrying the empty value a tag may carry.
        Row {
            case: "a Spot Fleet pool narrowed by a subnet override, two instances, two tags",
            placed: Placed::SpotFleetFromTemplate {
                with_a_subnet_override: true,
            },
            capacity: 2,
            source_instance_tags: &[("stage", "test"), ("note", "")],
            source_volume_tags: &[],
            request_instance_tags: &[],
        },
        // The fleet's OWN launch specification as the source, whose one taggable resource is
        // the instance.
        Row {
            case: "a Spot Fleet pool from the fleet's own launch specification",
            placed: Placed::SpotFleetFromSpecification,
            capacity: 1,
            source_instance_tags: &[("owner", "the-launch-specification")],
            source_volume_tags: &[],
            request_instance_tags: &[],
        },
        // An EC2 Fleet's On-Demand pool, which is launched directly rather than through a Spot
        // Instance request, with the fleet's own `instance` specifications beside the
        // template's — including a key both spell, which the request wins.
        Row {
            case: "an EC2 Fleet On-Demand pool from a template, beside the fleet's own tags",
            placed: Placed::Ec2Fleet {
                capacity_type: "on-demand",
            },
            capacity: 2,
            source_instance_tags: &[("owner", "the-launch-template"), ("stage", "from-template")],
            source_volume_tags: &[("owner", "the-templates-volume")],
            request_instance_tags: &[("stage", "from-the-fleet"), ("fleet", "its-own")],
        },
        // ...and an EC2 Fleet's Spot pool, the other arm of the same placement.
        Row {
            case: "an EC2 Fleet Spot pool from a template tagging its instance and its volume",
            placed: Placed::Ec2Fleet {
                capacity_type: "spot",
            },
            capacity: 1,
            source_instance_tags: &[("owner", "the-launch-template")],
            source_volume_tags: &[("owner", "the-templates-volume")],
            request_instance_tags: &[],
        },
    ]
}

/// A declared tag set as the map the assertions compare against.
fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The entries the launch source and the request together ask for on the INSTANCE, with the
/// request's winning a key both spell.
fn asked_instance_tags(row: &Row) -> BTreeMap<String, String> {
    let mut tags = expected(row.source_instance_tags);
    tags.extend(expected(row.request_instance_tags));
    tags
}

/// The template's `TagSpecifications` entries for one row, as the list a create carries.
fn source_entries(row: &Row) -> Vec<(&'static str, &'static [(&'static str, &'static str)])> {
    let mut entries: Vec<(&str, &[(&str, &str)])> = Vec::new();
    if !row.source_instance_tags.is_empty() {
        entries.push(("instance", row.source_instance_tags));
    }
    if !row.source_volume_tags.is_empty() {
        entries.push(("volume", row.source_volume_tags));
    }
    entries
}

/// Place one row's capacity and answer the instances the fleet launched.
async fn place(router: &MultiServiceRouter, row: &Row, index: usize) -> Vec<String> {
    let case = row.case;
    let entries = source_entries(row);
    match row.placed {
        Placed::SpotFleetFromTemplate {
            with_a_subnet_override,
        } => {
            let template_id = launch_template(
                router,
                case,
                &format!("fleet-launch-tags-{index}"),
                &entries,
            )
            .await;
            let mut params = vec![
                c("IamFleetRole", FLEET_ROLE),
                c("TargetCapacity", &row.capacity.to_string()),
                c(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                    &template_id,
                ),
                // "You must specify a value, otherwise the request fails"
                // (`FleetLaunchTemplateSpecification$Version`).
                c(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                    "$Default",
                ),
            ];
            if with_a_subnet_override {
                let subnet_id = subnet(router, case).await;
                params.push(c(
                    "LaunchTemplateConfigs.1.Overrides.1.SubnetId",
                    &subnet_id,
                ));
            }
            let body = ok(router, case, "RequestSpotFleet", &params).await;
            let fleet_id = element(&body, "spotFleetRequestId")
                .unwrap_or_else(|| panic!("case {case:?}: no spotFleetRequestId in {body}"));
            placed_instances(router, case, &fleet_id, row.capacity).await
        }
        Placed::SpotFleetFromSpecification => {
            let mut params = vec![
                c("IamFleetRole", FLEET_ROLE),
                c("TargetCapacity", &row.capacity.to_string()),
                c("LaunchSpecifications.1.ImageId", &image_id()),
                c("LaunchSpecifications.1.InstanceType", INSTANCE_TYPE),
            ];
            for (name, value) in tag_specifications("", "TagSpecificationSet", &entries) {
                params.push(c(&format!("LaunchSpecifications.1.{name}"), &value));
            }
            let body = ok(router, case, "RequestSpotFleet", &params).await;
            let fleet_id = element(&body, "spotFleetRequestId")
                .unwrap_or_else(|| panic!("case {case:?}: no spotFleetRequestId in {body}"));
            placed_instances(router, case, &fleet_id, row.capacity).await
        }
        Placed::Ec2Fleet { capacity_type } => {
            let template_id = launch_template(
                router,
                case,
                &format!("fleet-launch-tags-{index}"),
                &entries,
            )
            .await;
            let mut params = vec![
                p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                    &template_id,
                ),
                // "You must specify a value, otherwise the request fails"
                // (`FleetLaunchTemplateSpecificationRequest$Version`).
                p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                    "$Default",
                ),
                // "`instant` — the EC2 Fleet places a synchronous one-time request": the
                // instances are the call's own answer, so nothing is polled for them.
                p("Type", "instant"),
                p(
                    "TargetCapacitySpecification.TotalTargetCapacity",
                    &row.capacity.to_string(),
                ),
                p(
                    "TargetCapacitySpecification.DefaultTargetCapacityType",
                    capacity_type,
                ),
            ];
            params.extend(tag_specifications(
                "",
                "TagSpecification",
                &[("instance", row.request_instance_tags)],
            ));
            let body = ok(router, case, "CreateFleet", &params).await;
            document(case, &body)
                .descendants()
                .filter(|node| node.is_element() && node.tag_name().name() == "instanceIds")
                .flat_map(|set| {
                    set.children()
                        .filter(roxmltree::Node::is_element)
                        .map(|node| node.text().unwrap_or_default().to_string())
                        .collect::<Vec<String>>()
                })
                .collect()
        }
    }
}

/// THE RULE: the tags a fleet's launch source names for the resources a launch creates are on
/// those resources, per type, whichever fleet API placed the launch.
#[tokio::test]
async fn a_fleets_launch_source_tags_the_resources_its_launches_create() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let (router, _engine) = super::ec2_query::emulator();
        let launched = place(&router, &row, index).await;
        assert_eq!(
            launched.len(),
            row.capacity,
            "case {case:?}: expected the fleet to launch {} instance(s), got {launched:?}",
            row.capacity
        );

        let wanted = asked_instance_tags(&row);
        for instance_id in &launched {
            let reported = instance_tags(&router, case, instance_id).await;
            for (key, value) in &wanted {
                assert_eq!(
                    reported.get(key),
                    Some(value),
                    "case {case:?}: expected {instance_id} to carry {key}={value:?} from the \
                     launch source, its tags are {reported:?}"
                );
            }
            // Per TYPE: an entry naming the volume names a resource that is not the instance,
            // so its tags are not the instance's — a key only the `volume` entries spell is
            // absent from the instance.
            for (key, value) in row.source_volume_tags {
                assert_ne!(
                    reported.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: the volume entry {key}={value:?} must not reach the \
                     instance {instance_id}, its tags are {reported:?}"
                );
            }

            let volumes = volume_tags(&router, case, instance_id).await;
            assert!(
                !volumes.is_empty(),
                "case {case:?}: expected {instance_id} to hold the volume its launch created"
            );
            for (volume_id, tags) in &volumes {
                for (key, value) in row.source_volume_tags {
                    assert_eq!(
                        tags.get(*key).map(String::as_str),
                        Some(*value),
                        "case {case:?}: expected the volume {volume_id} of {instance_id} to \
                         carry {key}={value:?} from the launch source, its tags are {tags:?}"
                    );
                }
                // ...and the instance's own entries are not the volume's.
                for (key, value) in row.source_instance_tags {
                    assert_ne!(
                        tags.get(*key).map(String::as_str),
                        Some(*value),
                        "case {case:?}: the instance entry {key}={value:?} must not reach the \
                         volume {volume_id}, its tags are {tags:?}"
                    );
                }
            }
        }
    }
}

/// `n` generated tags of one entry, each with a key of its own.
fn generated_tags(n: usize, value: &str) -> Vec<(String, String)> {
    (0..n)
        .map(|at| (format!("key-{at}"), value.to_string()))
        .collect()
}

/// One bound row: the launch source's generated entries, which fleet call places them, and the
/// error code the call must be refused with — `None` for a source inside the bounds.
struct BoundRow {
    case: &'static str,
    /// `(ResourceType, how many tags, the value each carries)` of the source's entries.
    entries: Vec<(&'static str, usize, String)>,
    /// Whether the source is the fleet's own launch specification rather than a template.
    from_a_launch_specification: bool,
    /// Whether `CreateFleet` places it rather than `RequestSpotFleet`.
    from_an_ec2_fleet: bool,
    refused_with: Option<&'static str>,
}

/// THE RULE's bound: a launch SOURCE may not ask a resource to carry more tags than a resource
/// may hold, nor a tag longer than EC2 documents — the same bound `RunInstances` holds a launch
/// from the same template version to, since the resources a launch creates retain its entries.
/// Each bound is tested at its published value, one past it, and on each resource type.
#[tokio::test]
async fn a_launch_source_outside_the_documented_tag_bounds_is_refused() {
    let at_the_bound = MAX_TAGS_PER_RESOURCE;
    let past_the_bound = MAX_TAGS_PER_RESOURCE + 1;
    let long_value = "v".repeat(MAX_TAG_VALUE_CHARS + 1);
    let rows = [
        BoundRow {
            case: "a template naming exactly as many instance tags as a resource may hold",
            entries: vec![("instance", at_the_bound, "within".to_string())],
            from_a_launch_specification: false,
            from_an_ec2_fleet: false,
            refused_with: None,
        },
        BoundRow {
            case: "a template naming one instance tag past the bound",
            entries: vec![("instance", past_the_bound, "past".to_string())],
            from_a_launch_specification: false,
            from_an_ec2_fleet: false,
            refused_with: Some("TagLimitExceeded"),
        },
        BoundRow {
            case: "a template naming one VOLUME tag past the bound",
            entries: vec![
                ("instance", 1, "within".to_string()),
                ("volume", past_the_bound, "past".to_string()),
            ],
            from_a_launch_specification: false,
            from_an_ec2_fleet: false,
            refused_with: Some("TagLimitExceeded"),
        },
        BoundRow {
            case: "a template naming a tag value longer than EC2 documents",
            entries: vec![("instance", 1, long_value.clone())],
            from_a_launch_specification: false,
            from_an_ec2_fleet: false,
            refused_with: Some("InvalidParameterValue"),
        },
        BoundRow {
            case: "a fleet's own launch specification naming one tag past the bound",
            entries: vec![("instance", past_the_bound, "past".to_string())],
            from_a_launch_specification: true,
            from_an_ec2_fleet: false,
            refused_with: Some("TagLimitExceeded"),
        },
        BoundRow {
            case: "an EC2 Fleet from a template naming one tag past the bound",
            entries: vec![("instance", past_the_bound, "past".to_string())],
            from_a_launch_specification: false,
            from_an_ec2_fleet: true,
            refused_with: Some("TagLimitExceeded"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = super::ec2_query::emulator();
        // The generated entries, as the borrowed shape the specification writer takes.
        let generated: Vec<(&str, Vec<(String, String)>)> = row
            .entries
            .iter()
            .map(|(resource_type, count, value)| {
                (*resource_type, generated_tags(*count, value))
            })
            .collect();
        let borrowed: Vec<(&str, Vec<(&str, &str)>)> = generated
            .iter()
            .map(|(resource_type, tags)| {
                (
                    *resource_type,
                    tags.iter()
                        .map(|(key, value)| (key.as_str(), value.as_str()))
                        .collect(),
                )
            })
            .collect();
        let entries: Vec<(&str, &[(&str, &str)])> = borrowed
            .iter()
            .map(|(resource_type, tags)| (*resource_type, tags.as_slice()))
            .collect();

        let (action, params) = if row.from_a_launch_specification {
            let mut params = vec![
                c("IamFleetRole", FLEET_ROLE),
                c("TargetCapacity", "1"),
                c("LaunchSpecifications.1.ImageId", &image_id()),
                c("LaunchSpecifications.1.InstanceType", INSTANCE_TYPE),
            ];
            for (name, value) in tag_specifications("", "TagSpecificationSet", &entries) {
                params.push(c(&format!("LaunchSpecifications.1.{name}"), &value));
            }
            ("RequestSpotFleet", params)
        } else {
            let template_id = launch_template(
                &router,
                case,
                &format!("fleet-launch-tag-bounds-{index}"),
                &entries,
            )
            .await;
            if row.from_an_ec2_fleet {
                (
                    "CreateFleet",
                    vec![
                        p(
                            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                            &template_id,
                        ),
                        p(
                            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                            "$Default",
                        ),
                        p("Type", "instant"),
                        p("TargetCapacitySpecification.TotalTargetCapacity", "1"),
                        p(
                            "TargetCapacitySpecification.DefaultTargetCapacityType",
                            "on-demand",
                        ),
                    ],
                )
            } else {
                (
                    "RequestSpotFleet",
                    vec![
                        c("IamFleetRole", FLEET_ROLE),
                        c("TargetCapacity", "1"),
                        c(
                            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                            &template_id,
                        ),
                        c(
                            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                            "$Default",
                        ),
                    ],
                )
            }
        };

        let (status, body) = call(&router, REGION, action, &params).await;
        match row.refused_with {
            Some(code) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected {action} to be refused, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    code,
                    "case {case:?}: expected {action} to be refused with {code}, got {body}"
                );
                // ...and nothing was placed for a request the service refused.
                let described = ok(&router, case, "DescribeInstances", &[]).await;
                assert!(
                    elements(&described, "instanceId").is_empty(),
                    "case {case:?}: a refused {action} must place no instance, got {described}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected {action} to be served, got {status} with {body}"
            ),
        }
    }
}
