// SPDX-License-Identifier: CC0-1.0

//! WHAT a launch is refused for before it is answered the `DryRun` verdict, driven end to end
//! over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! THE RULE under test: `DryRun` "checks whether you have the required permissions for the
//! action, WITHOUT ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the
//! required permissions, the error response is DryRunOperation"
//! (`RunInstancesRequest$DryRun`), and the sentence that verdict carries SAYS the request would
//! have succeeded. So a value the request states that the service itself holds to a form or to
//! a published catalog is read FIRST and the launch is refused for it — with EC2's own code and
//! sentence for that value — whether or not the flag is set; only a launch nothing is wrong
//! with is answered the verdict.
//!
//! The values this suite covers are the three such readings a launch's own members carry:
//!
//! 1. the FORM of a security group id, which is the service's rather than the model's (the
//!    member is a plain string): a value EC2 could not have issued names no group in any
//!    account, so it is `InvalidGroupId.Malformed`, where a well-formed id the launch's network
//!    holds no group under is that network's `InvalidGroup.NotFound`;
//! 2. the instance type, held to the catalog the service publishes
//!    (`DescribeInstanceTypes`) — the type an instance is PLACED as, so a type the catalog does
//!    not hold could not have been launched;
//! 3. the ENA queues one network interface asks for, held to what the instance type's network
//!    card hands ONE interface ("the maximum number of the ENA queues for each interface",
//!    `NetworkCardInfo$MaximumEnaQueueCountPerInterface`).
//!
//! Each table row is one input along what the rule generalises over — which value is at fault,
//! which form it takes, and which published figure it is held to — and every row is sent TWICE,
//! with the flag and without it, because the rule is about which of the two answers each gets.
//! Nothing here waits on a clock.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, emulator, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: the account's default VPC and its default subnets
/// are seeded for it, so a launch that names no network of its own is still placed.
const REGION: &str = "us-east-1";

/// The AMI every launch here runs from.
const AMI: &str = "ami-0123456789abcdef0";

/// The status EC2 answers a refused launch with.
const REFUSED: u16 = 400;

/// The status EC2 carries the dry-run verdict on: "Request would have succeeded, but DryRun flag
/// is set." is a `PRECONDITION FAILED` on the wire.
const VERDICT_STATUS: u16 = 412;

/// What EC2 answers a dry run that would have gone on.
const VERDICT_CODE: &str = "DryRunOperation";

/// EC2's code for a value that is no security group id at all.
const MALFORMED_GROUP_ID_CODE: &str = "InvalidGroupId.Malformed";

/// EC2's code for a group id the launch's network resolves no group for.
const GROUP_NOT_FOUND_CODE: &str = "InvalidGroup.NotFound";

/// EC2's code for a value a parameter cannot hold.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// An instance type the published catalog holds, for the rows that are about something else.
const PUBLISHED_TYPE: &str = "t3.micro";

/// The members every launch below carries beside the ones its row is about.
fn launch(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend(extra);
    params
}

/// One `NetworkInterface.<n>.<member>` field of a launch.
fn interface(position: usize, member: &str, value: &str) -> Param {
    param(&format!("NetworkInterface.{position}.{member}"), value)
}

/// Call `RunInstances` with `params`, with the flag and without it, and answer what each call
/// reported as `(status, code, message)`.
async fn both_ways(case: &str, params: &[Param]) -> [(u16, String, String); 2] {
    let mut answers = Vec::with_capacity(2);
    for dry_run in [false, true] {
        let (router, _engine) = emulator();
        let mut sent = params.to_vec();
        if dry_run {
            sent.push(param("DryRun", "true"));
        }
        let (status, body) = call(&router, REGION, "RunInstances", &sent).await;
        assert!(
            !body.is_empty(),
            "case {case:?} (DryRun={dry_run}): the call must be answered a body"
        );
        answers.push((status, error_code(&body), error_message(&body)));
    }
    [answers[0].clone(), answers[1].clone()]
}

/// Assert that both the probe and the real call were refused with `code` and `message`.
fn refused_both_ways(case: &str, answers: &[(u16, String, String); 2], code: &str, message: &str) {
    for (dry_run, (status, reported_code, reported_message)) in answers.iter().enumerate() {
        let probe = dry_run == 1;
        assert_eq!(
            *status, REFUSED,
            "case {case:?} (DryRun={probe}): expected HTTP {REFUSED}, got {status} with code \
             {reported_code:?} and message {reported_message:?}"
        );
        assert_eq!(
            reported_code, code,
            "case {case:?} (DryRun={probe}): expected {code}, got {reported_code:?}"
        );
        assert_eq!(
            reported_message, message,
            "case {case:?} (DryRun={probe}): expected {message:?}, got {reported_message:?}"
        );
    }
}

