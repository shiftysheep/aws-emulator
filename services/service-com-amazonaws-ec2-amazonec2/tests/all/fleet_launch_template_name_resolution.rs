// SPDX-License-Identifier: CC0-1.0

//! WHICH SENTENCE a fleet's launch-template specification is refused with when the NAME it
//! carries resolves to no launch template of the account, driven over the wire the service
//! speaks (`ec2Query`) through the crate's shared [`super::ec2_query`] harness.
//!
//! THE RULE: a fleet's `FleetLaunchTemplateSpecification…$LaunchTemplateName` names exactly ONE
//! launch template, so a name WITHIN the bounds the member publishes — `@length` 3..128 and
//! `@pattern` `^[a-zA-Z0-9\(\)\.\-/_]+$`
//! (`smithy_query(query="shape",shape="FleetLaunchTemplateSpecificationRequest")`) — that the
//! account holds no template under is a LOOKUP failure naming the reference the request carried:
//! HTTP 400 `InvalidLaunchTemplateName.NotFoundException` with `The specified launch template,
//! with template name <name>, does not exist.`, fixed text apart from the name the request sent.
//! A value OUTSIDE those bounds is no name at all and keeps its own separate refusal — HTTP 400
//! `InvalidLaunchTemplateName.MalformedException` with the one fixed sentence that states the
//! whole rule — and a name the account DOES hold resolves, so the fleet launches from it.
//!
//! The rows span what the rule generalises over: how long the name is (both published bounds and
//! one past each), which of the characters the pattern admits it carries, and which fleet surface
//! resolved it — the create and the modification, which read one launch-template configuration
//! list. No row is the specification.

use ec2::state::FLEET_TYPE_INSTANT;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// EC2's code and sentence for a name that is no launch template name at all — one outside the
/// member's published `@length` or character set. Fixed text end to end: it states the rule
/// rather than echoing the value back.
const MALFORMED_CODE: &str = "InvalidLaunchTemplateName.MalformedException";
const MALFORMED_SENTENCE: &str = "A launch template name must be between 3 and 128 characters, \
     and may contain letters, numbers, and the following characters: - ( ) . / _.";

/// EC2's code for a readable name no launch template of the account carries.
const NOT_FOUND_CODE: &str = "InvalidLaunchTemplateName.NotFoundException";

/// The sentence that goes with it, with the ONE variable part — the `LaunchTemplateName` the
/// request sent — substituted.
fn not_found_sentence(launch_template_name: &str) -> String {
    format!("The specified launch template, with template name {launch_template_name}, does not exist.")
}

/// The sentence a member that names a LIST of launch templates carries, which names none of the
/// request's values: what a fleet's single-template member must NOT be answered with.
const PLURAL_SENTENCE: &str =
    "At least one of the launch templates specified in the request does not exist.";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// An AMI of the published catalog a fresh account already sees, read out of the service's own
/// state because a launch template must name an image the account can resolve.
fn image_id() -> String {
    ec2::state::ComAmazonawsEc2Amazonec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// The name of the one launch template this suite's account holds.
const HELD_TEMPLATE_NAME: &str = "fleet-name-resolution-held";

/// Create that template and answer its `LaunchTemplateId`.
async fn held_template(case: &str, router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", HELD_TEMPLATE_NAME),
            p("LaunchTemplateData.ImageId", image_id()),
            p("LaunchTemplateData.InstanceType", "t3.micro"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate must succeed, got {status}: {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no launchTemplateId in {body}"))
}

/// A `CreateFleet` whose one configuration names `launch_template_name`.
async fn create_fleet_naming(
    router: &MultiServiceRouter,
    launch_template_name: &str,
) -> (u16, String) {
    call(
        router,
        REGION,
        "CreateFleet",
        &[
            p("Type", FLEET_TYPE_INSTANT),
            p(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
                launch_template_name,
            ),
            p(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                "$Latest",
            ),
            p("TargetCapacitySpecification.TotalTargetCapacity", "1"),
            p(
                "TargetCapacitySpecification.DefaultTargetCapacityType",
                "on-demand",
            ),
        ],
    )
    .await
}

/// How a row expects its name to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The name is readable and names no template: the refusal states WHICH name.
    NotFound,
    /// The value is no launch template name at all: the refusal states the rule.
    Malformed,
}

/// One name a fleet configuration may carry, and how the service must read it.
struct Row {
    case: &'static str,
    /// The name itself.
    name: String,
    expected: Expected,
}

/// A name of `length` characters built out of the letters the pattern admits.
fn letters(length: usize) -> String {
    "a".repeat(length)
}

/// The rows: the two published length bounds, one character past each of them, the punctuation
/// the pattern admits beside letters and digits, and a character it does not admit.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a name at the published minimum length",
            name: letters(3),
            expected: Expected::NotFound,
        },
        Row {
            case: "a name at the published maximum length",
            name: letters(128),
            expected: Expected::NotFound,
        },
        Row {
            case: "a name one character below the minimum",
            name: letters(2),
            expected: Expected::Malformed,
        },
        Row {
            case: "a name one character above the maximum",
            name: letters(129),
            expected: Expected::Malformed,
        },
        Row {
            case: "a name carrying every punctuation character the pattern admits",
            name: "a-b(c)d.e/f_g".to_string(),
            expected: Expected::NotFound,
        },
        Row {
            case: "a name of digits alone",
            name: "20261220".to_string(),
            expected: Expected::NotFound,
        },
        Row {
            case: "a name carrying a character the pattern does not admit",
            name: "not a template".to_string(),
            expected: Expected::Malformed,
        },
    ]
}

