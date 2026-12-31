// SPDX-License-Identifier: CC0-1.0

//! The ROLE a device under test is reached under, and whether Device Advisor can assume it.
//!
//! `DeviceUnderTest$deviceRoleArn` is "device's role ARN"
//! (`smithy_query(query="shape",shape="DeviceUnderTest",model_path="services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/smithy-model/com-amazonaws-iotdeviceadvisor-iotsenateservice.json")`):
//! the IAM role Device Advisor takes on to reach that device. A suite definition is stored
//! to be RUN under it, so the value is not a string the service keeps on trust — it names a
//! role, and a role this account's IAM holds nothing under, or one whose trust policy does
//! not let Device Advisor assume it, is no role the suite could ever run as. Such a
//! configuration is refused with the modelled `ValidationException` and nothing is stored.
//!
//! The question is IAM's, and it is asked the way every other service of this emulator asks
//! it — over the in-process hop to IAM's own `GetRole` and the trust-policy reading
//! ([`::service_common::iam_role::role_is_unassumable`]) — so a refusal is grounded in what
//! IAM ANSWERED: a value that names no role of this account, an answer this emulator could
//! not read, and an emulator with no IAM mounted at all refuse nothing.

/// The service principal a device role's trust policy has to admit for Device Advisor to
/// assume it: this service's own principal, the one its documentation tells a caller to
/// trust in the role a suite's devices are reached under.
pub const SERVICE_PRINCIPAL: &str = "iotdeviceadvisor.amazonaws.com";

/// The longest a role NAME may be, and the characters one may hold: IAM's own published
/// class for a role name (`roleNameType` is `len 1..64`, `@pattern ^[\w+=,.@-]+$`;
/// `smithy_query(query="shape",shape="roleNameType",model_path="services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json")`).
///
/// A value outside it names no role IAM could hold, so no lookup could find one: that is
/// what tells "this ARN is unusable" from "this ARN is long" — the length of the ARN is not
/// what decides it, the role it names is.
const MAX_ROLE_NAME_LENGTH: usize = 64;

/// True when `name` is a role name IAM could hold: inside [`MAX_ROLE_NAME_LENGTH`] and drawn
/// from the character class `roleNameType` publishes (`\w` plus `+=,.@-`, which is the ASCII
/// word characters of a Java character class).
fn is_published_role_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_ROLE_NAME_LENGTH
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_+=,.@-".contains(character))
}

/// True when `path` is an IAM path IAM could hold an entity under: `/`, or `/` followed by
/// printable characters and closed by `/` (`pathType` is
/// `@pattern ^(\u002F)|(\u002F[\u0021-\u007E]+\u002F)$`, `len 1..512`).
fn is_published_path(path: &str) -> bool {
    let Some(inner) = path.strip_prefix('/').and_then(|rest| rest.strip_suffix('/')) else {
        return path == "/";
    };
    path.chars().count() <= MAX_PATH_LENGTH
        && (inner.is_empty()
            || inner
                .chars()
                .all(|character| ('\u{21}'..='\u{7E}').contains(&character)))
}

/// The longest an IAM path may be (`pathType` is `len 1..512`). See [`is_published_path`].
const MAX_PATH_LENGTH: usize = 512;

/// The text Device Advisor refuses a device role it cannot assume with.
///
/// FIXED text whose one variable part is the MEMBER the role travelled in: it states that
/// the ARN is the problem, what the caller has to check (that the value is a valid ARN) and
/// what has to be allowed (that Device Advisor may assume the role it names), and
/// interpolates nothing from the request — so the same sentence answers a role that does not
/// exist, one whose trust policy omits this service, and a value that could never have named
/// a role at all. The apostrophe is the typographic one the service writes it with.
pub fn unassumable_role_message(member: &str) -> String {
    super::bounded_message(format!(
        "Invalid Request: There is an issue with your {member} arn. Please make sure it\u{2019}s \
         a valid ARN and allow AWS Device Advisor to assume this."
    ))
}

