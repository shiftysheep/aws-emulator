// SPDX-License-Identifier: CC0-1.0

//! Whether the security groups a transfer location reaches its file system through are groups
//! Amazon EC2 HOLDS.
//!
//! Every `CreateLocationFsx*` operation takes a required `SecurityGroupArns`, "the Amazon
//! Resource Names (ARNs) of up to five security groups that provide access to your ... file
//! system", and the member's `@length`/`@pattern` can say only that a value is SHAPED like a
//! security group ARN — never that the account has that group. A security group is a resource
//! of Amazon EC2, so that service is the one answer to "does this account hold it", and a
//! location create resolves every entry there before it stores anything: a location whose only
//! access group was deleted could never reach its file system, and a client that gets a
//! `LocationArn` for it discovers the misconfiguration from a task execution instead of from
//! the call that made the mistake.
//!
//! Amazon EC2 is reached the way any emulated service reaches another — the AWS SDK driven
//! over the in-process callback ([`smithy_server_runtime::OperationContext::callback`]) — so
//! this crate names no other service's crate, no socket is opened and nothing outside this
//! process is reachable. The question is put with `DescribeSecurityGroups`, whose `GroupIds`
//! member selects the groups to report, one entry at a time, so the answer is about the entry
//! the refusal below has to name.
//!
//! This is a GATE: the location keeps the ARNs the request carried and nothing of the groups'
//! own records, so a refusal is served only where Amazon EC2 ANSWERED that a group is not there
//! (`services/common/src/network.rs` states which cross-service reading refuses on silence and
//! which does not). Everything else establishes nothing and refuses nothing: a value naming a
//! group of another account, which is not this emulator's to hold, an answer about Amazon EC2
//! rather than about the group (a fault, a throttle), an answer this emulator could not read,
//! and an emulator with no Amazon EC2 mounted to ask.
//!
//! Nothing is cached: a group created a moment ago resolves at once, and one that was deleted
//! stops resolving at once.

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::InvalidRequestException;

/// The ARN namespace the account's network resources live in, as every `Ec2SecurityGroupArn`
/// pattern in this model spells it.
const EC2_ARN_NAMESPACE: &str = "ec2";

/// The resource type a `SecurityGroupArns` entry names, as that member's own `@pattern` spells
/// it (`…:ec2:<region>:<account>:security-group/sg-[a-f0-9]+`).
const SECURITY_GROUP_RESOURCE_TYPE: &str = "security-group";

/// Every Amazon EC2 error code that says a value names no security group of the account:
/// `InvalidGroup.NotFound` for an identifier no group carries, and `InvalidGroupId.Malformed`
/// for one that service never issued at all. Both say the same thing about a group a transfer
/// location would reach its file system through.
///
/// The two codes are named rather than matched by prefix, because Amazon EC2's other
/// `InvalidGroup*` codes are about a group that DOES exist (`InvalidGroup.InUse`,
/// `InvalidGroup.Duplicate`) and say nothing about whether the account holds it.
const ABSENT_GROUP_CODES: [&str; 2] = ["InvalidGroup.NotFound", "InvalidGroupId.Malformed"];

/// How DataSync words a refusal of a security group reference: fixed text around two slots —
/// the ARN the request itself carried, and the group id that ARN names.
pub fn invalid_security_group_message(security_group_arn: &str, group_id: &str) -> String {
    format!(
        "Invalid EC2 security group, ARN: {security_group_arn}, reason: Security group \
         {group_id} does not exist. Please provide a valid security group that allows access to \
         your file system."
    )
}

/// The modelled client error a request naming a security group Amazon EC2 does not hold earns.
fn absent_security_group_refusal(
    security_group_arn: &str,
    group_id: &str,
) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(invalid_security_group_message(security_group_arn, group_id)),
        error_code: None,
        datasync_error_code: None,
    }
}

