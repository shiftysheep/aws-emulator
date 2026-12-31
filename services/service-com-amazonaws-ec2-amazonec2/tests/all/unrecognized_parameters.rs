// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the parameter an ec2Query request states that the shape it placed it ON
//! does not declare, driven over the wire this service speaks: an
//! `application/x-www-form-urlencoded` POST answered with XML.
//!
//! The rule under test: a request parameter whose key names no member of the shape at the
//! position it sits at is refused HTTP 400 `UnknownParameter`, with the sentence EC2 words for
//! that class naming the offending segment as the client spelled it — rather than served with
//! the value quietly dropped. The position is the whole of it: the same member name is a
//! parameter of the API where the model declares it and no parameter at all one level up, so a
//! client that places it at the wrong depth is told so instead of being handed a resource it
//! believes carries that setting.
//!
//! Four things follow, and each is a test below, with a fifth on what the reading costs:
//!
//! 1. a parameter no shape declares is refused, at every depth a request writes one at — a
//!    parameter of the request itself, a member of a nested structure, a member of an element of
//!    a list — and on operations that report as well as ones that write;
//! 2. the very same member names ARE parameters at the positions the model declares them, so
//!    such a request is served and what it wrote reads back;
//! 3. a request refused this way wrote nothing: the create it named left no resource behind;
//! 4. the fields the PROTOCOL carries beside the input's own members — the `Action` it routes on
//!    and the API `Version` — are no parameters of any input shape and are never refused, which
//!    every other row of this suite rests on;
//! 5. the reading is of the parameter LIST, so a long well-formed list, and a key addressing a
//!    position deeper than any shape of this model nests, are both answered.
//!
//! Every row is a distinct input along what the rule generalises over — which operation, which
//! depth, which member — so the request any one recording made is one row rather than the
//! specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;

use super::ec2_query::{call, element, elements, emulator, error_code, error_message, filters};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The code EC2 answers a parameter the API does not have with.
const UNKNOWN_PARAMETER: &str = "UnknownParameter";

/// The status that refusal carries.
const REFUSED_STATUS: u16 = 400;

/// An AMI id of the right FORM for the launch parameters the rows below carry: a launch template
/// stores its parameters without resolving them, so which image it names is not the subject.
const SOME_AMI: &str = "ami-00000000000000001";

/// A `(name, value)` form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// The sentence EC2 words for `parameter`, as this suite expects to read it back.
fn expected_message(parameter: &str) -> String {
    format!("The parameter {parameter} is not recognized")
}

/// The launch parameters every launch-template row carries beside the parameter under test: a
/// name for the template and an image for the launch, so the only thing wrong with a refused row
/// is the parameter it adds.
fn launch_template(name: &str) -> Vec<(String, String)> {
    vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", SOME_AMI),
    ]
}

