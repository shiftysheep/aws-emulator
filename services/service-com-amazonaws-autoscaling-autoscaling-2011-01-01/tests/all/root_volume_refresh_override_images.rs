// SPDX-License-Identifier: CC0-1.0

//! The images a refresh's STRATEGY requires of the desired configuration it is started
//! against.
//!
//! RULE: a `StartInstanceRefresh` whose `Strategy` replaces an instance's ROOT VOLUME is
//! served only where every override of its desired configuration's mixed instances policy
//! carries an `ImageId` — "for `ReplaceRootVolume` operations: all overrides in the
//! `MixedInstancesPolicy` must specify an ImageId"
//! (`smithy_query(query="doc",shape="LaunchTemplateOverrides",member="ImageId")`) — and a
//! configuration that breaks it is refused with HTTP 400 and `ValidationError` before any
//! refresh is recorded, so the group's refresh history holds nothing for it. The other
//! strategy launches a replacement instance from the configuration's own launch source, so
//! none of its overrides has to state an image.
//!
//! The table below spans what the rule generalises over: which strategy the request asks for
//! (stated either way, and left out so the documented default applies), how many overrides
//! the policy carries and WHICH of them states no image, how an override chooses its instance
//! types (by type or by requirements), and which carrier the desired configuration uses —
//! a policy with no overrides, the group's own launch template, and no desired configuration
//! at all are all served under either strategy.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_instance_state, ec2_query, emulator, p, query, seed_subnets, tag_value,
    tag_values, xml_unescape,
};

/// The launch template every group here launches from, seeded by the harness.
const GROUP_TEMPLATE: &str = "lt-refresh";

/// The launch template every desired configuration here names, seeded by the harness.
const TARGET_TEMPLATE: &str = "lt-refresh-next";

/// The AMI every override that STATES one states: an image of the account's own catalog other
/// than the one the harness's launch templates carry, so a member refreshed onto it plainly
/// runs the image the override named rather than the one it was launched with.
const REFRESHED_IMAGE_ID: &str = "ami-00000000000000031";

/// `RefreshStrategy`'s two members, spelled as the model's own enumeration spells them
/// (`smithy_query(query="shape",shape="RefreshStrategy")`).
const REPLACE_ROOT_VOLUME: &str = "ReplaceRootVolume";
const ROLLING: &str = "Rolling";

/// The sentence Amazon EC2 Auto Scaling answers a root-volume refresh whose desired
/// configuration carries an override with no image, worded as the service words that error
/// class. Entirely fixed text: nothing of the request appears in it.
const OVERRIDE_WITHOUT_IMAGE: &str =
    "The request isn't valid. All overrides in the mixed instances policy specified in the \
     desired configuration must contain an image ID. Specify image IDs for each override and \
     try again.";

/// Instance types the overrides below name. Each is a type the service that owns instance
/// types publishes, so no row is refused for naming one that does not exist.
const TYPES: [&str; 3] = ["t3.micro", "t3.small", "t3.medium"];

