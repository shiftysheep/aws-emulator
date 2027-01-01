// SPDX-License-Identifier: CC0-1.0

//! What a group READS BACK after a create the service refused and one it accepted — driven end
//! to end over the wire this service speaks (`awsQuery`), with Amazon EC2 on the same engine so
//! the launch template the policy names is the account's own.
//!
//! RULE: a group reports the configuration the create the service ACCEPTED submitted, and a
//! create the service refuses stores nothing at all — so a value a refused request carried can
//! never be read back off a group, and the request that follows it under the same name is
//! served rather than answered that the name is taken. Four bounds this service takes on the
//! request are what decides which create is refused:
//!
//! * a price protection threshold is a percentage over an identified price above which the
//!   service "will exclude instance types whose price exceeds your specified threshold", and
//!   "to turn off price protection, specify a high value"
//!   (`smithy_query(query="shape",shape="InstanceRequirements")`), so a threshold of zero
//!   admits no instance type at all and is refused — the model bounds these members at
//!   `@range` min 0, which admits that zero;
//! * a lifecycle hook specification's `NotificationMetadata` is held to the 1023 characters the
//!   service stores it at, so the payload a hook delivers and reads back is the one that was
//!   submitted, and a longer one is refused as a violated bound of that member rather than
//!   stored truncated;
//! * a `HealthCheckType` is the value AS SUBMITTED, so a part carrying space around a published
//!   type names no health check type the service knows;
//! * the AMI an override names for the instances launched from it
//!   (`LaunchTemplateOverrides$ImageId`) is resolved exactly as every other image a group's
//!   launch source names, so an id outside the form Amazon EC2 issues is refused instead of
//!   stored.
//!
//! The rows differ along what the rule generalises over: WHICH of the three price protection
//! members carries the threshold, the VALUE it carries (zero, the smallest positive
//! percentage, the documented "turn it off" value), WHICH writer of the group's configuration
//! states it (the create, the update, an instance refresh's desired configuration), the FORM of
//! a health check type and of an image id, and — for the metadata — its LENGTH at the member's
//! minimum, inside the bound, at the bound and past it, and the POSITION of the specification
//! that carries it in the list.

use crate::support::{
    borrowed, create_launch_template, described_groups, emulator, group_exists, p, query,
    tag_value, tag_values, xml_unescape, TERMINATE_TRANSITION,
};

/// The launch template every policy here launches from, created over Amazon EC2's own wire.
const TEMPLATE: &str = "lt-accepted-create-read-back";

/// The zone every group here places its instances in.
const ZONE: &str = "us-west-2a";

/// The code Amazon EC2 Auto Scaling answers a request whose values it cannot use.
const VALIDATION_ERROR: &str = "ValidationError";

/// The first override of the policy every row states.
const FIRST_OVERRIDE: &str = "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1";

/// The three members of an override's `InstanceRequirements` that state a price protection
/// threshold, each as the model names it
/// (`smithy_query(query="shape",shape="InstanceRequirements")`): the two that bound a Spot
/// price and the one that bounds an On-Demand price.
const PRICE_PROTECTION_MEMBERS: &[&str] = &[
    "SpotMaxPricePercentageOverLowestPrice",
    "MaxSpotPriceAsPercentageOfOptimalOnDemandPrice",
    "OnDemandMaxPricePercentageOverLowestPrice",
];

/// The sentence AWS answers a price protection threshold of zero with, written out here rather
/// than imported so a wrong constant in the implementation cannot make this suite pass.
fn threshold_refusal(member: &str) -> String {
    format!("{member} must be greater than 0.")
}

/// The clause AWS answers a hook specification whose metadata is past the bound with: the
/// submitted value, the member path of the specification that carries it, and the requirement.
fn metadata_refusal(position: usize, metadata: &str) -> String {
    format!(
        "1 validation error detected: Value '{metadata}' at \
         'lifecycleHookDescriptionList.{position}.member.notificationMetadata' failed to satisfy \
         constraint: Member must have length less than or equal to 1023"
    )
}

/// The member that states the launch template the mixed instances policy launches from.
fn policy_template() -> (String, String) {
    p(
        "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
        TEMPLATE,
    )
}

