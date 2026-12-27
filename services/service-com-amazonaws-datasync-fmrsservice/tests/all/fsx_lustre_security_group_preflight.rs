// SPDX-License-Identifier: CC0-1.0

//! What DataSync proves about the SECURITY GROUPS before it stores an Amazon FSx for Lustre
//! location.
//!
//! `SecurityGroupArns` names "the security groups that provide access to your FSx for Lustre
//! file system", and a security group is a resource of Amazon EC2, so a create resolves every
//! entry against that service before it stores anything: a location whose access group is gone
//! could never reach its file system.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router ([`super::fsx_lustre_filesystem_preflight`], whose harness mounts this
//! service beside this emulator's own Amazon FSx and Amazon EC2 on ONE engine). The groups the
//! cases name are groups Amazon EC2 really minted — over the same in-process callback the
//! handler resolves a reference through — so nothing here derives an id of its own.

use std::time::{Duration, Instant};

use super::fsx_lustre_filesystem_preflight::{
    assert_location_arn, call, create_request, datasync_only, ok, string, WithAmazonFsx,
};

/// The Region every DataSync request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// A second Region, so the rule is exercised where the group the ARN names does NOT live in
/// the Region holding that id: an ARN is resolved in the Region it itself names.
const OTHER_REGION: &str = "eu-west-1";

/// An account that is not this emulator's, for a group no Amazon EC2 of this emulator is asked
/// about.
const FOREIGN_ACCOUNT: &str = "123456789012";

/// How long a case waits for a condition the clock owes (a deletion settling), and how often it
/// looks again. Generous: the test waits for the CONDITION, never for a fixed time.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// An `Ec2SecurityGroupArn` of `account` in `region` for `group_id`. The form is the member's
/// own `@pattern`
/// (`^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\-0-9]*:[0-9]{12}:security-group/sg-[a-f0-9]+$`).
fn security_group_arn_of(region: &str, account: &str, group_id: &str) -> String {
    format!("arn:aws:ec2:{region}:{account}:security-group/{group_id}")
}

/// The group id an `Ec2SecurityGroupArn` carries, which is the slot the refusal's second
/// variable part comes from.
fn group_id_of(security_group_arn: &str) -> &str {
    security_group_arn
        .rsplit('/')
        .next()
        .expect("every ARN of this suite names a resource")
}

/// How DataSync words a refusal of a security group reference Amazon EC2 does not hold: the ARN
/// the request carried, verbatim, and the group id that ARN names.
fn absent_security_group_message(security_group_arn: &str) -> String {
    format!(
        "Invalid EC2 security group, ARN: {security_group_arn}, reason: Security group {} does \
         not exist. Please provide a valid security group that allows access to your file system.",
        group_id_of(security_group_arn)
    )
}

/// One VPC the account has in `region`, as the service that OWNS VPCs reports it: the default
/// VPC EC2 materialises for every Region. Nothing here mints an id.
async fn account_vpc(aws: &WithAmazonFsx, region: &str) -> String {
    let described = aws
        .ec2(region)
        .describe_vpcs()
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must report the VPCs of {region}: {error:?}"));
    described
        .vpcs()
        .iter()
        .filter_map(::aws_sdk_ec2::types::Vpc::vpc_id)
        .next()
        .unwrap_or_else(|| panic!("the account must have a default VPC in {region}"))
        .to_string()
}

