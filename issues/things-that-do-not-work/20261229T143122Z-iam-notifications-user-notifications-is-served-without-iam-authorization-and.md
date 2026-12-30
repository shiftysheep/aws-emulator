Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__notifications.explicit-deny-overrides-wildcard-allow-on-notification-hubs-denied iam__notifications.requested-region-condition-matches-us-east-1-endpoint iam__notifications.role-with-no-policies-is-denied-user-notifications-actions iam__notifications.get-configuration-outside-role-policy-resource-denied iam__notifications.list-tags-outside-role-policy-configuration-arn-denied
Issue-Key: iam__notifications.explicit-deny-overrides-wildcard-allow-on-notification-hubs-denied|_call_in_new_session#18|AssertionError|raise AssertionError(f"{op} as the role did not settle within 10 attempts; last {last!r}")
Issue-Key: iam__notifications.requested-region-condition-matches-us-east-1-endpoint|_list_as#8|AssertionError|raise AssertionError(f"ListNotificationConfigurations did not settle in 10 attempts; last {last!r}")
Issue-Key: iam__notifications.role-with-no-policies-is-denied-user-notifications-actions|_as_role#13|AssertionError|raise AssertionError(f"{op} was expected to be refused, it returned {got!r}")
Issue-Key: iam__notifications.get-configuration-outside-role-policy-resource-denied|run#27|AssertionError|assert denied == expected, f"configuration outside the policy: expected {expected!r}, got {denied!r}"
Issue-Key: iam__notifications.list-tags-outside-role-policy-configuration-arn-denied|run#20|AssertionError|assert reached == unknown, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.notifications#Notifications
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# User Notifications is served without IAM authorization, and its not-found refusal uses the wrong code and message

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNotificationHubs, ListNotificationConfigurations, GetNotificationConfiguration, ListTagsForResource

## Description
Cause 1 of 2: notifications operations never consult the caller's identity policies — an explicit Deny, a region condition and a role with no policies at all are all served.
AWS: recorded behavior only — IAM authorization is not expressed in the Smithy model. notifications:ListNotificationHubs / ListNotificationConfigurations are authorized against the caller's policies (https://docs.aws.amazon.com/notifications/latest/userguide/security-iam.html): an explicit Deny beats a wildcard Allow, an aws:RequestedRegion condition is evaluated against the endpoint's region, and a role holding no policies is refused. Each refusal is AccessDeniedException naming the caller, the refused action and the resource, with the clause AWS picks for the failing evaluation.
Emulator: every call answers 200 (notificationHubs: [] / notificationConfigurations: []), and the checks' settle loops never see a refusal.
Why: no least-privilege model over User Notifications holds; a principal with no permissions reads the account's notification configuration surface.
Fix: the authorization step shared by the notifications handlers.
Traces: iam__notifications.explicit-deny-overrides-wildcard-allow-on-notification-hubs-denied, iam__notifications.requested-region-condition-matches-us-east-1-endpoint, iam__notifications.role-with-no-policies-is-denied-user-notifications-actions.

Cause 2 of 2: the not-found refusal carries a non-AWS error code and message, and it is returned where an authorization refusal is required.
AWS: for a configuration ARN the caller IS permitted to read but the service does not hold, the refusal is ('NotFoundException', 'Resource was not found') — fixed text, no variable parts. For a configuration ARN the caller's policy does NOT cover, the answer is AccessDeniedException 'User: <caller-arn> is not authorized to perform: notifications:GetNotificationConfiguration on resource: <configuration-arn> because no identity-based policy allows the notifications:GetNotificationConfiguration action'.
Emulator: both cases answer ('ResourceNotFoundException', 'notification configuration with arn <arn> not found'), i.e. an unmodelled code with an invented message, and the authorization case is never distinguished.
Why: clients cannot catch the modelled NotFoundException, and a denial is indistinguishable from a missing resource.
Fix: the notifications handlers' not-found error (code and message) and the ordering of the authorization check before it.
Traces: iam__notifications.get-configuration-outside-role-policy-resource-denied, iam__notifications.list-tags-outside-role-policy-configuration-arn-denied.

## Evidence
Cause 1: "list_notification_hubs as the role did not settle within 10 attempts; last ('success', {... 'notificationHubs': []})"; 'ListNotificationConfigurations did not settle in 10 attempts'; "list_notification_configurations was expected to be refused, it returned {... 'notificationConfigurations': []}".
Cause 2: expected ('AccessDeniedException', 'User: <session> is not authorized to perform: notifications:GetNotificationConfiguration on resource: <arn> because no identity-based policy allows the notifications:GetNotificationConfiguration action'), got ('ResourceNotFoundException', 'notification configuration with arn <arn> not found'); and expected ('NotFoundException', 'Resource was not found') for the granted-but-unknown ARN, got the same ResourceNotFoundException text.

## Steps to Reproduce
Cause 1: assume a role with an explicit Deny on notifications:ListNotificationHubs (and separately one with no policies) and call the API — it is served.
Cause 2: call GetNotificationConfiguration for an ARN outside the role's policy resource, and for a granted ARN the service does not hold; compare code and message with NotFoundException/'Resource was not found' and the AccessDeniedException wording.