/// One row of the refusal table: the case, the operation, the form fields, and the parameter the
/// refusal must name.
type RefusedRow = (&'static str, &'static str, Vec<(String, String)>, &'static str);

/// The requests that state a parameter no shape of the model declares, spanning the depths a
/// parameter list writes one at and the operations that carry them.
fn refused_rows() -> Vec<RefusedRow> {
    vec![
        (
            "a parameter of a report that no input shape declares",
            "DescribeVpcs",
            vec![p("AssociatePublicIpAddress", "true")],
            "AssociatePublicIpAddress",
        ),
        (
            "a misspelled parameter of a create",
            "CreateVpc",
            vec![p("CidrBlockk", "10.9.0.0/16")],
            "CidrBlockk",
        ),
        (
            "another operation's parameter sent to a report",
            "DescribeVpcs",
            vec![p("LaunchTemplateName", "somewhere-else")],
            "LaunchTemplateName",
        ),
        (
            "a member of an element of a list that the element shape does not declare",
            "DescribeVpcs",
            vec![p("Filter.1.Name", "state"), p("Filter.1.Nmae", "available")],
            "Nmae",
        ),
        (
            "a per-interface member placed on the launch parameters themselves",
            "CreateLaunchTemplate",
            [
                launch_template("misplaced-public-ip-flag"),
                vec![p("LaunchTemplateData.AssociatePublicIpAddress", "true")],
            ]
            .concat(),
            "AssociatePublicIpAddress",
        ),
        (
            "a misspelled member of the launch parameters",
            "CreateLaunchTemplate",
            [
                launch_template("misspelled-image-member"),
                vec![p("LaunchTemplateData.ImageIdentifier", SOME_AMI)],
            ]
            .concat(),
            "ImageIdentifier",
        ),
        (
            "a member placed on a nested structure that does not declare it",
            "CreateLaunchTemplate",
            [
                launch_template("misplaced-monitoring-member"),
                vec![p(
                    "LaunchTemplateData.Monitoring.AssociatePublicIpAddress",
                    "true",
                )],
            ]
            .concat(),
            "AssociatePublicIpAddress",
        ),
        (
            "a member placed on an element of a list of structures that does not declare it",
            "CreateLaunchTemplate",
            [
                launch_template("misplaced-interface-member"),
                vec![
                    p("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
                    p("LaunchTemplateData.NetworkInterface.1.Monitoring", "true"),
                ],
            ]
            .concat(),
            "Monitoring",
        ),
        (
            "a member placed three structures deep that does not declare it",
            "CreateLaunchTemplate",
            [
                launch_template("misplaced-ebs-member"),
                vec![p(
                    "LaunchTemplateData.BlockDeviceMapping.1.Ebs.AssociatePublicIpAddress",
                    "true",
                )],
            ]
            .concat(),
            "AssociatePublicIpAddress",
        ),
        (
            // A client that passes `GetLaunchTemplateData`'s whole OUTPUT as the launch
            // parameters states them one level too deep: the launch parameters declare no
            // member of their own name, so the request is refused for that parameter rather
            // than served, and rather than read as launch parameters that name nothing.
            "the launch parameters wrapped in a second parameter of their own name",
            "CreateLaunchTemplate",
            vec![
                p("LaunchTemplateName", "launch-parameters-wrapped"),
                p("LaunchTemplateData.LaunchTemplateData.ImageId", SOME_AMI),
            ],
            "LaunchTemplateData",
        ),
    ]
}

/// RULE 1: every one of those is refused `UnknownParameter`, naming the segment the client sent.
#[tokio::test]
async fn a_parameter_no_shape_declares_is_refused_naming_it() {
    let (router, _engine) = emulator();

    for (case, action, params, parameter) in refused_rows() {
        let (status, body) = call(&router, REGION, action, &params).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS} from {action}, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            UNKNOWN_PARAMETER,
            "case {case:?}: expected the code {UNKNOWN_PARAMETER}, got {:?} with body {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected_message(parameter),
            "case {case:?}: expected the sentence {:?}, got {:?}",
            expected_message(parameter),
            error_message(&body)
        );
    }
}

/// One row of the served table: the case, the operation and the form fields it carries.
type ServedRow = (&'static str, &'static str, Vec<(String, String)>);

