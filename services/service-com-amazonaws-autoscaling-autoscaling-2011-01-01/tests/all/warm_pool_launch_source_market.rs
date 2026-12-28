// SPDX-License-Identifier: CC0-1.0

//! WHICH launch source lets an Auto Scaling group hold a warm pool — driven end to end over
//! the wire this service speaks (`awsQuery`), with Amazon EC2 on the same engine so the launch
//! templates under test are the account's own.
//!
//! RULE: a warm pool holds instances the group starts, each one unit of On-Demand capacity it
//! contributes when it moves into service, so a group that REQUESTS SPOT INSTANCES can hold
//! none — and a group requests them whenever the launch-template version it launches from names
//! the Spot market ("the market type for the instances (On-Demand or Spot)",
//! `LaunchTemplateInstanceMarketOptionsRequest$MarketType`, whose `spot` member makes every
//! launch from that version a Spot launch), not only when a mixed instances policy spreads its
//! capacity onto Spot. `PutWarmPool` on such a group is refused HTTP 400 `ValidationError` with
//! the service's own fixed sentence and the group keeps no warm-pool configuration at all,
//! while the identical put on a group whose launch source is On-Demand is served and reads its
//! pool back.
//!
//! The rows span what the rule generalises over: WHERE the Spot market is named (the group's own
//! `LaunchTemplate`, the launch template of a `MixedInstancesPolicy`, a version of the template
//! other than the one the group points at), and whether the version names a market at all —
//! which is the On-Demand launch every other suite here uses.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_query, element_or_absent, emulator, p, query, tag_value, xml_unescape,
    SEEDED_IMAGE_ID, SEEDED_INSTANCE_TYPE,
};

/// The code Amazon EC2 Auto Scaling answers a request whose values it cannot use.
const VALIDATION_ERROR: &str = "ValidationError";

/// The sentence AWS refuses such a put with, written out here rather than imported, so a
/// wrong constant in the implementation cannot make this suite pass.
const WARM_POOL_NOT_SUPPORTED: &str =
    "You can't add a warm pool to an Auto Scaling group that requests Spot Instances or uses a \
     mixed instances policy with Spot allocation or instance weights. Warm pools support mixed \
     instances policies only when they are configured for On-Demand Instances without instance \
     weights.";

/// The `MarketType` member's own `spot` value, the one that makes a launch a Spot launch.
const MARKET_TYPE_SPOT: &str = "spot";

/// Where the group names the launch template it launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The group's own `LaunchTemplate`.
    Own,
    /// The launch template of its `MixedInstancesPolicy`.
    MixedPolicy,
}

impl Source {
    /// The parameter the template's name is carried under.
    fn name_member(self) -> &'static str {
        match self {
            Self::Own => "LaunchTemplate.LaunchTemplateName",
            Self::MixedPolicy => "MixedInstancesPolicy.LaunchTemplate.\
                                  LaunchTemplateSpecification.LaunchTemplateName",
        }
    }

    /// And the parameter its version is carried under.
    fn version_member(self) -> &'static str {
        match self {
            Self::Own => "LaunchTemplate.Version",
            Self::MixedPolicy => {
                "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.Version"
            }
        }
    }
}

/// One row: where the group names its template, whether the version it points at asks for the
/// Spot market, and whether a second version is created so the group points at a version other
/// than the latest.
struct Row {
    case: &'static str,
    source: Source,
    /// Whether the version the group POINTS AT names the Spot market.
    spot: bool,
    /// Whether the market is named on a SECOND version of the template, with the group pinned
    /// to the first — which is the version the rule has to be read off.
    on_a_later_version: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a template that names no market at all",
        source: Source::Own,
        spot: false,
        on_a_later_version: false,
    },
    Row {
        case: "a template whose market options request Spot",
        source: Source::Own,
        spot: true,
        on_a_later_version: false,
    },
    Row {
        case: "the launch template of a mixed instances policy requesting Spot",
        source: Source::MixedPolicy,
        spot: true,
        on_a_later_version: false,
    },
    Row {
        case: "a later version requesting Spot, with the group pinned to the On-Demand one",
        source: Source::Own,
        spot: false,
        on_a_later_version: true,
    },
];

/// Create one launch template over Amazon EC2's own wire, asking for the Spot market where
/// `spot`, and answer the version number Amazon EC2 gave its first version.
async fn create_template(router: &MultiServiceRouter, name: &str, spot: bool) -> String {
    let mut params = vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", SEEDED_IMAGE_ID),
        p("LaunchTemplateData.InstanceType", SEEDED_INSTANCE_TYPE),
    ];
    if spot {
        params.push(p(
            "LaunchTemplateData.InstanceMarketOptions.MarketType",
            MARKET_TYPE_SPOT,
        ));
    }
    let (status, body) = ec2_query(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplate for {name:?} expected 200, got {status}: {body}"
    );
    let version = tag_value(&body, "latestVersionNumber");
    assert!(
        !version.is_empty(),
        "CreateLaunchTemplate for {name:?} must report its latest version number, got {body}"
    );
    version
}