/// RULE 1: the FORM of a security group id a launch names is read before anything is looked up
/// under it and before the verdict, so a value EC2 could not have issued is refused as malformed
/// — where a well-formed id is resolved in the launch's network and refused as not found.
#[tokio::test]
async fn a_malformed_security_group_id_is_refused_before_the_dry_run_verdict() {
    // (case, the value the launch names as a group id, whether the FORM is at fault)
    let rows: [(&str, &str, bool); 7] = [
        ("a group's NAME where its id belongs", "launch-wizard-1", true),
        ("a name that could be read as a word", "default", true),
        ("the prefix with no suffix at all", "sg-", true),
        ("too few hexadecimal digits", "sg-0123456", true),
        (
            "a digit that is not hexadecimal",
            "sg-0123456789abcdefg",
            true,
        ),
        ("an id of another resource kind", "subnet-0123456789abcdef0", true),
        // The CONTROL: a value that IS a group id, so the launch gets that network's own
        // not-found refusal rather than the malformed one.
        ("a well-formed id the network holds no group under", "sg-0000000000000ffff", false),
    ];

    for (case, named, malformed) in rows {
        let params = launch(vec![param("InstanceType", PUBLISHED_TYPE), param("SecurityGroupId.1", named)]);
        let answers = both_ways(case, &params).await;
        if malformed {
            refused_both_ways(
                case,
                &answers,
                MALFORMED_GROUP_ID_CODE,
                &format!("Invalid id: \"{named}\""),
            );
            continue;
        }
        for (dry_run, (status, code, message)) in answers.iter().enumerate() {
            let probe = dry_run == 1;
            assert_eq!(
                *status, REFUSED,
                "case {case:?} (DryRun={probe}): expected HTTP {REFUSED}, got {status} with \
                 message {message:?}"
            );
            assert_eq!(
                code, GROUP_NOT_FOUND_CODE,
                "case {case:?} (DryRun={probe}): expected {GROUP_NOT_FOUND_CODE}, got {code:?}"
            );
            assert!(
                message
                    .starts_with(&format!("The security group '{named}' does not exist in VPC ")),
                "case {case:?} (DryRun={probe}): expected the group's own not-found sentence, \
                 got {message:?}"
            );
        }
    }
}

/// RULE 2: the instance type a launch names is held to the catalog the service publishes before
/// the verdict, so a type the catalog does not hold is refused for the value — and a type it
/// holds is answered the verdict.
#[tokio::test]
async fn an_unpublished_instance_type_is_refused_before_the_dry_run_verdict() {
    // (case, the type the launch names, whether the catalog holds it) — the published row is the
    // control, so the suite shows the verdict is still reached for a launch nothing is wrong
    // with.
    let rows: [(&str, &str, bool); 6] = [
        ("a published type, mis-cased", "T3.Micro", false),
        ("a published family, mis-cased size", "t3.MICRO", false),
        ("a size no family publishes", "t3.enormous", false),
        ("a family the catalog does not hold", "zz9.large", false),
        ("a value that is no type at all", "not-a-type", false),
        ("a type the catalog holds", PUBLISHED_TYPE, true),
    ];

    for (case, named, published) in rows {
        let params = launch(vec![param("InstanceType", named)]);
        let answers = both_ways(case, &params).await;
        if !published {
            refused_both_ways(
                case,
                &answers,
                INVALID_PARAMETER_VALUE,
                &format!("Invalid value '{named}' for InstanceType."),
            );
            continue;
        }
        let (real_status, _, _) = &answers[0];
        assert_eq!(
            *real_status, 200,
            "case {case:?}: a launch of a published type is served, got {real_status}"
        );
        let (probe_status, probe_code, _) = &answers[1];
        assert_eq!(
            *probe_status, VERDICT_STATUS,
            "case {case:?}: a probe of a launch nothing is wrong with is answered the verdict, \
             got {probe_status}"
        );
        assert_eq!(
            probe_code, VERDICT_CODE,
            "case {case:?}: expected {VERDICT_CODE}, got {probe_code:?}"
        );
    }
}