/// The requests whose every parameter names a member of the shape it sits on — including the
/// very member names the rows above are refused for, written at the positions the model declares
/// them.
fn served_rows() -> Vec<ServedRow> {
    vec![
        (
            "a report carrying no parameter at all",
            "DescribeVpcs",
            Vec::new(),
        ),
        (
            "a report narrowed by a filter",
            "DescribeVpcs",
            filters(&[("state", &["available"])]),
        ),
        ("a create", "CreateVpc", vec![p("CidrBlock", "10.8.0.0/16")]),
        (
            "the per-interface flag written on a network interface",
            "CreateLaunchTemplate",
            [
                launch_template("declared-public-ip-flag"),
                vec![
                    p("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
                    p(
                        "LaunchTemplateData.NetworkInterface.1.AssociatePublicIpAddress",
                        "true",
                    ),
                ],
            ]
            .concat(),
            ),
        (
            "a flag on a nested structure the model declares it on",
            "CreateLaunchTemplate",
            [
                launch_template("declared-monitoring-flag"),
                vec![p("LaunchTemplateData.Monitoring.Enabled", "true")],
            ]
            .concat(),
        ),
    ]
}

/// RULE 2: each of those is served, so the rule refuses a parameter for the POSITION it was
/// written at rather than for the name it carries.
#[tokio::test]
async fn a_parameter_the_shape_declares_is_served_at_that_position() {
    let (router, _engine) = emulator();

    for (case, action, params) in served_rows() {
        let (status, body) = call(&router, REGION, action, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
        );
    }
}

/// RULE 2, read back: the flag the served launch template wrote at the position the model
/// declares it is what the stored launch parameters carry.
#[tokio::test]
async fn the_flag_written_at_the_declared_position_reads_back() {
    let (router, _engine) = emulator();
    let name = "public-ip-flag-round-trip";

    let created = [
        launch_template(name),
        vec![
            p("LaunchTemplateData.NetworkInterface.1.DeviceIndex", "0"),
            p(
                "LaunchTemplateData.NetworkInterface.1.AssociatePublicIpAddress",
                "true",
            ),
        ],
    ]
    .concat();
    let (status, body) = call(&router, REGION, "CreateLaunchTemplate", &created).await;
    assert_eq!(
        status, 200,
        "the create must be served, got {status} with body {body}"
    );

    let (status, body) = call(
        &router,
        REGION,
        "DescribeLaunchTemplateVersions",
        &[p("LaunchTemplateName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored parameters must read back, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "associatePublicIpAddress").as_deref(),
        Some("true"),
        "the stored interface must carry the flag the create wrote, body {body}"
    );
}

/// RULE 3: a request refused this way performed nothing — the create it named left no launch
/// template behind, so the refusal stops the call rather than following it.
#[tokio::test]
async fn a_refused_request_writes_nothing() {
    let (router, _engine) = emulator();
    let name = "never-created-template";

    let refused = [
        launch_template(name),
        vec![p("LaunchTemplateData.AssociatePublicIpAddress", "true")],
    ]
    .concat();
    let (status, body) = call(&router, REGION, "CreateLaunchTemplate", &refused).await;
    assert_eq!(
        status, REFUSED_STATUS,
        "the create must be refused, got {status} with body {body}"
    );

    let (status, body) = call(&router, REGION, "DescribeLaunchTemplates", &[]).await;
    assert_eq!(
        status, 200,
        "the report of this account's launch templates must be served, got {status} with \
         body {body}"
    );
    assert!(
        !elements(&body, "launchTemplateName").iter().any(|reported| reported == name),
        "no launch template may be reported under {name:?}, body {body}"
    );
}

/// RULE 4: the two fields the protocol itself carries are no parameters of an input shape and
/// are never refused for not being declared — asserted on an operation whose input declares no
/// member the request writes at all, so nothing but those two fields is in the list.
#[tokio::test]
async fn the_protocol_fields_are_not_parameters_of_the_input() {
    let (router, _engine) = emulator();

    let (status, body) = call(&router, REGION, "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        status, 200,
        "a request carrying only the protocol's own fields must be served, got {status} with \
         body {body}"
    );
    assert_ne!(
        error_code(&body),
        UNKNOWN_PARAMETER,
        "the protocol's own fields must never be refused as parameters, body {body}"
    );
}

/// The reading is of the parameter LIST, so what it costs grows with that list and with nothing
/// else: a request that writes a long, well-formed list of structures is read to the end and
/// answered on its own terms — served, or refused for the SIZE of the list by the operation's
/// own ceiling, never refused as a parameter the API does not have — and so is one whose key
/// addresses a position deeper than any parameter of this API, the second naming the first
/// segment that is no member rather than reading on. Both complete by the reading being linear
/// in the list; neither asserts on the clock.
#[tokio::test]
async fn a_long_parameter_list_is_still_answered() {
    let (router, _engine) = emulator();

    // Rows: how many filter structures the list carries. One is inside the ceiling the read
    // puts on how many filters it evaluates, the rest are above it — the last above the bound
    // the list is read under too, so the elements past it are read without any parameter being
    // placed. Either way the answer is about the filters, not about an unknown parameter.
    for count in [1usize, 64, 2_000, 5_000] {
        let case = format!("a report narrowed by {count} filters");
        let mut params = Vec::new();
        for index in 1..=count {
            params.push(p(&format!("Filter.{index}.Name"), "state"));
            params.push(p(&format!("Filter.{index}.Value.1"), "available"));
        }
        let (status, body) = call(&router, REGION, "DescribeVpcs", &params).await;
        let expected = if count <= ec2::state::MAX_FILTERS {
            200
        } else {
            REFUSED_STATUS
        };
        assert_eq!(
            status, expected,
            "case {case:?}: a well-formed list of any length must be read to the end and \
             answered on its own terms, got {status} with body {body}"
        );
        assert_ne!(
            error_code(&body),
            UNKNOWN_PARAMETER,
            "case {case:?}: a well-formed list must never be refused as a parameter the API \
             does not have, body {body}"
        );
    }

    // A key that addresses far more positions than any shape of this model nests: the first
    // segment inside the launch parameters names no member of them, which is the whole refusal.
    let deep = format!("LaunchTemplateData.{}", vec!["Nowhere"; 500].join("."));
    let (status, body) = call(
        &router,
        REGION,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", "deeply-addressed-parameter"),
            p(&deep, "true"),
        ],
    )
    .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "a deeply addressed parameter must be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_message(&body),
        expected_message("Nowhere"),
        "the refusal must name the first segment that is no member, got {:?}",
        error_message(&body)
    );
}