/// The members every create here carries beside the ones a row states: the group's name, its
/// size bounds, its zone and the mixed instances policy's own launch template.
fn standing(name: &str) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("AvailabilityZones.member.1", ZONE),
        policy_template(),
    ]
}

/// The two members `InstanceRequirements` requires (`$VCpuCount` and `$MemoryMiB`), stated by
/// every override here, plus the price protection `member` at `value`.
fn requirements(member: &str, value: &str) -> Vec<(String, String)> {
    vec![
        p(&format!("{FIRST_OVERRIDE}.InstanceRequirements.VCpuCount.Min"), "2"),
        p(
            &format!("{FIRST_OVERRIDE}.InstanceRequirements.MemoryMiB.Min"),
            "1024",
        ),
        p(
            &format!("{FIRST_OVERRIDE}.InstanceRequirements.{member}"),
            value,
        ),
    ]
}

/// The error code and message of a refusal body.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// One threshold row: the case, the percentage it states, and whether the service accepts it.
struct Threshold {
    case: &'static str,
    value: &'static str,
    accepted: bool,
}

/// The percentages a threshold is stated at: the zero the model admits and the service does
/// not, the smallest positive percentage, and the high value the member documents for turning
/// price protection off.
const THRESHOLDS: &[Threshold] = &[
    Threshold {
        case: "a threshold of zero",
        value: "0",
        accepted: false,
    },
    Threshold {
        case: "the smallest positive percentage",
        value: "1",
        accepted: true,
    },
    Threshold {
        case: "the documented value that turns price protection off",
        value: "999999",
        accepted: true,
    },
];

/// RULE: a create stating a price protection threshold of zero is refused and stores nothing,
/// and the create that follows it under the same name is served and reads its own threshold
/// back off the group.
#[tokio::test]
async fn a_refused_threshold_stores_nothing_and_the_accepted_one_reads_back() {
    for member in PRICE_PROTECTION_MEMBERS {
        for row in THRESHOLDS {
            let case = format!("{member} at {}: {}", row.value, row.case);
            let (router, _engine) = emulator();
            create_launch_template(&router, TEMPLATE).await;
            let name = "asg-accepted-create-read-back";
            let mut params = standing(name);
            params.extend(requirements(member, row.value));
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;

            if row.accepted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a positive threshold must be accepted, got {status}: {body}"
                );
                let described = described_groups(&router, name).await;
                assert!(
                    tag_values(&described, member) == vec![row.value.to_string()],
                    "case {case:?}: the group must report the threshold that was submitted, got \
                     {described}"
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: a threshold of zero must be refused, got {status}: {body}"
            );
            let answered = refusal(&body);
            assert_eq!(
                (answered.0.as_str(), answered.1.as_str()),
                (VALIDATION_ERROR, threshold_refusal(member).as_str()),
                "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
            );
            assert!(
                !group_exists(&router, name).await,
                "case {case:?}: the refused create must leave no group behind"
            );

            // The create that follows it under the SAME name is served, and what it submitted
            // is what the group reports — not the value the refused create carried.
            let mut accepted = standing(name);
            accepted.extend(requirements(member, "1"));
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&accepted)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the create that follows the refused one must be served, got \
                 {status}: {body}"
            );
            let described = described_groups(&router, name).await;
            assert!(
                tag_values(&described, member) == vec!["1".to_string()],
                "case {case:?}: the group must report the accepted threshold, got {described}"
            );
        }
    }
}

