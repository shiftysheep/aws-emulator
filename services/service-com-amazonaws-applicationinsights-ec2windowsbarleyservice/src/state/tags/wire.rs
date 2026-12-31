// SPDX-License-Identifier: CC0-1.0

//! The ARN an application is named by ON THE WIRE, read back to the application
//! it names.
//!
//! RULE: the ARN this service publishes for an application
//! (`arn:<partition>:applicationinsights:<region>:<account>:application/resource-group/<group>`)
//! resolves back to the resource group that application was created over, and an
//! ARN naming no application of this account resolves to nothing — so what a
//! caller may address an application by is exactly what this service hands out
//! for it.
//!
//! The tagging operations' own behaviour over the wire — what a write stores and
//! what a read reports — is `tests/all/application_lifecycle.rs`, and the
//! sentence a refused tag earns is `tests/all/element_constraint_refusals.rs`.

use super::{application_arn, tagged_resource_group};

/// One ARN a caller may name: the case it stands for, the ARN itself and the
/// resource group it names, if any.
type ArnRow<'s> = (&'s str, String, Option<&'s str>);

/// RULE: an application's ARN resolves back to the resource group it was created
/// over, and an ARN that names no application of this account resolves to
/// nothing.
///
/// The rows span what the rule generalises over: the region and the partition
/// (neither identifies the resource), the group's own spelling, and each way an
/// ARN can fail to name an application — another service, another account,
/// another resource path, no group at all, and text that is no ARN.
#[test]
fn an_application_arn_resolves_to_its_resource_group() {
    let account = ::engine::emulator_account_id();
    let rows: Vec<ArnRow<'_>> = vec![
        (
            "the ARN this service mints",
            application_arn("us-east-1", "web-group"),
            Some("web-group"),
        ),
        (
            "the same group in another region",
            application_arn("eu-west-3", "web-group"),
            Some("web-group"),
        ),
        (
            "a group whose name carries the separators a group name admits",
            application_arn("us-west-2", "sim.group-1_2"),
            Some("sim.group-1_2"),
        ),
        (
            "another partition",
            format!(
                "arn:aws-cn:applicationinsights:cn-north-1:{account}:application/resource-group/g"
            ),
            Some("g"),
        ),
        (
            "another service's resource",
            format!("arn:aws:ec2:us-east-1:{account}:instance/i-0123456789abcdef0"),
            None,
        ),
        (
            "another account's application",
            "arn:aws:applicationinsights:us-east-1:000000000001:application/resource-group/g"
                .to_string(),
            None,
        ),
        (
            "another resource of this service",
            format!("arn:aws:applicationinsights:us-east-1:{account}:problem/p-1"),
            None,
        ),
        (
            // The shared parse requires a partition and a vendor, so an ARN
            // missing either is not one at all.
            "an ARN with no partition",
            format!("arn::applicationinsights:us-east-1:{account}:application/resource-group/g"),
            None,
        ),
        (
            "the application path with no group after it",
            format!(
                "arn:aws:applicationinsights:us-east-1:{account}:application/resource-group/"
            ),
            None,
        ),
        ("not an ARN at all", "web-group".to_string(), None),
    ];

    for (case, arn, expected) in rows {
        let resolved = tagged_resource_group(&arn);
        assert_eq!(
            resolved, expected,
            "case {case:?}: expected {expected:?} for {arn:?}, got {resolved:?}"
        );
    }
}