/// The refusal the FIRST entry of `security_group_arns` that Amazon EC2 ANSWERED it holds no
/// group for earns, and `None` where every entry this emulator could ask about resolved.
///
/// Entries are resolved in the order the request listed them, so a request naming several
/// groups is answered about the first one a caller has to fix.
///
/// `request_region` is the Region the call was signed for, used only for an entry carrying no
/// Region label of its own (`Ec2SecurityGroupArn`'s pattern admits an empty Region field): a
/// group named by an ARN is resolved in the Region THAT ARN names, because that is the endpoint
/// holding it.
///
/// `None` — establish nothing, refuse nothing — for every answer that is NOT Amazon EC2 stating
/// a group is not there, for the reasons the module documentation gives.
///
/// The list is the modelled `Ec2SecurityGroupArnList`, bounded at five entries by its own
/// `@length`, so the work here is bounded by the model rather than by the request.
///
/// Call it with NO state guard held — it awaits.
pub async fn absent_security_group(
    callback: &EmbeddedEmulator,
    request_region: &str,
    security_group_arns: &[String],
) -> Option<InvalidRequestException> {
    for security_group_arn in security_group_arns {
        let Some((client, group_id)) = endpoint_holding(callback, request_region, security_group_arn)
        else {
            continue;
        };
        if group_is_absent(&client, group_id, security_group_arn).await {
            return Some(absent_security_group_refusal(security_group_arn, group_id));
        }
    }
    None
}

/// Whether Amazon EC2 ANSWERED that this account holds no security group `group_id`.
async fn group_is_absent(
    client: &::aws_sdk_ec2::Client,
    group_id: &str,
    security_group_arn: &str,
) -> bool {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let error = match client
        .describe_security_groups()
        .group_ids(group_id)
        .send()
        .await
    {
        // Amazon EC2 reports one group per id it resolved, so an answer carrying none for the
        // one id asked about says the account holds no such group.
        Ok(answer) => return answer.security_groups().is_empty(),
        Err(error) => error,
    };
    let code = error
        .as_service_error()
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    let client_error = error
        .raw_response()
        .is_some_and(|response| response.status().is_client_error());
    if ABSENT_GROUP_CODES.contains(&code) && client_error {
        return true;
    }
    // Visible to an operator: an answer nothing can be read from establishes nothing, so
    // without this line it would be indistinguishable from a group Amazon EC2 resolved. The
    // caller's own value is rendered in its escaped `Debug` form, so an ARN carrying a newline
    // cannot forge a log line.
    ::tracing::warn!(
        security_group = ?security_group_arn,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
        "Amazon EC2 gave no answer about this security group, so nothing is established about \
         its existence"
    );
    false
}

/// The Amazon EC2 endpoint the group `security_group_arn` names is held by, as a client to ask
/// about it, together with the group id to ask about — and `None` where the value names no
/// group of this emulator to ask about at all: text that is not a security group ARN, a group
/// of another account, which is not this emulator's to hold, and a Region that would name an
/// authority the caller chose.
fn endpoint_holding<'arn>(
    callback: &EmbeddedEmulator,
    request_region: &str,
    security_group_arn: &'arn str,
) -> Option<(::aws_sdk_ec2::Client, &'arn str)> {
    let arn = ::service_common::arn::parse_of(security_group_arn, EC2_ARN_NAMESPACE)?;
    if !arn.account.is_empty() && arn.account != ::engine::emulator_account_id() {
        return None;
    }
    // `DescribeSecurityGroups` selects groups by id, which is the last segment of the resource
    // field an `Ec2SecurityGroupArn` carries; a value naming no id names nothing to ask about.
    let group_id = ::service_common::arn::resource_id_of_type(
        security_group_arn,
        SECURITY_GROUP_RESOURCE_TYPE,
    )
    .filter(|id| !id.is_empty())?;
    let region = ::service_common::arn::region_label(arn.region)
        .or_else(|| ::service_common::arn::region_label(request_region))?;
    Some((ec2_client(callback, region), group_id))
}

