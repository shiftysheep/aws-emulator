// SPDX-License-Identifier: CC0-1.0

//! IAM Identity Center account assignments through the Step Functions AWS SDK integration.
//! The SDK token is `ssoadmin`, but the SSO Admin Smithy model signs with `sso`
//! and uses the same namespace for IAM actions and resource ARNs.

use super::*;

pub(super) const NAMESPACE: &str = "sso";
pub(super) const CREATE: &str = "sso:createAccountAssignment";
pub(super) const DELETE: &str = "sso:deleteAccountAssignment";

pub(super) static API: Api = Api {
    namespace: NAMESPACE,
    action_prefix: None,
    signing_name: NAMESPACE,
    endpoint_prefix: NAMESPACE,
    wire: Wire::Json {
        target_prefix: "SWBExternalService",
        version: "1.1",
    },
    sdk_id: "SSO Admin",
    error_prefix: "SsoAdmin",
    sdk_error_prefix: "SsoAdmin",
    sdk_client: "SsoAdmin",
    sdk_exception: "SsoAdminException",
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    member_case: MemberCase::Pascal,
    query_compatible: false,
    models_errors: true,
};

pub(super) fn is_assignment(integration: &str) -> bool {
    matches!(integration, CREATE | DELETE)
}

pub(super) const fn assignment(integration: &'static str) -> TargetResource {
    TargetResource {
        integration,
        action: None,
        member: "InstanceArn",
        default: None,
        named: TargetNaming::Arn,
        denied: Some(Denied {
            exception: COMMON_ACCESS_DENIED_CODE,
            code: COMMON_ACCESS_DENIED_CODE,
            status: TARGET_FORBIDDEN_STATUS,
        }),
    }
}

/// Both writes require permission on the instance, permission set and target account.
/// The account ARN is global, and its ID is the target of the assignment, which can
/// differ from the account that owns the state machine.
pub(super) fn resources(request: &Value) -> Vec<String> {
    use target_resources::named_at;
    let mut resources = named_at(request, &["InstanceArn"], None);
    let partition = resources
        .first()
        .and_then(|arn| service_common::arn::parse(arn))
        .map_or("aws", |arn| arn.partition);
    let accounts: Vec<_> = named_at(request, &["TargetId"], None)
        .into_iter()
        .map(|id| format!("arn:{partition}:sso:::account/{id}"))
        .collect();
    resources.extend(named_at(request, &["PermissionSetArn"], None));
    resources.extend(accounts);
    resources
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assignment_tasks_sign_as_sso_and_authorize_all_three_resources() {
        let instance = "arn:aws:sso:::instance/ssoins-0123456789abcdef";
        let permission = "arn:aws:sso:::permissionSet/ssoins-0123456789abcdef/ps-0123456789abcdef";
        let account = "arn:aws:sso:::account/123456789012";
        let request = json!({
            "InstanceArn": instance, "PermissionSetArn": permission,
            "PrincipalType": "USER", "PrincipalId": "abcd1234-1234-1234-1234-123456789012",
            "TargetType": "AWS_ACCOUNT", "TargetId": "123456789012"
        });

        for (action, operation) in [
            ("createAccountAssignment", "CreateAccountAssignment"),
            ("deleteAccountAssignment", "DeleteAccountAssignment"),
        ] {
            let call = read(&format!("arn:aws:states:::aws-sdk:ssoadmin:{action}")).unwrap();
            assert_eq!(call.api.signing_name, "sso");
            assert_eq!(
                call.task_error("ConflictException"),
                "SsoAdmin.ConflictException"
            );
            let wire = wired(&call, &request).unwrap();
            assert_eq!(wire.target, Some(format!("SWBExternalService.{operation}")));
            assert_eq!(
                serde_json::from_slice::<Value>(&wire.body).unwrap(),
                request
            );
            assert_eq!(
                access_requests(&call, &request, "us-east-1"),
                [instance, permission, account].map(|arn| (format!("sso:{operation}"), arn.into()))
            );
        }
    }

    #[test]
    fn unrelated_writes_and_non_sdk_aliases_are_not_enabled() {
        assert!(read("arn:aws:states:::aws-sdk:ssoadmin:deleteInstance").is_err());
        assert!(aws_sdk_call("ssoadmin", "createAccountAssignment").is_err());
        assert!(aws_sdk_call("sso", "createAccountAssignment").is_err());
        assert!(read("arn:aws:states:::ssoadmin:createAccountAssignment").is_err());
    }
}