/// The refusal a definition configuration whose devices name a role Device Advisor cannot
/// assume earns, or `None` when every device's role is one it can.
///
/// Two readings, in this order, for each device that NAMES a role (naming the device by its
/// thing or its certificate names no role to resolve):
///
/// * whether the value could name an IAM role AT ALL — a role name or path outside the class
///   IAM publishes for one names no role this or any lookup could find, which is what makes
///   this a judgement about the ROLE rather than about the length of the ARN;
/// * whether IAM holds that role and lets Device Advisor assume it
///   ([`::service_common::iam_role::role_is_unassumable`]), which is grounded in what IAM
///   answered and refuses nothing it did not say.
///
/// The devices are walked in the order the configuration carries them, so the role a refusal
/// is about is the first the suite would have used.
pub async fn device_role_violation(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: &crate::ops::types::SuiteDefinitionConfiguration,
) -> Option<String> {
    for device in configuration.devices.iter().flatten() {
        let Some(role_arn) = device.device_role_arn.as_deref() else {
            continue;
        };
        // A value that names no role of THIS account resolves to nothing here: another
        // account's IAM is not this emulator's to ask, so there is nothing to refuse it by.
        let Some(name) = ::service_common::iam_role::role_name(role_arn) else {
            continue;
        };
        let path = ::service_common::iam_role::role_path(role_arn).unwrap_or("/");
        if !is_published_role_name(name) || !is_published_path(path) {
            return Some(unassumable_role_message("deviceRoleArn"));
        }
        if ::service_common::iam_role::role_is_unassumable(ctx, region, role_arn, SERVICE_PRINCIPAL)
            .await
        {
            return Some(unassumable_role_message("deviceRoleArn"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the service's own, fixed but for the member it is about, and it
    /// states nothing of the value it refused.
    #[test]
    fn the_refusal_states_the_member_and_nothing_of_the_value() {
        for member in ["deviceRoleArn", "devicePermissionRoleArn"] {
            let message = unassumable_role_message(member);
            assert_eq!(
                message,
                format!(
                    "Invalid Request: There is an issue with your {member} arn. Please make \
                     sure it\u{2019}s a valid ARN and allow AWS Device Advisor to assume this."
                ),
                "case {member:?}: the sentence must be the service's own"
            );
            assert!(
                message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                "case {member:?}: a refusal must fit the member it travels in, got {} characters",
                message.chars().count()
            );
        }
    }

    /// RULE: a role name or path outside the class IAM publishes for one names no role at
    /// all, whatever the length of the ARN carrying it.
    ///
    /// The rows span the name's bound (at it, one past it, far past it), its character class
    /// (every character it admits, and ones it does not), and the path (the account root, a
    /// nested one, and one whose segment carries a character no path may).
    #[test]
    fn only_a_name_and_path_iam_could_hold_name_a_role() {
        // (case, the name, whether IAM could hold it)
        let names: Vec<(&str, String, bool)> = vec![
            ("one character", "r".to_string(), true),
            ("every character the class admits", "AZaz09_+=,.@-".to_string(), true),
            ("at the published maximum", "r".repeat(MAX_ROLE_NAME_LENGTH), true),
            (
                "one character past the maximum",
                "r".repeat(MAX_ROLE_NAME_LENGTH + 1),
                false,
            ),
            (
                // The form the length bound of an ARN admits and no role name does: the ARN
                // is well within `AmazonResourceName`, and still names no role.
                "a name filling the ARN to its own maximum",
                "d".repeat(2048 - "arn:aws:iam::000000000000:role/".len()),
                false,
            ),
            ("a character outside the class (a space)", "role name".to_string(), false),
            ("a character outside the class (a slash)", "role/name".to_string(), false),
            ("a multi-byte character", "rôle".to_string(), false),
            ("an empty name", String::new(), false),
        ];
        for (case, name, holdable) in names {
            assert_eq!(
                is_published_role_name(&name),
                holdable,
                "case {case:?}: expected IAM could hold it = {holdable}, for a name of {} \
                 characters",
                name.chars().count()
            );
        }

        // (case, the path, whether IAM could hold an entity under it)
        let paths: Vec<(&str, String, bool)> = vec![
            ("the account root", "/".to_string(), true),
            ("a service-role path", "/service-role/".to_string(), true),
            ("a nested path", "/service-role/advisor/".to_string(), true),
            ("a path carrying a space", "/service role/".to_string(), false),
            (
                "a path past the published maximum",
                format!("/{}/", "p".repeat(MAX_PATH_LENGTH)),
                false,
            ),
        ];
        for (case, path, holdable) in paths {
            assert_eq!(
                is_published_path(&path),
                holdable,
                "case {case:?}: expected IAM could hold an entity under it = {holdable}"
            );
        }
    }
}