/// RULE, of the other two writers of a group's configuration: an update and an instance
/// refresh's desired configuration are held to the same bound, and a refused one leaves the
/// group exactly as it was.
#[tokio::test]
async fn the_other_writers_of_a_policy_are_held_to_the_same_threshold_bound() {
    for member in PRICE_PROTECTION_MEMBERS {
        for operation in ["UpdateAutoScalingGroup", "StartInstanceRefresh"] {
            let case = format!("{operation} stating {member} at zero");
            let (router, _engine) = emulator();
            create_launch_template(&router, TEMPLATE).await;
            let name = "asg-accepted-write-read-back";
            let mut created = standing(name);
            created.extend(requirements(member, "1"));
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&created)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the group the write drives must be created, got {status}: {body}"
            );

            // An update states the policy on the request itself; a refresh states it inside
            // the configuration it would move the group's instances onto.
            let prefix = if operation == "StartInstanceRefresh" {
                "DesiredConfiguration."
            } else {
                ""
            };
            let mut params = vec![p("AutoScalingGroupName", name)];
            params.extend(
                ::std::iter::once(policy_template())
                    .chain(requirements(member, "0"))
                    .map(|(key, value)| (format!("{prefix}{key}"), value)),
            );
            let (status, body) = query(&router, operation, &borrowed(&params)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a threshold of zero must be refused, got {status}: {body}"
            );
            let answered = refusal(&body);
            assert_eq!(
                (answered.0.as_str(), answered.1.as_str()),
                (VALIDATION_ERROR, threshold_refusal(member).as_str()),
                "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
            );
            let described = described_groups(&router, name).await;
            assert!(
                tag_values(&described, member) == vec!["1".to_string()],
                "case {case:?}: the refused write must leave the threshold the group was \
                 created with, got {described}"
            );
        }
    }
}

/// The sentence AWS answers a `HealthCheckType` outside the published set with, written out
/// here rather than imported for the reason [`threshold_refusal`] is.
const HEALTH_CHECK_REFUSAL: &str = "Valid health check types are: [EC2, ELB, EBS, VPC_LATTICE].";

/// One health check row: the case, the value it states, and whether the service accepts it.
struct HealthCheck {
    case: &'static str,
    value: &'static str,
    accepted: bool,
}

/// The values a health check type is stated at: each type the member publishes
/// (`smithy_query(query="doc",shape="CreateAutoScalingGroupType",member="HealthCheckType")` —
/// "the valid values are EC2, EBS, ELB, and VPC_LATTICE"), and values that merely LOOK like
/// one — a type carrying space around it, a list whose parts do, and a type spelled in another
/// case.
const HEALTH_CHECKS: &[HealthCheck] = &[
    HealthCheck {
        case: "the type that cannot be disabled",
        value: "EC2",
        accepted: true,
    },
    HealthCheck {
        case: "a type the member publishes and the trace did not cite",
        value: "EBS",
        accepted: true,
    },
    HealthCheck {
        case: "another one the member publishes",
        value: "VPC_LATTICE",
        accepted: true,
    },
    HealthCheck {
        case: "a type carrying space after it",
        value: "EC2 ",
        accepted: false,
    },
    HealthCheck {
        case: "a type carrying space before it",
        value: " ELB",
        accepted: false,
    },
    HealthCheck {
        case: "a list whose second part carries space before it",
        value: "EC2, ELB",
        accepted: false,
    },
    HealthCheck {
        case: "a type spelled in another case",
        value: "ec2",
        accepted: false,
    },
];

/// RULE: a health check type is the value AS SUBMITTED, so a create stating one the member
/// does not publish — a type carrying space around it included — is refused and stores
/// nothing, while an accepted one is read back off the group character for character.
#[tokio::test]
async fn the_health_check_type_is_read_as_submitted_and_a_refused_create_stores_nothing() {
    for row in HEALTH_CHECKS {
        let case = format!("{:?}: {}", row.value, row.case);
        let (router, _engine) = emulator();
        create_launch_template(&router, TEMPLATE).await;
        let name = "asg-health-check-read-back";
        let mut params = standing(name);
        params.push(p("HealthCheckType", row.value));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: a published health check type must be accepted, got {status}: \
                 {body}"
            );
            let described = described_groups(&router, name).await;
            assert!(
                tag_values(&described, "HealthCheckType") == vec![row.value.to_string()],
                "case {case:?}: the group must report the health check type that was submitted, \
                 got {described}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: a value the member does not publish must be refused, got {status}: \
             {body}"
        );
        let answered = refusal(&body);
        assert_eq!(
            (answered.0.as_str(), answered.1.as_str()),
            (VALIDATION_ERROR, HEALTH_CHECK_REFUSAL),
            "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
        );
        assert!(
            !group_exists(&router, name).await,
            "case {case:?}: the refused create must leave no group behind"
        );
    }
}