/// RULE 3: the ENA queues one interface of a launch asks for are held to what that instance
/// type's network card hands ONE interface, before the verdict — so a count above the published
/// figure is refused with that figure whether or not the flag is set, and a count at it is
/// answered the verdict.
///
/// The rows differ along the TYPE and so along the figure the count is held to: the published
/// per-interface maximum climbs with the size of the host
/// (`NetworkCardInfo$MaximumEnaQueueCountPerInterface`), so each row is held to its own type's
/// figure rather than to one literal.
#[tokio::test]
async fn an_ena_queue_count_above_the_cards_maximum_is_refused_before_the_dry_run_verdict() {
    // (case, the instance type, its published per-interface maximum)
    let rows: [(&str, &str, i32); 3] = [
        ("the smallest size of a flexible-queue family", "c8gb.medium", 1),
        ("the next size up", "c8gb.large", 2),
        ("a size four times as wide", "c8gb.xlarge", 4),
    ];

    for (case, instance_type, maximum) in rows {
        // ONE above the published figure: refused, with that figure named.
        let case_above = format!("{case}: one queue above the maximum");
        let params = launch(vec![
            param("InstanceType", instance_type),
            interface(1, "DeviceIndex", "0"),
            interface(1, "EnaQueueCount", &(maximum + 1).to_string()),
        ]);
        let answers = both_ways(&case_above, &params).await;
        refused_both_ways(
            &case_above,
            &answers,
            INVALID_PARAMETER_VALUE,
            &format!(
                "The ENA queue count for an interface on network card 0 exceeds the maximum \
                 allowed value of {maximum}"
            ),
        );

        // AT the published figure: nothing is at fault, so the probe is answered the verdict and
        // the real call launches.
        let case_at = format!("{case}: at the maximum");
        let params = launch(vec![
            param("InstanceType", instance_type),
            interface(1, "DeviceIndex", "0"),
            interface(1, "EnaQueueCount", &maximum.to_string()),
        ]);
        let answers = both_ways(&case_at, &params).await;
        let (real_status, real_code, real_message) = &answers[0];
        assert_eq!(
            *real_status, 200,
            "case {case_at:?}: a count at the maximum launches, got {real_status} with code \
             {real_code:?} and message {real_message:?}"
        );
        let (probe_status, probe_code, probe_message) = &answers[1];
        assert_eq!(
            *probe_status, VERDICT_STATUS,
            "case {case_at:?}: expected HTTP {VERDICT_STATUS}, got {probe_status} with code \
             {probe_code:?} and message {probe_message:?}"
        );
        assert_eq!(
            probe_code, VERDICT_CODE,
            "case {case_at:?}: expected {VERDICT_CODE}, got {probe_code:?}"
        );
    }
}

/// A launch refused for one of these values writes nothing: no instance, and no interface for
/// the entry it named.
#[tokio::test]
async fn a_launch_refused_for_a_value_mints_nothing() {
    let (router, _engine) = emulator();
    let before = held(&router, "instanceId").await;
    let interfaces_before = held(&router, "networkInterfaceId").await;
    for params in [
        launch(vec![
            param("InstanceType", PUBLISHED_TYPE),
            param("SecurityGroupId.1", "launch-wizard-1"),
        ]),
        launch(vec![param("InstanceType", "T3.Micro")]),
        launch(vec![
            param("InstanceType", "c8gb.medium"),
            interface(1, "DeviceIndex", "0"),
            interface(1, "EnaQueueCount", "4"),
        ]),
    ] {
        let (status, body) = call(&router, REGION, "RunInstances", &params).await;
        assert_eq!(
            status, REFUSED,
            "a launch refused for a value answers HTTP {REFUSED}, got {status} with body {body}"
        );
    }
    let after = held(&router, "instanceId").await;
    assert_eq!(
        after, before,
        "refused launches mint no instance: {before} held before, {after} after"
    );
    let interfaces_after = held(&router, "networkInterfaceId").await;
    assert_eq!(
        interfaces_after, interfaces_before,
        "refused launches create no network interface: {interfaces_before} held before, \
         {interfaces_after} after"
    );
}

/// How many of `element` the account's instances and interfaces report, so a refusal can be
/// shown to have written nothing.
async fn held(router: &MultiServiceRouter, element: &str) -> usize {
    let action = if element == "instanceId" {
        "DescribeInstances"
    } else {
        "DescribeNetworkInterfaces"
    };
    let (status, body) = call(router, REGION, action, &[]).await;
    assert_eq!(status, 200, "{action} must be served, got {body}");
    body.matches(&format!("<{element}>")).count()
}
