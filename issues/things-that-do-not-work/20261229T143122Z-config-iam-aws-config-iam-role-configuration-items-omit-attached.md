Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__iam.iam-policy-in-use-rule-follows-the-policy-attachment-by-usage-type config__iam.iam-policy-in-use-rule-without-policy-arn-rejected config__iam.put-config-rule-update-denied-for-a-rule-outside-the-policy-resource
Issue-Key: config__iam.iam-policy-in-use-rule-follows-the-policy-attachment-by-usage-type|_role_item_policies#17|AssertionError|raise AssertionError(f"the role's configuration item lists {seen!r}, expected {want!r}")
Issue-Key: config__iam.iam-policy-in-use-rule-without-policy-arn-rejected|_refused#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: config__iam.put-config-rule-update-denied-for-a-rule-outside-the-policy-resource|run#20|AssertionError|assert got == want, f"updating a rule outside the Resource gave {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# AWS Config: IAM role configuration items omit attached policies, IAM_POLICY_IN_USE accepts no policyArn, and the PutConfigRule denial names the rule by name

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule, GetResourceConfigHistory

## Description
Cause 1 of 3: the configuration item recorded for an IAM role lists no attached managed policies, so the IAM_POLICY_IN_USE rule cannot follow the attachment.
AWS: recorded behavior only. Config's configuration item for AWS::IAM::Role carries the role's attached managed policy ARNs, and the managed rule evaluates compliance from them by usage type.
Emulator: the role's configuration item lists [] where the attached policy ARN is required.
Why: every managed or custom rule that reads role attachments evaluates against empty state and reports the wrong compliance.
Fix: the Config recorder's configuration-item builder for IAM roles.
Traces: config__iam.iam-policy-in-use-rule-follows-the-policy-attachment-by-usage-type.

Cause 2 of 3: PutConfigRule accepts an IAM_POLICY_IN_USE rule with no policyArn input parameter.
AWS: the managed rule requires its policyArn parameter; a PutConfigRule without it is refused (InvalidParameterValueException naming the missing required parameter) and no rule is stored.
Emulator: the call answers 200 with an empty body and the rule is stored.
Why: a misconfigured rule is accepted and then silently never evaluates; the validation a client relies on to catch the mistake at deploy time is absent.
Fix: PutConfigRule's parameter validation for managed rule identifiers.
Traces: config__iam.iam-policy-in-use-rule-without-policy-arn-rejected.

Cause 3 of 3: the config:PutConfigRule denial names the rule by name where AWS names the config-rule ARN.
AWS: recorded behavior only for the message. The refusal reads 'User: <caller-arn> is not authorized to perform: config:PutConfigRule on resource: arn:aws:config:<region>:<account>:config-rule/<config-rule-id> because no identity-based policy allows the config:PutConfigRule action' — fixed text with the caller, the action and the rule's ARN resolved from the request and state.
Emulator: the message names the bare rule name instead of that ARN.
Why: a caller that parses the denial to learn which resource was refused, or compares it with AWS's wording, is misled; the code (AccessDeniedException) and status are right.
Fix: the config denial-message builder's resource rendering for PutConfigRule.
Traces: config__iam.put-config-rule-update-denied-for-a-rule-outside-the-policy-resource.

## Evidence
Cause 1: "the role's configuration item lists [], expected ['arn:aws:iam::<account>:policy/<name>']".
Cause 2: "the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200 ...}}".
Cause 3: got ('AccessDeniedException', 'User: <session> ... on resource: <rule-name> because no identity-based policy allows the config:PutConfigRule action'); expected the same with 'on resource: arn:aws:config:<region>:<account>:config-rule/<rule-id>'.

## Steps to Reproduce
Cause 1: attach a managed policy to a role and read the role's configuration item from Config.
Cause 2: PutConfigRule with SourceIdentifier IAM_POLICY_IN_USE and no policyArn in InputParameters.
Cause 3: grant config:PutConfigRule on one config-rule ARN and call it for another rule; read the AccessDeniedException message.