/// The sentence AWS answers a launch source naming no image with: this service's preamble for a
/// launch source it cannot use, then Amazon EC2's own sentence for an id it resolves no image
/// for. Written out here for the reason [`threshold_refusal`] is.
fn absent_image_refusal(image_id: &str) -> String {
    format!(
        "You must use a valid fully-formed launch template. The image id '[{image_id}]' does not \
         exist"
    )
}

/// The sentence AWS answers a launch source whose image id it cannot READ as an AMI id at all:
/// the same preamble, then Amazon EC2's launch-path sentence for a value outside both published
/// id forms — the id it quotes and the form it expected. Written out here for the same reason.
fn malformed_image_refusal(image_id: &str) -> String {
    format!(
        "You must use a valid fully-formed launch template. Invalid id: \"{image_id}\" (expecting \
         \"ami-...\")"
    )
}

/// One override-image row: the case, the id it states, whether the service accepts it, and — for
/// one it refuses — whether the id is one Amazon EC2's parser cannot read at all.
struct OverrideImage {
    case: &'static str,
    value: &'static str,
    accepted: bool,
    unreadable: bool,
}

/// The ids an override's `ImageId` is stated at: ids in the form Amazon EC2 ISSUES an AMI id
/// in, and ids the member's own pattern admits (`^ami-[a-z0-9]{1,17}$`,
/// `smithy_query(query="shape",shape="LaunchTemplateOverrides")`) that name no image that could
/// ever exist — the retired eight-character form, which that service READS and resolves no image
/// for, and the shortest id the pattern allows, which is inside neither published form and so is
/// no AMI id at all.
const OVERRIDE_IMAGES: &[OverrideImage] = &[
    OverrideImage {
        case: "an id in the form Amazon EC2 issues",
        value: "ami-00000000000000001",
        accepted: true,
        unreadable: false,
    },
    OverrideImage {
        case: "another id in that form, which the trace did not cite",
        value: "ami-0000000000000000a",
        accepted: true,
        unreadable: false,
    },
    OverrideImage {
        case: "the retired eight-character form",
        value: "ami-12345678",
        accepted: false,
        unreadable: false,
    },
    OverrideImage {
        case: "the shortest id the member's pattern admits",
        value: "ami-0",
        accepted: false,
        unreadable: true,
    },
    OverrideImage {
        case: "the all-zero placeholder of the issued form",
        value: "ami-00000000000000000",
        accepted: false,
        unreadable: true,
    },
];

/// RULE: the AMI an override names for the instances launched from it is resolved exactly as
/// every other image a group's launch source names — a value Amazon EC2's id parser cannot read
/// is refused for its FORM and an id outside the form that service issues names no image a
/// launch could run, so the create is refused and stores nothing either way — and an id the
/// service accepts is read back off the group as submitted.
#[tokio::test]
async fn an_override_image_is_resolved_and_the_accepted_one_reads_back() {
    for row in OVERRIDE_IMAGES {
        let case = format!("{:?}: {}", row.value, row.case);
        let (router, _engine) = emulator();
        create_launch_template(&router, TEMPLATE).await;
        let name = "asg-override-image-read-back";
        let mut params = standing(name);
        params.push(p(&format!("{FIRST_OVERRIDE}.InstanceType"), "t3.micro"));
        params.push(p(&format!("{FIRST_OVERRIDE}.ImageId"), row.value));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: an id in the issued form must be accepted, got {status}: {body}"
            );
            let described = described_groups(&router, name).await;
            assert!(
                tag_values(&described, "ImageId") == vec![row.value.to_string()],
                "case {case:?}: the override must report the image id that was submitted, got \
                 {described}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: an id naming no image must be refused, got {status}: {body}"
        );
        let answered = refusal(&body);
        let expected = if row.unreadable {
            malformed_image_refusal(row.value)
        } else {
            absent_image_refusal(row.value)
        };
        assert_eq!(
            (answered.0.as_str(), answered.1.as_str()),
            (VALIDATION_ERROR, expected.as_str()),
            "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
        );
        assert!(
            !group_exists(&router, name).await,
            "case {case:?}: the refused create must leave no group behind"
        );
    }
}