/// THE RULE on `CreateFleet`: an in-bounds name the account holds no template under is refused
/// with the sentence that names THAT name, and an out-of-bounds value keeps the malformed
/// refusal's own fixed sentence.
#[tokio::test]
async fn a_fleet_names_the_launch_template_name_it_could_not_resolve() {
    let (router, _engine) = emulator();
    let _held = held_template("the account's own template", &router).await;
    for row in rows() {
        let case = row.case;
        let name = row.name;
        let (status, body) = create_fleet_naming(&router, &name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        let message = error_message(&body);
        match row.expected {
            Expected::NotFound => {
                assert_eq!(
                    code, NOT_FOUND_CODE,
                    "case {case:?}: expected the name's own not-found code, got {code:?} in {body}"
                );
                let expected = not_found_sentence(&name);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert_ne!(
                    message, PLURAL_SENTENCE,
                    "case {case:?}: a member naming ONE template must not be answered the \
                     sentence for a member naming a list, got {message:?}"
                );
            }
            Expected::Malformed => {
                assert_eq!(
                    code, MALFORMED_CODE,
                    "case {case:?}: expected the malformed code, got {code:?} in {body}"
                );
                assert_eq!(
                    message, MALFORMED_SENTENCE,
                    "case {case:?}: expected {MALFORMED_SENTENCE:?}, got {message:?}"
                );
            }
        }
    }
}

/// THE RULE on the OTHER fleet surface that reads a launch-template configuration list,
/// `ModifyFleet`: the same reference, resolved the same way, is refused in the same words.
#[tokio::test]
async fn a_fleet_modification_names_the_launch_template_name_it_could_not_resolve() {
    let (router, _engine) = emulator();
    let template_id = held_template("the fleet's own template", &router).await;
    let (status, body) = call(
        &router,
        REGION,
        "CreateFleet",
        &[
            p(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                template_id,
            ),
            p(
                "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                "$Default",
            ),
            p("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case the fleet to modify: CreateFleet must succeed, got {status}: {body}"
    );
    let fleet_id =
        element(&body, "fleetId").unwrap_or_else(|| panic!("case the fleet to modify: no fleetId in {body}"));
    // Two in-bounds names of different lengths, so the modification's refusal is read to name
    // the name it was sent rather than any one value.
    for name in [letters(3), "modify-fleet/absent.template".to_string()] {
        let case = format!("ModifyFleet naming {} characters", name.len());
        let (status, body) = call(
            &router,
            REGION,
            "ModifyFleet",
            &[
                p("FleetId", fleet_id.clone()),
                // `ModifyFleetRequest$LaunchTemplateConfigs` travels under the member's own wire
                // name, `LaunchTemplateConfig` (the model's `xmlName` for it).
                p(
                    "LaunchTemplateConfig.1.LaunchTemplateSpecification.LaunchTemplateName",
                    name.clone(),
                ),
                p(
                    "LaunchTemplateConfig.1.LaunchTemplateSpecification.Version",
                    "$Latest",
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, NOT_FOUND_CODE,
            "case {case:?}: expected the name's own not-found code, got {code:?} in {body}"
        );
        let message = error_message(&body);
        let expected = not_found_sentence(&name);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// The other half of the rule: a name the account DOES hold still resolves, so the fleet is
/// created and launches from that template — the refusal above is a lookup failure and not a
/// rejection of the name form.
#[tokio::test]
async fn a_name_the_account_holds_resolves_and_the_fleet_launches() {
    let (router, _engine) = emulator();
    let _held = held_template("the account's own template", &router).await;
    let (status, body) = create_fleet_naming(&router, HELD_TEMPLATE_NAME).await;
    assert_eq!(
        status, 200,
        "case a held launch template name: CreateFleet must succeed, got {status}: {body}"
    );
    let fleet_id = element(&body, "fleetId").unwrap_or_default();
    assert!(
        fleet_id.starts_with("fleet-"),
        "case a held launch template name: expected a minted fleet id, got {fleet_id:?} in {body}"
    );
}