/// Add one version to the launch template `name`, asking for the Spot market where `spot`, and
/// answer the version number Amazon EC2 gave it.
async fn add_version(router: &MultiServiceRouter, name: &str, spot: bool) -> String {
    let mut params = vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", SEEDED_IMAGE_ID),
        p("LaunchTemplateData.InstanceType", SEEDED_INSTANCE_TYPE),
    ];
    if spot {
        params.push(p(
            "LaunchTemplateData.InstanceMarketOptions.MarketType",
            MARKET_TYPE_SPOT,
        ));
    }
    let (status, body) = ec2_query(router, "CreateLaunchTemplateVersion", &params).await;
    assert_eq!(
        status, 200,
        "CreateLaunchTemplateVersion for {name:?} expected 200, got {status}: {body}"
    );
    let version = tag_value(&body, "versionNumber");
    assert!(
        !version.is_empty(),
        "CreateLaunchTemplateVersion for {name:?} must report its version number, got {body}"
    );
    version
}

/// The warm pool the group's own read reports, as the body of its configuration element —
/// `None` where the group holds no pool at all.
async fn described_warm_pool(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Option<String> {
    let (status, body) = query(router, "DescribeWarmPool", &[("AutoScalingGroupName", group)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeWarmPool must answer 200, got {status}: {body}"
    );
    element_or_absent(&body, "WarmPoolConfiguration").map(str::to_string)
}

/// The `(code, message)` of an answered refusal, the message unescaped as it was worded.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// Put a warm pool on `group` of the minimum size and pool state this suite uses.
async fn put_warm_pool(router: &MultiServiceRouter, group: &str) -> (u16, String) {
    query(
        router,
        "PutWarmPool",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", "0"),
            ("PoolState", "Stopped"),
        ],
    )
    .await
}

/// RULE: `PutWarmPool` is refused for a group whose launch-template version requests Spot
/// Instances, and served for one whose launch source is On-Demand.
#[tokio::test]
async fn a_warm_pool_is_refused_for_a_group_that_requests_spot_instances() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let template = format!("lt-warm-pool-market-{index}");
        let first_version = create_template(&router, &template, row.spot).await;
        if row.on_a_later_version {
            add_version(&router, &template, true).await;
        }

        let group = "asg-warm-pool-market";
        let params = vec![
            p("AutoScalingGroupName", group),
            p(row.source.name_member(), template.as_str()),
            p(row.source.version_member(), first_version.as_str()),
            p("MinSize", "0"),
            p("MaxSize", "2"),
            p("DesiredCapacity", "0"),
            p("AvailabilityZones.member.1", "us-west-2a"),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must be created, got {status}: {body}"
        );

        let (status, body) = put_warm_pool(&router, group).await;
        if row.spot {
            assert_eq!(
                status, 400,
                "case {case:?}: a warm pool on such a group must be refused, got {status}: {body}"
            );
            let answered = refusal(&body);
            assert_eq!(
                (answered.0.as_str(), answered.1.as_str()),
                (VALIDATION_ERROR, WARM_POOL_NOT_SUPPORTED),
                "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
            );
            assert_eq!(
                described_warm_pool(&router, case, group).await,
                None,
                "case {case:?}: the refused put must leave the group no warm pool"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a warm pool on an On-Demand group must be served, got {status}: \
                 {body}"
            );
            let reported = described_warm_pool(&router, case, group).await;
            assert!(
                reported.is_some(),
                "case {case:?}: the served put must leave a warm pool to read, got {reported:?}"
            );
        }
    }
}

/// RULE, followed through: the SAME put is served once the group is moved onto an On-Demand
/// launch template, so the refusal is about the launch source the group holds rather than about
/// the group or the request.
#[tokio::test]
async fn the_same_put_is_served_once_the_group_launches_on_demand() {
    let case = "a group moved from a Spot template onto an On-Demand one";
    let (router, _engine) = emulator();
    let spot_template = "lt-warm-pool-market-spot";
    let on_demand_template = "lt-warm-pool-market-on-demand";
    create_template(&router, spot_template, true).await;
    create_template(&router, on_demand_template, false).await;

    let group = "asg-warm-pool-market-moved";
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", spot_template),
        p("MinSize", "0"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", "us-west-2a"),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must be created on the Spot template, got {status}: {body}"
    );

    let (status, body) = put_warm_pool(&router, group).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the put must be refused while the group requests Spot, got {status}: \
         {body}"
    );

    let (status, body) = query(
        &router,
        "UpdateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", on_demand_template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must be moved onto the On-Demand template, got {status}: {body}"
    );

    let (status, body) = put_warm_pool(&router, group).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the same put must be served once the group launches On-Demand, got \
         {status}: {body}"
    );
    assert!(
        described_warm_pool(&router, case, group).await.is_some(),
        "case {case:?}: the served put must leave a warm pool to read"
    );

    // And the reverse move is refused while the pool stands: the group cannot be left on a
    // launch source its pool could not be maintained beside.
    let (status, body) = query(
        &router,
        "UpdateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", spot_template),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: moving a pooled group onto the Spot template must be refused, got \
         {status}: {body}"
    );
    let answered = refusal(&body);
    assert_eq!(
        (answered.0.as_str(), answered.1.as_str()),
        (VALIDATION_ERROR, WARM_POOL_NOT_SUPPORTED),
        "case {case:?}: expected this rule's refusal, got {answered:?} with {body}"
    );
    assert!(
        described_warm_pool(&router, case, group).await.is_some(),
        "case {case:?}: the refused update must leave the group's warm pool in place"
    );
}
