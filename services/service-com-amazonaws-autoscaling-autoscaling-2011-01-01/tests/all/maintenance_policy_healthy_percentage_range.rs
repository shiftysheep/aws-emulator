// SPDX-License-Identifier: CC0-1.0

//! The RANGE an instance maintenance policy's upper healthy threshold is held to.
//!
//! RULE under test: `InstanceMaintenancePolicy$MaxHealthyPercentage` "represents the maximum
//! percentage of the group that can be in service and healthy, or pending, to support your
//! workload when replacing instances. Value range is 100 to 200. To clear a previously set
//! value, specify a value of `-1`"
//! (`smithy_query(query="shape",shape="InstanceMaintenancePolicy")`), while the shape that
//! member targets is modelled `@range(min: -1, max: 200)` — so the two ends of the documented
//! range are answered by two different layers and in two different wordings:
//!
//! * a value ABOVE the modelled maximum is outside the model, so it is refused with the
//!   constraint sentence a modelled range is refused with: `1 validation error detected: Value
//!   '<value>' at 'instanceMaintenancePolicy.maxHealthyPercentage' failed to satisfy
//!   constraint: Member must have value less than or equal to 200`, whose variable part is the
//!   value the request sent;
//! * a value the model admits but the member's range does not — below 100, and not the `-1`
//!   that CLEARS a threshold — is refused by the service, with the sentence the operation
//!   offers: a create states the pair outright and is told the range alone, while an update may
//!   also clear a stored threshold and is told the `-1` escape beside the range.
//!
//! Every refusal is HTTP 400 with the error code `ValidationError`, a refused create leaves no
//! group, and a refused update leaves the stored policy exactly as it stood.
//!
//! The rows span what the rule generalises over: where the value falls against the documented
//! range (far below it, one below it, each published bound, one above it, far above it), the
//! `-1` that states no threshold at all, and WHICH operation carries the policy — the create
//! and the update, which write the same group and answer the range rule in their own words.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{borrowed, emulator, p, query, tag_value, xml_unescape, REGION};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-maintenance-range";

/// The published bounds of the documented range, written out here and NOT taken from the
/// crate, so a wrong bound in the implementation cannot make a row pass. From the member's own
/// documentation (`smithy_query(query="shape",shape="InstanceMaintenancePolicy")`: "value range
/// is 100 to 200"), whose upper end is also the `@range` maximum of the shape it targets.
const RANGE_MIN: i32 = 100;
const RANGE_MAX: i32 = 200;

/// The lower threshold every row states beside the upper one, inside its own documented range
/// ("value range is 0 to 100", the same shape's `MinHealthyPercentage`) and close enough to
/// every upper value here that the pair's own spread rule is never what refuses a row.
const MIN_HEALTHY: &str = "100";

/// The policy a group is created with before an update row changes it: a pair the service
/// serves, which a refused update must leave exactly as it is.
const STORED_MIN: &str = "90";
const STORED_MAX: &str = "110";

/// Which refusal a row expects, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// Served: the value is one the member's range admits.
    No,
    /// Outside the MODEL's own maximum, so refused with the constraint sentence.
    ByTheModel,
    /// Inside the model and outside the member's documented range, so refused by the service.
    ByTheRange,
}

/// One row: the value `MaxHealthyPercentage` carries, and what the two operations answer.
struct Row {
    case: &'static str,
    value: i32,
    refused: Refused,
}

const ROWS: &[Row] = &[
    Row {
        case: "far below the documented range",
        value: 0,
        refused: Refused::ByTheRange,
    },
    Row {
        case: "one below the documented range",
        value: RANGE_MIN - 1,
        refused: Refused::ByTheRange,
    },
    Row {
        case: "at the published minimum of the range",
        value: RANGE_MIN,
        refused: Refused::No,
    },
    Row {
        case: "inside the range",
        value: 150,
        refused: Refused::No,
    },
    Row {
        case: "at the published maximum of the range",
        value: RANGE_MAX,
        refused: Refused::No,
    },
    Row {
        case: "one above the published maximum",
        value: RANGE_MAX + 1,
        refused: Refused::ByTheModel,
    },
    Row {
        case: "far above the published maximum",
        value: RANGE_MAX * 7,
        refused: Refused::ByTheModel,
    },
    Row {
        case: "the value that clears a previously set threshold",
        value: -1,
        refused: Refused::No,
    },
];

/// The sentence the model's own constraint walk answers a value above the modelled maximum
/// with, built from the value the request sent, the member path it sent it at and the maximum
/// the shape declares.
fn above_the_modelled_maximum(value: i32) -> String {
    format!(
        "1 validation error detected: Value '{value}' at \
         'instanceMaintenancePolicy.maxHealthyPercentage' failed to satisfy constraint: Member \
         must have value less than or equal to {RANGE_MAX}"
    )
}

/// The sentence the CREATE answers a value inside the model and outside the documented range
/// with: the range alone, a create having no previously set value to clear.
const CREATE_RANGE_MESSAGE: &str = "MaxHealthyPercentage must be between 100 and 200 (inclusive).";

/// And the sentence the UPDATE answers it with, which names the escape that operation offers
/// beside the range.
const UPDATE_RANGE_MESSAGE: &str =
    "MaxHealthyPercentage must be either equal to -1 or between 100 and 200 (inclusive). A value \
     of -1 is used to remove a previously set value.";

/// The error code every refusal of this class carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The zone a group of this suite places its instances in: the first of the Region's own
/// catalog, never written out here.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .map(|zone| zone.zone_name.clone())
        .expect("the Region has Availability Zones")
}