/// The Amazon EC2 client every question about a caller-named security group is put through, for
/// the Region that group lives in.
///
/// Built the one way this crate builds a cross-service hop (see
/// [`crate::state::fsx_file_system`]): the endpoint URL names the service's public host so the
/// request is signed and routed as that service's, while the TRANSPORT is the emulator's own
/// in-process connector, with everything a network client needs and this one cannot have turned
/// off. The credentials the callback hands over are the emulator's own: the caller's
/// `Authorization` header is never forwarded.
fn ec2_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the security group the request asked for — the ARN verbatim and
    /// the group id that ARN carries — whatever that ARN looks like.
    #[test]
    fn an_absent_security_group_is_refused_in_one_sentence() {
        // The spellings an `Ec2SecurityGroupArn` admits (the member's own `@pattern`): the
        // partitions it names, the `sg-[a-f0-9]+` id widths, and Region labels other than one.
        let rows = [
            (
                "arn:aws:ec2:us-west-2:000000000000:security-group/sg-0b52a0f5",
                "sg-0b52a0f5",
            ),
            (
                "arn:aws:ec2:eu-west-1:000000000000:security-group/sg-0123456789abcdef0",
                "sg-0123456789abcdef0",
            ),
            (
                "arn:aws-cn:ec2:cn-north-1:000000000000:security-group/sg-abcdef0123456789",
                "sg-abcdef0123456789",
            ),
            (
                "arn:aws-us-gov:ec2:us-gov-west-1:000000000000:security-group/sg-deadbeef",
                "sg-deadbeef",
            ),
        ];
        for (arn, group_id) in rows {
            let refusal = absent_security_group_refusal(arn, group_id);
            let expected = format!(
                "Invalid EC2 security group, ARN: {arn}, reason: Security group {group_id} does \
                 not exist. Please provide a valid security group that allows access to your \
                 file system."
            );
            assert_eq!(
                refusal.message.as_deref(),
                Some(expected.as_str()),
                "case {arn:?}: expected the sentence {expected:?}, got {:?}",
                refusal.message
            );
        }
    }

    /// RULE: only a value that names a security group of THIS emulator's account is a reference
    /// Amazon EC2 is asked about — text that is not a security group ARN, and a group of
    /// another account, name nothing this emulator holds, so nothing is established and nothing
    /// is refused.
    ///
    /// The rows span the forms the member's `@pattern` and the values around it admit: the
    /// account the emulator holds and one it does not, another service's namespace, another
    /// resource type of the same namespace, a resource naming no id, and text that is no ARN.
    #[test]
    fn only_this_accounts_security_group_references_are_asked_about() {
        let callback =
            EmbeddedEmulator::from_router(::smithy_server_runtime::MultiServiceRouter::new());
        let account = ::engine::emulator_account_id();
        let rows = [
            (
                "a group of this account",
                format!("arn:aws:ec2:us-west-2:{account}:security-group/sg-0b52a0f5"),
                Some("sg-0b52a0f5"),
            ),
            (
                "a group named with no Region of its own",
                format!("arn:aws:ec2::{account}:security-group/sg-00ff11ee"),
                Some("sg-00ff11ee"),
            ),
            (
                "a group of another account",
                "arn:aws:ec2:us-west-2:123456789012:security-group/sg-0b52a0f5".to_string(),
                None,
            ),
            (
                "an ARN of another service",
                format!("arn:aws:datasync:us-west-2:{account}:security-group/sg-0b52a0f5"),
                None,
            ),
            (
                "an ARN of another resource type",
                format!("arn:aws:ec2:us-west-2:{account}:subnet/subnet-0b52a0f5"),
                None,
            ),
            (
                "an ARN naming no group id",
                format!("arn:aws:ec2:us-west-2:{account}:security-group/"),
                None,
            ),
            ("text that is not an ARN at all", "sg-0b52a0f5".to_string(), None),
        ];
        for (case, arn, asked_about) in rows {
            let resolved = endpoint_holding(&callback, "us-west-2", &arn);
            let group_id = resolved.as_ref().map(|(_, id)| *id);
            assert_eq!(
                group_id, asked_about,
                "case {case:?}: expected Amazon EC2 to be asked about {asked_about:?}, got \
                 {group_id:?} for {arn:?}"
            );
        }

        // A Region that is not a Region LABEL would name an authority the caller chose rather
        // than the peer service this emulator asks, so with no label in either the ARN or the
        // signing scope there is nothing to ask at all.
        let unlabelled = format!("arn:aws:ec2::{account}:security-group/sg-0b52a0f5");
        assert!(
            endpoint_holding(&callback, "us-west-2/../other", &unlabelled).is_none(),
            "case \"no Region label anywhere\": expected Amazon EC2 not to be asked for \
             {unlabelled:?}"
        );
    }
}