/// How one override states which instance types it covers.
#[derive(Clone, Copy, Debug)]
enum Selection {
    /// `InstanceType`, naming the type outright.
    Type(&'static str),
    /// `InstanceRequirements`, stating the attributes the service selects types by.
    Requirements,
}

/// One override of a row's mixed instances policy.
#[derive(Clone, Copy, Debug)]
struct Override {
    selection: Selection,
    /// Whether the override states the image its instances are replaced onto.
    image: bool,
}

/// What a row's desired configuration carries.
#[derive(Clone, Copy, Debug)]
enum Desired {
    /// No `DesiredConfiguration` at all.
    Absent,
    /// A desired configuration naming the group's own launch template, which carries no
    /// overrides.
    OwnTemplate,
    /// A desired configuration whose mixed instances policy carries these overrides.
    Policy(&'static [Override]),
}

/// One row of the strategy table.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    /// The `Strategy` the request states, or `None` to leave the member out.
    strategy: Option<&'static str>,
    desired: Desired,
    /// Whether the refresh is served; a row that is not expects [`OVERRIDE_WITHOUT_IMAGE`].
    served: bool,
}

/// Every override states an image.
const IMAGE_BEARING_PAIR: &[Override] = &[
    Override {
        selection: Selection::Type(TYPES[0]),
        image: true,
    },
    Override {
        selection: Selection::Type(TYPES[1]),
        image: true,
    },
];

/// The SECOND of two states none.
const SECOND_WITHOUT_IMAGE: &[Override] = &[
    Override {
        selection: Selection::Type(TYPES[0]),
        image: true,
    },
    Override {
        selection: Selection::Type(TYPES[1]),
        image: false,
    },
];

/// The only override states none.
const ONLY_WITHOUT_IMAGE: &[Override] = &[Override {
    selection: Selection::Type(TYPES[0]),
    image: false,
}];

/// The LAST of three states none.
const LAST_OF_THREE_WITHOUT_IMAGE: &[Override] = &[
    Override {
        selection: Selection::Type(TYPES[0]),
        image: true,
    },
    Override {
        selection: Selection::Type(TYPES[1]),
        image: true,
    },
    Override {
        selection: Selection::Type(TYPES[2]),
        image: false,
    },
];

/// An override choosing its types by requirements, stating no image.
const REQUIREMENTS_WITHOUT_IMAGE: &[Override] = &[Override {
    selection: Selection::Requirements,
    image: false,
}];

/// The same override, stating one.
const REQUIREMENTS_WITH_IMAGE: &[Override] = &[Override {
    selection: Selection::Requirements,
    image: true,
}];

/// A mixed instances policy carrying no overrides at all: nothing of it lacks an image.
const NO_OVERRIDES: &[Override] = &[];

const ROWS: &[Row] = &[
    Row {
        case: "ReplaceRootVolume with an image on every override",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(IMAGE_BEARING_PAIR),
        served: true,
    },
    Row {
        case: "ReplaceRootVolume where the second of two overrides states no image",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(SECOND_WITHOUT_IMAGE),
        served: false,
    },
    Row {
        case: "ReplaceRootVolume where the only override states no image",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(ONLY_WITHOUT_IMAGE),
        served: false,
    },
    Row {
        case: "ReplaceRootVolume where the last of three overrides states no image",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(LAST_OF_THREE_WITHOUT_IMAGE),
        served: false,
    },
    Row {
        case: "ReplaceRootVolume where an override choosing types by requirements states no \
               image",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(REQUIREMENTS_WITHOUT_IMAGE),
        served: false,
    },
    Row {
        case: "ReplaceRootVolume where an override choosing types by requirements states one",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(REQUIREMENTS_WITH_IMAGE),
        served: true,
    },
    Row {
        case: "ReplaceRootVolume against a mixed instances policy with no overrides",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(NO_OVERRIDES),
        served: true,
    },
    Row {
        case: "ReplaceRootVolume against a desired configuration's own launch template",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::OwnTemplate,
        served: true,
    },
    Row {
        case: "ReplaceRootVolume with no desired configuration at all",
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Absent,
        served: true,
    },
    Row {
        case: "Rolling where the second of two overrides states no image",
        strategy: Some(ROLLING),
        desired: Desired::Policy(SECOND_WITHOUT_IMAGE),
        served: true,
    },
    Row {
        case: "no strategy stated, where the only override states no image",
        strategy: None,
        desired: Desired::Policy(ONLY_WITHOUT_IMAGE),
        served: true,
    },
];

/// The `StartInstanceRefresh` parameters one row sends for `group`.
fn refresh_parameters(row: &Row, group: &str) -> Vec<(String, String)> {
    let mut params = vec![p("AutoScalingGroupName", group)];
    if let Some(strategy) = row.strategy {
        params.push(p("Strategy", strategy));
    }
    match row.desired {
        Desired::Absent => {}
        Desired::OwnTemplate => params.push(p(
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
            TARGET_TEMPLATE,
        )),
        Desired::Policy(overrides) => {
            params.push(p(
                "DesiredConfiguration.MixedInstancesPolicy.LaunchTemplate.\
                 LaunchTemplateSpecification.LaunchTemplateName",
                TARGET_TEMPLATE,
            ));
            for (index, entry) in overrides.iter().enumerate() {
                let prefix = format!(
                    "DesiredConfiguration.MixedInstancesPolicy.LaunchTemplate.Overrides.\
                     member.{}",
                    index + 1
                );
                match entry.selection {
                    Selection::Type(instance_type) => {
                        params.push(p(&format!("{prefix}.InstanceType"), instance_type));
                    }
                    Selection::Requirements => {
                        params.push(p(&format!("{prefix}.InstanceRequirements.VCpuCount.Min"), "2"));
                        params.push(p(
                            &format!("{prefix}.InstanceRequirements.MemoryMiB.Min"),
                            "1024",
                        ));
                    }
                }
                if entry.image {
                    params.push(p(&format!("{prefix}.ImageId"), REFRESHED_IMAGE_ID));
                }
            }
        }
    }
    params
}

/// The `InstanceRefreshStatus` values a refresh is still RUNNING under, from the model's own
/// enumeration (`smithy_query(query="shape",shape="InstanceRefreshStatus")`): every other
/// value of it is a status the refresh has come to rest in.
const IN_FLIGHT_STATUSES: &[&str] = &[
    "Pending",
    "InProgress",
    "Baking",
    "Cancelling",
    "RollbackInProgress",
];

/// How long a poll here keeps looking before it gives up. Generous on purpose: every wait is
/// for a CONDITION the clock owes, which nothing inside the emulator sleeps for.
const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(90);

/// How long one poll waits before looking again.
const LOOK_AGAIN: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// The refresh ids `DescribeInstanceRefreshes` reports for `group`.
async fn refresh_ids(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    tag_values(&body, "InstanceRefreshId")
}

#[tokio::test]
async fn a_root_volume_refresh_needs_an_image_on_every_override() {
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One group per row, so the refresh one row starts is never the refresh another row
        // reads — and a refused row's group is read for emptiness on its own history.
        let group = format!("asg-root-volume-images-{index}");
        let create = vec![
            p("AutoScalingGroupName", group.clone()),
            p("LaunchTemplate.LaunchTemplateName", GROUP_TEMPLATE),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnet.id.clone()),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&create)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
        );

        let params = refresh_parameters(row, &group);
        let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&params)).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
            );
            let refresh_id = tag_value(&body, "InstanceRefreshId");
            assert!(
                !refresh_id.is_empty(),
                "case {case:?}: a served refresh must report its id, got {body}"
            );
            // Read back through the operation that reports the group's refreshes: a served
            // refresh is one the group really holds.
            let reported = refresh_ids(&router, case, &group).await;
            assert!(
                reported.contains(&refresh_id),
                "case {case:?}: expected {refresh_id:?} among the group's refreshes, got \
                 {reported:?}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: StartInstanceRefresh expected 400, got {status}: {body}"
        );
        assert_eq!(
            tag_value(&body, "Code"),
            "ValidationError",
            "case {case:?}: expected Error.Code ValidationError, got {body}"
        );
        assert_eq!(
            xml_unescape(&tag_value(&body, "Message")),
            OVERRIDE_WITHOUT_IMAGE,
            "case {case:?}: expected the missing-image refusal, got {body}"
        );
        // And nothing was started: a refused request leaves the group's refresh history as it
        // was.
        let reported = refresh_ids(&router, case, &group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused StartInstanceRefresh must start no refresh, got \
             {reported:?}"
        );
    }
}