/// One metadata row: the case, how many characters the metadata holds, and whether the
/// service accepts it.
struct Metadata {
    case: &'static str,
    characters: usize,
    accepted: bool,
}

/// The lengths a hook's notification metadata is stated at: the member's own minimum, a length
/// well inside the bound, the bound itself, one character past it, and a length well past it.
const METADATA_LENGTHS: &[Metadata] = &[
    Metadata {
        case: "the member's own minimum",
        characters: 1,
        accepted: true,
    },
    Metadata {
        case: "well inside the bound",
        characters: 512,
        accepted: true,
    },
    Metadata {
        case: "at the bound",
        characters: 1023,
        accepted: true,
    },
    Metadata {
        case: "one character past the bound",
        characters: 1024,
        accepted: false,
    },
    Metadata {
        case: "well past the bound",
        characters: 2048,
        accepted: false,
    },
];

/// A metadata document of exactly `characters` printable ASCII characters, built from the
/// punctuation a client's own payload carries so the string the service stores is opaque text
/// rather than a word: the member admits any character of
/// `^[\u0009\u000A\u000D\u0020-\u007e]+$`
/// (`smithy_query(query="shape",shape="LifecycleHookSpecification")`).
fn metadata_of(characters: usize) -> String {
    r#"{"purpose":"drain","note":"payload~0123456789 "#
        .chars()
        .cycle()
        .take(characters)
        .collect()
}

/// RULE: a hook specification whose metadata is within the bound is stored and read back
/// character for character, and one past the bound refuses the create whole — so no group and
/// no hook is left behind carrying an altered payload.
#[tokio::test]
async fn hook_metadata_inside_the_bound_reads_back_and_past_it_stores_nothing() {
    for row in METADATA_LENGTHS {
        // The specification's POSITION in the list is part of the clause, so the rows are
        // driven at the first position and at a later one.
        for position in [1usize, 2] {
            let case = format!(
                "{} characters ({}) at position {position}",
                row.characters, row.case
            );
            let (router, _engine) = emulator();
            create_launch_template(&router, TEMPLATE).await;
            let name = "asg-hook-metadata-read-back";
            let metadata = metadata_of(row.characters);
            let mut params = standing(name);
            params.extend(requirements("OnDemandMaxPricePercentageOverLowestPrice", "20"));
            for index in 1..=position {
                let hook = format!("hook-{index}");
                let prefix = format!("LifecycleHookSpecificationList.member.{index}");
                params.push(p(&format!("{prefix}.LifecycleHookName"), hook));
                params.push(p(
                    &format!("{prefix}.LifecycleTransition"),
                    TERMINATE_TRANSITION,
                ));
                // Only the specification at `position` carries the metadata this row states;
                // the ones before it carry a payload the bound admits.
                params.push(p(
                    &format!("{prefix}.NotificationMetadata"),
                    if index == position {
                        metadata.clone()
                    } else {
                        metadata_of(8)
                    },
                ));
            }
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;

            if row.accepted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: metadata within the bound must be accepted, got {status}: \
                     {body}"
                );
                let (status, described) = query(
                    &router,
                    "DescribeLifecycleHooks",
                    &[
                        ("AutoScalingGroupName", name),
                        ("LifecycleHookNames.member.1", &format!("hook-{position}")),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeLifecycleHooks must answer 200, got {status}: \
                     {described}"
                );
                let reported = xml_unescape(&tag_value(&described, "NotificationMetadata"));
                assert!(
                    reported == metadata,
                    "case {case:?}: the hook must report the metadata that was submitted \
                     ({} characters), got {} characters: {reported:?}",
                    metadata.chars().count(),
                    reported.chars().count()
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: metadata past the bound must be refused, got {status}: {body}"
            );
            let answered = refusal(&body);
            assert_eq!(
                (answered.0.as_str(), answered.1.as_str()),
                (
                    VALIDATION_ERROR,
                    metadata_refusal(position, &metadata).as_str()
                ),
                "case {case:?}: expected this rule's refusal, got {answered:?}"
            );
            assert!(
                !group_exists(&router, name).await,
                "case {case:?}: the refused create must leave no group behind"
            );
        }
    }
}