/// One security group Amazon EC2 mints in `vpc_id`, as the ARN of the group that service then
/// holds and the id it answered with.
async fn create_security_group(
    aws: &WithAmazonFsx,
    region: &str,
    vpc_id: &str,
    name: &str,
) -> (String, String) {
    let created = aws
        .ec2(region)
        .create_security_group()
        .group_name(name)
        .description("the group a DataSync transfer location reaches its file system through")
        .vpc_id(vpc_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must create the security group {name}: {error:?}"));
    let group_id = created
        .group_id()
        .unwrap_or_else(|| panic!("EC2 must report the id of the security group {name}"))
        .to_string();
    (
        security_group_arn_of(region, engine::emulator_account_id(), &group_id),
        group_id,
    )
}

/// Whether Amazon EC2 still reports a group `group_id` in `region`, asked the way a client
/// confirms a deletion: a filter on the group's id, which reports the groups that match and
/// nothing about those that do not.
async fn holds_security_group(aws: &WithAmazonFsx, region: &str, group_id: &str) -> bool {
    let described = aws
        .ec2(region)
        .describe_security_groups()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("group-id")
                .values(group_id)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must answer about the group {group_id}: {error:?}"));
    !described.security_groups().is_empty()
}

/// Ask Amazon EC2 to delete a security group and look again until it reports it no longer — the
/// case waits for the CONDITION, never for a fixed time.
async fn delete_security_group(aws: &WithAmazonFsx, region: &str, group_id: &str) {
    aws.ec2(region)
        .delete_security_group()
        .group_id(group_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("EC2 must accept the deletion of {group_id}: {error:?}"));
    let giving_up_at = Instant::now() + DEADLINE;
    while Instant::now() < giving_up_at {
        if !holds_security_group(aws, region, group_id).await {
            return;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("setup: EC2 never stopped reporting the deleted security group {group_id}");
}

/// What the service must answer one `CreateLocationFsxLustre` request.
enum Expected {
    /// The request is accepted and a location is stored.
    Accepted,
    /// The request is refused about the entry this ARN names, storing nothing.
    Refused(String),
}

/// The `CreateLocationFsxLustre` body for `filesystem_arn` reached through `security_group_arns`
/// — the only thing a row of the table below varies.
fn create_request_with(filesystem_arn: &str, security_group_arns: &[String]) -> serde_json::Value {
    serde_json::json!({
        "FsxFilesystemArn": filesystem_arn,
        "SecurityGroupArns": security_group_arns,
    })
}

/// RULE: the security groups a file-system transfer location is reached through are resources of
/// Amazon EC2, so `CreateLocationFsxLustre` resolves every entry of `SecurityGroupArns` against
/// that service — each in the Region its own ARN names — and refuses the request with
/// `InvalidRequestException` (400), storing nothing, when Amazon EC2 answers that this account
/// holds no such group. The refusal names the offending entry verbatim and the group id it
/// carries: "Invalid EC2 security group, ARN: <arn>, reason: Security group <sg-id> does not
/// exist. Please provide a valid security group that allows access to your file system." A
/// group Amazon EC2 was not asked about is not refused on these grounds.
///
/// The rows differ along what the rule generalises over: groups Amazon EC2 holds, so the rule is
/// not keyed to one id; the modelled maximum of five entries, all of them held; a group that was
/// created and then deleted, in either position of a two-entry list, so the refusal follows the
/// request's own order rather than a position; id widths at both ends of what a group id admits,
/// for ids nothing was created under; the same group named in a Region that does not hold it;
/// and a group of another account, which is not this emulator's to hold.
#[tokio::test]
async fn create_location_fsx_lustre_resolves_every_security_group_in_amazon_ec2() {
    let aws = WithAmazonFsx::new();
    let (filesystem_arn, _) = aws
        .create_file_system(SIGNED_REGION, "security-group-preflight")
        .await;
    let vpc = account_vpc(&aws, SIGNED_REGION).await;

    // Five groups Amazon EC2 really holds — the modelled maximum of one request's entries —
    // and a sixth that is deleted below.
    let mut held: Vec<String> = Vec::new();
    for ordinal in 0..5 {
        let (arn, _) = create_security_group(
            &aws,
            SIGNED_REGION,
            &vpc,
            &format!("datasync-preflight-held-{ordinal}"),
        )
        .await;
        held.push(arn);
    }
    let (deleted_arn, deleted_id) =
        create_security_group(&aws, SIGNED_REGION, &vpc, "datasync-preflight-deleted").await;
    assert!(
        holds_security_group(&aws, SIGNED_REGION, &deleted_id).await,
        "setup: EC2 must report the group it just minted, {deleted_id}"
    );
    delete_security_group(&aws, SIGNED_REGION, &deleted_id).await;

    let account = engine::emulator_account_id();
    // The same live group named in a Region that holds no group of that id.
    let other_region_arn =
        security_group_arn_of(OTHER_REGION, account, group_id_of(&held[0]));
    let rows: Vec<(&str, Vec<String>, Expected)> = vec![
        (
            "a group Amazon EC2 holds",
            vec![held[0].clone()],
            Expected::Accepted,
        ),
        (
            "a second group Amazon EC2 holds",
            vec![held[1].clone()],
            Expected::Accepted,
        ),
        (
            "the modelled maximum of five groups, all held",
            held.clone(),
            Expected::Accepted,
        ),
        (
            "a group that was created and then deleted",
            vec![deleted_arn.clone()],
            Expected::Refused(deleted_arn.clone()),
        ),
        (
            "a held group followed by a deleted one",
            vec![held[0].clone(), deleted_arn.clone()],
            Expected::Refused(deleted_arn.clone()),
        ),
        (
            "a deleted group followed by a held one",
            vec![deleted_arn.clone(), held[0].clone()],
            Expected::Refused(deleted_arn.clone()),
        ),
        (
            "the shortest id nothing was created under",
            vec![security_group_arn_of(SIGNED_REGION, account, "sg-0b52a0f5")],
            Expected::Refused(security_group_arn_of(SIGNED_REGION, account, "sg-0b52a0f5")),
        ),
        (
            "a 17-character id nothing was created under",
            vec![security_group_arn_of(
                SIGNED_REGION,
                account,
                "sg-0123456789abcdef0",
            )],
            Expected::Refused(security_group_arn_of(
                SIGNED_REGION,
                account,
                "sg-0123456789abcdef0",
            )),
        ),
        (
            "a held group named in a Region that does not hold it",
            vec![other_region_arn.clone()],
            Expected::Refused(other_region_arn),
        ),
        (
            // Another account's Amazon EC2 is not this emulator's to ask, so nothing is
            // established about the group and nothing is refused.
            "a group of another account",
            vec![security_group_arn_of(
                SIGNED_REGION,
                FOREIGN_ACCOUNT,
                "sg-0b52a0f5",
            )],
            Expected::Accepted,
        ),
    ];

    let mut accepted: Vec<String> = Vec::new();
    for (case, security_group_arns, expected) in rows {
        let request = create_request_with(&filesystem_arn, &security_group_arns);
        match expected {
            Expected::Accepted => {
                let created = ok(&aws.router, "CreateLocationFsxLustre", request, case).await;
                let location_arn = string(&created, "LocationArn", case);
                assert_location_arn(&location_arn, case);
                accepted.push(location_arn);
            }
            Expected::Refused(offending_arn) => {
                let (status, parsed) = call(&aws.router, "CreateLocationFsxLustre", request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected CreateLocationFsxLustre to answer 400, got {status} \
                     with {parsed}"
                );
                let wire_type = parsed["__type"].as_str().unwrap_or_default();
                assert!(
                    wire_type.contains("InvalidRequestException"),
                    "case {case:?}: expected an InvalidRequestException, got {parsed}"
                );
                let expected_message = absent_security_group_message(&offending_arn);
                assert_eq!(
                    parsed["message"].as_str(),
                    Some(expected_message.as_str()),
                    "case {case:?}: expected the refusal to say {expected_message:?}, got {parsed}"
                );
            }
        }
    }

    // Every refused create stored nothing: the listing holds exactly the accepted locations.
    let listed = aws.held_locations("listing").await;
    assert_eq!(
        listed, accepted,
        "case \"listing\": expected only the accepted locations, got {listed:?}"
    );
}

/// RULE: an accepted entry is the one the location KEEPS, so a location created through a group
/// Amazon EC2 holds reads back through `DescribeLocationFsxLustre` reporting that very group.
#[tokio::test]
async fn the_accepted_groups_are_what_the_stored_location_reports() {
    let case = "round trip";
    let aws = WithAmazonFsx::new();
    let (filesystem_arn, _) = aws
        .create_file_system(SIGNED_REGION, "security-group-roundtrip")
        .await;
    let vpc = account_vpc(&aws, SIGNED_REGION).await;
    let (first_arn, _) =
        create_security_group(&aws, SIGNED_REGION, &vpc, "datasync-roundtrip-first").await;
    let (second_arn, _) =
        create_security_group(&aws, SIGNED_REGION, &vpc, "datasync-roundtrip-second").await;

    let groups = vec![first_arn, second_arn];
    let created = ok(
        &aws.router,
        "CreateLocationFsxLustre",
        create_request_with(&filesystem_arn, &groups),
        case,
    )
    .await;
    let location_arn = string(&created, "LocationArn", case);

    let described = ok(
        &aws.router,
        "DescribeLocationFsxLustre",
        serde_json::json!({ "LocationArn": location_arn }),
        case,
    )
    .await;
    assert_eq!(
        described["SecurityGroupArns"],
        serde_json::json!(groups),
        "case {case:?}: expected the groups the request named, got {described}"
    );
}

/// RULE: a refusal has to be grounded in what the OWNER of the resource answered, so an emulator
/// with no Amazon EC2 mounted refuses nothing — the very references the cases above are refused
/// for are accepted here, because nothing was asked about them.
#[tokio::test]
async fn nothing_is_refused_when_amazon_ec2_cannot_be_asked() {
    let router = datasync_only();
    let account = engine::emulator_account_id();
    let filesystem_arn = format!("arn:aws:fsx:{SIGNED_REGION}:{account}:file-system/fs-0b52a0f5");

    // One reference per id width the rows above refuse, in both Regions.
    let arns = [
        security_group_arn_of(SIGNED_REGION, account, "sg-0b52a0f5"),
        security_group_arn_of(SIGNED_REGION, account, "sg-0123456789abcdef0"),
        security_group_arn_of(OTHER_REGION, account, "sg-00ff11ee"),
    ];
    for arn in arns {
        let case = format!("no Amazon EC2 mounted, {arn}");
        let created = ok(
            &router,
            "CreateLocationFsxLustre",
            create_request(&filesystem_arn, &arn),
            &case,
        )
        .await;
        assert_location_arn(&string(&created, "LocationArn", &case), &case);
    }
}