/// The policy parameters one row carries.
fn policy(max: i32) -> Vec<(String, String)> {
    vec![
        p("InstanceMaintenancePolicy.MinHealthyPercentage", MIN_HEALTHY),
        p(
            "InstanceMaintenancePolicy.MaxHealthyPercentage",
            max.to_string(),
        ),
    ]
}

/// What a group reports for its stored policy: `(MinHealthyPercentage, MaxHealthyPercentage)`,
/// each empty when the group carries none.
async fn stored_policy(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name:?} expected 200, got {status}: {body}"
    );
    (
        tag_value(&body, "MinHealthyPercentage"),
        tag_value(&body, "MaxHealthyPercentage"),
    )
}

/// Whether the account holds a group under `name`.
async fn group_exists(router: &MultiServiceRouter, name: &str) -> bool {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name:?} expected 200, got {status}: {body}"
    );
    !tag_value(&body, "AutoScalingGroupName").is_empty()
}

/// Assert that `body` is the refusal `expected`, answered with `status`.
fn refusal_is(case: &str, operation: &str, status: u16, body: &str, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse the policy, got {status}: {body}"
    );
    let code = xml_unescape(&tag_value(body, "Code"));
    assert_eq!(
        code, VALIDATION_ERROR,
        "case {case:?}: {operation} must refuse with {VALIDATION_ERROR}, got {code:?} in {body}"
    );
    let message = xml_unescape(&tag_value(body, "Message"));
    assert_eq!(
        message, expected,
        "case {case:?}: {operation} must state AWS's sentence for this rule, got {message:?}"
    );
}

/// RULE: a `CreateAutoScalingGroup` whose `MaxHealthyPercentage` is outside the range that
/// member documents is refused — with the constraint sentence above the modelled maximum and
/// with the create's own sentence below the range — and leaves no group.
#[tokio::test]
async fn a_created_policy_is_held_to_the_documented_range() {
    let (router, _engine) = emulator();
    crate::support::create_launch_template(&router, TEMPLATE).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("asg-maintenance-range-create-{index}");
        let mut params = vec![
            p("AutoScalingGroupName", name.as_str()),
            p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("AvailabilityZones.member.1", zone()),
        ];
        params.extend(policy(row.value));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        match row.refused {
            Refused::No => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a value the range admits must be served, got {status}: {body}"
                );
                let stored = stored_policy(&router, &name).await;
                // What a `-1` leaves STORED is the clearing rule rather than the range rule
                // this suite is about, so only a row that states a threshold asserts it back.
                if row.value != -1 {
                    assert_eq!(
                        stored,
                        (MIN_HEALTHY.to_string(), row.value.to_string()),
                        "case {case:?}: the served create must store the policy it was given"
                    );
                }
            }
            Refused::ByTheModel => {
                refusal_is(
                    case,
                    "CreateAutoScalingGroup",
                    status,
                    &body,
                    &above_the_modelled_maximum(row.value),
                );
                assert!(
                    !group_exists(&router, &name).await,
                    "case {case:?}: the refused create must leave no group"
                );
            }
            Refused::ByTheRange => {
                refusal_is(
                    case,
                    "CreateAutoScalingGroup",
                    status,
                    &body,
                    CREATE_RANGE_MESSAGE,
                );
                assert!(
                    !group_exists(&router, &name).await,
                    "case {case:?}: the refused create must leave no group"
                );
            }
        }
    }
}

/// RULE: the same range holds for `UpdateAutoScalingGroup`, which answers a value below it with
/// the sentence naming the `-1` escape — and a refused update leaves the stored policy alone.
#[tokio::test]
async fn an_updated_policy_is_held_to_the_documented_range() {
    let (router, _engine) = emulator();
    crate::support::create_launch_template(&router, TEMPLATE).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("asg-maintenance-range-update-{index}");
        let params = vec![
            p("AutoScalingGroupName", name.as_str()),
            p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("AvailabilityZones.member.1", zone()),
            p("InstanceMaintenancePolicy.MinHealthyPercentage", STORED_MIN),
            p("InstanceMaintenancePolicy.MaxHealthyPercentage", STORED_MAX),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must be created with a policy the service serves, got \
             {status}: {body}"
        );

        let mut params = vec![p("AutoScalingGroupName", name.as_str())];
        params.extend(policy(row.value));
        let (status, body) = query(&router, "UpdateAutoScalingGroup", &borrowed(&params)).await;
        match row.refused {
            Refused::No => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a value the range admits must be served, got {status}: {body}"
                );
                let stored = stored_policy(&router, &name).await;
                // As on the create: what a `-1` leaves stored is the clearing rule, not the
                // range rule under test here.
                if row.value != -1 {
                    assert_eq!(
                        stored,
                        (MIN_HEALTHY.to_string(), row.value.to_string()),
                        "case {case:?}: the served update must store the policy it was given"
                    );
                }
            }
            Refused::ByTheModel | Refused::ByTheRange => {
                let expected = match row.refused {
                    Refused::ByTheModel => above_the_modelled_maximum(row.value),
                    _ => UPDATE_RANGE_MESSAGE.to_string(),
                };
                refusal_is(
                    case,
                    "UpdateAutoScalingGroup",
                    status,
                    &body,
                    &expected,
                );
                assert_eq!(
                    stored_policy(&router, &name).await,
                    (STORED_MIN.to_string(), STORED_MAX.to_string()),
                    "case {case:?}: the refused update must leave the stored policy alone"
                );
            }
        }
    }
}