/// What `DescribeInstanceRefreshes` reports for one refresh: its status, and how far it got.
async fn reported_refresh(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (String, String) {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    (
        tag_value(&body, "Status"),
        tag_value(&body, "PercentageComplete"),
    )
}

/// Look again until the group's refresh has come to REST, and answer the status it rests in
/// with the progress it reports.
///
/// The CONDITION, never a fixed wait: every step of a refresh is owed on a clock nothing
/// sleeps for.
async fn refresh_at_rest(router: &MultiServiceRouter, case: &str, group: &str) -> (String, String) {
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let reported = reported_refresh(router, case, group).await;
        if !IN_FLIGHT_STATUSES.contains(&reported.0.as_str()) {
            return reported;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the refresh never came to rest, it reports {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until `group` reports `wanted` instances, and answer their ids.
async fn placed_instances(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let ids = tag_values(&body, "InstanceId");
        if ids.len() == wanted {
            return ids;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the group never held {wanted} instance(s), it reports {ids:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE, the other side of it: a root-volume refresh whose overrides ALL carry an image is
/// started and runs to completion — and what it replaces is the ROOT VOLUME of the group's
/// member, so the member keeps its id, is still running where the instance lives, and now runs
/// the image its override named.
#[tokio::test]
async fn a_root_volume_refresh_replaces_the_members_root_volume() {
    let case = "ReplaceRootVolume over a group holding one instance, every override \
                image-bearing";
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();

    let group = "asg-root-volume-images-settles";
    let create = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", GROUP_TEMPLATE),
        p("MinSize", "1"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "1"),
        p("VPCZoneIdentifier", subnet.id.clone()),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&create)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    let before = placed_instances(&router, case, group, 1).await;
    let member = before.first().expect("the group's one member").clone();

    // The refusal first, on this very group: a refused root-volume refresh starts nothing, so
    // the refresh the group then accepts is its first — the sequence a client takes when it
    // corrects the configuration the rule rejected.
    let refused = Row {
        case,
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(SECOND_WITHOUT_IMAGE),
        served: false,
    };
    let params = refresh_parameters(&refused, group);
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the override without an image expected 400, got {status}: {body}"
    );

    let row = Row {
        case,
        strategy: Some(REPLACE_ROOT_VOLUME),
        desired: Desired::Policy(IMAGE_BEARING_PAIR),
        served: true,
    };
    let params = refresh_parameters(&row, group);
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );

    let (status, percentage) = refresh_at_rest(&router, case, group).await;
    assert_eq!(
        status, "Successful",
        "case {case:?}: expected the refresh to have succeeded, got {status:?}"
    );
    assert_eq!(
        percentage, "100",
        "case {case:?}: a succeeded refresh is complete, got {percentage:?}"
    );

    // The group holds the SAME member: a root-volume refresh replaces no instance.
    let after = placed_instances(&router, case, group, 1).await;
    assert_eq!(
        after, before,
        "case {case:?}: the members must be the ones the refresh started with, got {after:?}"
    );
    // And that member is still running where the instance lives.
    let state = ec2_instance_state(&router, case, &member).await;
    assert_eq!(
        state, "running",
        "case {case:?}: the refreshed instance must still be running, got {state:?}"
    );
    // ... booting the image the refresh replaced its root volume onto, which Amazon EC2
    // reports for the instance once the swap it owed is made.
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = ec2_query(
            &router,
            "DescribeInstances",
            &[p("InstanceId.1", member.clone())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInstances expected 200, got {status}: {body}"
        );
        if tag_value(&body, "imageId") == REFRESHED_IMAGE_ID {
            break;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the refreshed instance never reported the image it was replaced \
             onto, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
