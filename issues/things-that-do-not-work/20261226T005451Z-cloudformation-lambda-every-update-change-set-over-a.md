Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected cloudformation__lambda.cfn-lambda-permission-action-change-replaces-the-statement cloudformation__lambda.cfn-lambda-permission-event-source-token-change-replaces-the-statement cloudformation__lambda.cfn-lambda-permission-function-name-change-replaces-the-statement cloudformation__lambda.cfn-lambda-permission-sourcearn-change-replaces-the-condition cloudformation__lambda.cfn-lambda-version-tags-added-on-update-planned-as-in-place-modify cloudformation__lambda.deploy-cfn-lambda-layer-version-license-info-change-replaces-the-version cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config cloudformation__lambda.deploy-lambda-alias-function-name-change-replaces-the-alias cloudformation__lambda.deploy-lambda-alias-name-change-replaces-alias-and-frees-old-name cloudformation__lambda.deploy-lambda-eventinvokeconfig-function-name-change-replaces-the-config cloudformation__lambda.deploy-lambda-function-name-change-replaces-the-function cloudformation__lambda.deploy-lambda-function-tenancy-config-change-replaces-the-function cloudformation__lambda.deploy-lambda-permission-source-account-change-replaces-statement cloudformation__lambda.deploy-lambda-version-description-change-replaces-the-version cloudformation__lambda.deploy-permission-principal-change-replaces-the-statement cloudformation__lambda.deploy-permission-url-auth-type-change-replaces-the-grant
Issue-Key: cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected|run#18|AssertionError|assert rows == want_rows, f"validation events {rows!r}, expected {want_rows!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-permission-action-change-replaces-the-statement|run#15|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"the change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-permission-event-source-token-change-replaces-the-statement|run#16|AssertionError|assert desc["Status"] == "CREATE_COMPLETE", f"update change set ended {desc['Status']!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-permission-function-name-change-replaces-the-statement|run#19|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"the update change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-permission-sourcearn-change-replaces-the-condition|run#18|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"the change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-version-tags-added-on-update-planned-as-in-place-modify|run#17|AssertionError|assert got == ("CREATE_COMPLETE", "AVAILABLE"), f"Version tag update: change set {got!r}"
Issue-Key: cloudformation__lambda.deploy-cfn-lambda-layer-version-license-info-change-replaces-the-version|run#26|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config|run#17|AssertionError|assert plan["Status"] == "CREATE_COMPLETE", f"the change set ended {plan['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-alias-function-name-change-replaces-the-alias|run#16|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-alias-name-change-replaces-alias-and-frees-old-name|run#14|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-eventinvokeconfig-function-name-change-replaces-the-config|run#10|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-function-name-change-replaces-the-function|run#19|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set ended {cs['Status']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-function-tenancy-config-change-replaces-the-function|run#18|WaiterError|cfn.get_waiter("change_set_create_complete").wait(
Issue-Key: cloudformation__lambda.deploy-lambda-permission-source-account-change-replaces-statement|run#17|AssertionError|assert desc["Status"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation__lambda.deploy-lambda-version-description-change-replaces-the-version|run#18|WaiterError|cfn.get_waiter("change_set_create_complete").wait(
Issue-Key: cloudformation__lambda.deploy-permission-principal-change-replaces-the-statement|run#17|WaiterError|cfn.get_waiter("change_set_create_complete").wait(
Issue-Key: cloudformation__lambda.deploy-permission-url-auth-type-change-replaces-the-grant|run#18|WaiterError|cfn.get_waiter("change_set_create_complete").wait(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd

# cloudformation__lambda: every UPDATE change set over a stack whose AWS::Lambda::Function takes its Role from Fn::GetAtt ends FAILED on a spurious PROPERTY_VALIDATION of /Properties/Role, so no Lambda resource can ever be replaced or modified by a change set (2 causes)

> _Note: this issue was identified against the code base at commit `f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
2 net-new root causes in CloudFormation's change-set property-validation pass for AWS::Lambda::* resources. Both are reached by creating a stack (which succeeds and reaches CREATE_COMPLETE) and then calling CreateChangeSet with ChangeSetType=UPDATE on the same stack.

Cause 1 of 2: an UPDATE change set over a stack that contains an AWS::Lambda::Function whose Role property is an Fn::GetAtt of an in-stack AWS::IAM::Role fails change-set validation on the Role property itself. DescribeChangeSet answers Status 'FAILED' / ExecutionStatus 'UNAVAILABLE', and the change set's only VALIDATION_ERROR operation event names ValidationPath '/Resources/<function logical id>/Properties/Role' with ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationFailureMode 'FAIL'. Because the whole plan is refused, none of the planned work is reachable: not a replacement, not an in-place modify, not the real validation of whatever property the template actually changed. Failing check ids: cloudformation__lambda.cfn-lambda-permission-action-change-replaces-the-statement, cloudformation__lambda.cfn-lambda-permission-event-source-token-change-replaces-the-statement, cloudformation__lambda.cfn-lambda-permission-function-name-change-replaces-the-statement, cloudformation__lambda.cfn-lambda-permission-sourcearn-change-replaces-the-condition, cloudformation__lambda.cfn-lambda-version-tags-added-on-update-planned-as-in-place-modify, cloudformation__lambda.deploy-cfn-lambda-layer-version-license-info-change-replaces-the-version, cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config, cloudformation__lambda.deploy-lambda-alias-function-name-change-replaces-the-alias, cloudformation__lambda.deploy-lambda-alias-name-change-replaces-alias-and-frees-old-name, cloudformation__lambda.deploy-lambda-eventinvokeconfig-function-name-change-replaces-the-config, cloudformation__lambda.deploy-lambda-function-name-change-replaces-the-function, cloudformation__lambda.deploy-lambda-function-tenancy-config-change-replaces-the-function, cloudformation__lambda.deploy-lambda-permission-source-account-change-replaces-statement, cloudformation__lambda.deploy-lambda-version-description-change-replaces-the-version, cloudformation__lambda.deploy-permission-principal-change-replaces-the-statement, cloudformation__lambda.deploy-permission-url-auth-type-change-replaces-the-grant, cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected.

AWS (Cause 1): recorded behavior only for the change-set validation surface; the Lambda Smithy model (services/service-com-amazonaws-lambda-awsgirapiservice) constrains CreateFunction.Role only as an IAM role ARN, and an Fn::GetAtt of an in-stack AWS::IAM::Role resolves to exactly such an ARN — the same template, with the same Role expression, is accepted at CreateStack in every one of these recordings, and the stack reaches CREATE_COMPLETE. On AWS an UPDATE change set over that stack reaches Status 'CREATE_COMPLETE' / ExecutionStatus 'AVAILABLE' and plans the change: Replacement='True' with RequiresRecreation 'Always' for a create-only property change (AWS::Lambda::Permission Action / EventSourceToken / FunctionName / SourceArn / SourceAccount / Principal / FunctionUrlAuthType, AWS::Lambda::Alias FunctionName and Name, AWS::Lambda::Version Description, AWS::Lambda::EventInvokeConfig FunctionName/Qualifier, AWS::Lambda::LayerVersion LicenseInfo, AWS::Lambda::Function FunctionName and TenancyConfig), or a plain in-place Modify for a mutable one (AWS::Lambda::Version Tags). The Role property is not part of any of those diffs and AWS raises no validation event for it.

Emulator (Cause 1): the change set is created, then settles FAILED/UNAVAILABLE. DescribeEvents returns exactly one VALIDATION_ERROR naming the Role property: in cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected the events read [('Fmt', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Fmt/Properties/Role')]. DescribeChangeSet's StatusReason is the generic 'Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation.' (fixed text; the error count is a value from the validation run) — the count of 1 confirms the Role event is the whole of it. The failure therefore does not depend on which property the template changed: in the logformat check the only diff is LoggingConfig.LogFormat, a mutable property, and the Role event still fires. Hypothesis: the UPDATE path validates the template's raw Role node (the unresolved {'Fn::GetAtt': [...]} object) against the Role property's ARN shape instead of validating the resolved value, a resolution the CREATE path performs correctly.

Why (Cause 1): no client can update a CloudFormation stack that contains a Lambda function wired to its own execution role — which is the shape of essentially every real Lambda template. Every `aws cloudformation create-change-set --change-set-type UPDATE`, every `sam deploy`, every `cdk deploy` of a second revision gets a FAILED change set and an ExecuteChangeSet refused with InvalidChangeSetStatus. Replacement planning, retention policies, and the DELETE_SKIPPED/DELETE_COMPLETE behaviour of replaced Lambda resources are all unreachable behind it, and the diagnostic points the client at a property it did not touch and that is in fact valid.

Fix (Cause 1): the change-set property-validation pass of the CloudFormation service crate — the AWS::Lambda::Function resource schema's Role validator and the intrinsic-function (Fn::GetAtt/Ref) resolution it is run against on the UPDATE path, which must resolve before validating exactly as the CREATE path does.

Cause 2 of 2: with the Role error removed, the change set must still report the validation failure of the property the template actually broke, at that property's path. For an AWS::Lambda::Function whose LoggingConfig.LogFormat is set to the out-of-enum lowercase 'json', AWS answers DescribeChangeSet Status 'FAILED' / ExecutionStatus 'UNAVAILABLE' with exactly one VALIDATION_ERROR event: LogicalResourceId '<function logical id>', ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationFailureMode 'FAIL', ValidationPath '/Resources/<function logical id>/Properties/LoggingConfig/LogFormat' (the logical id is a value from the template; the rest is fixed), and ExecuteChangeSet on it is refused InvalidChangeSetStatus 'ChangeSet [<change set id>] cannot be executed in its current status of [FAILED]'. The emulator emits no event at that path at all — the only event it emits is the Role one from Cause 1 — so the enum violation itself is never reported. Failing check id: cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected.

AWS (Cause 2): LoggingConfig.LogFormat accepts only 'Text' and 'JSON' (Lambda Smithy LogFormat enum); the resource schema validation is case-sensitive, so 'json' is refused while 'JSON' is accepted and updates the function.

Emulator (Cause 2): no VALIDATION_ERROR naming /Properties/LoggingConfig/LogFormat is produced; the status is FAILED for the wrong reason.

Why (Cause 2): a client that mistypes an enum value is told its Role is wrong, and a client whose Role really is wrong cannot be distinguished from one whose enum value is wrong. Correcting the named property does not clear the change set.

Fix (Cause 2): the AWS::Lambda::Function resource-schema validator's LoggingConfig.LogFormat enum check and the VALIDATION_ERROR operation event it must emit with that property's ValidationPath.

Related already-filed work, named rather than relied on: the open issue 20261127T225047Z-cloudformation-lambda-9-net-new-causes-resource-schema.md reports the opposite symptom for other checks (resource-schema validation never running, create-only changes planned as in-place) and the open issue 20261201T231516Z-cloudformation-lambda-2-causes-the-sam-transform-never.md touches CreateChangeSet validation; neither carries any of the replay keys listed above, so neither covers these.

## Evidence
Cause 1 — DescribeChangeSet Status for an UPDATE change set over a CREATE_COMPLETE stack:
  Expected (AWS): Status 'CREATE_COMPLETE', ExecutionStatus 'AVAILABLE', Changes planning Replacement='True' (create-only property change) or a plain Modify (Tags).
  Actual (emulator): Status 'FAILED', ExecutionStatus 'UNAVAILABLE'.
    cloudformation__lambda.cfn-lambda-permission-action-change-replaces-the-statement [mismatch]: AssertionError: the change set ended 'FAILED'
    cloudformation__lambda.cfn-lambda-permission-event-source-token-change-replaces-the-statement [mismatch]: AssertionError: update change set ended 'FAILED'
    cloudformation__lambda.cfn-lambda-permission-function-name-change-replaces-the-statement [mismatch]: AssertionError: the update change set ended 'FAILED'
    cloudformation__lambda.cfn-lambda-permission-sourcearn-change-replaces-the-condition [mismatch]: AssertionError: the change set ended 'FAILED'
    cloudformation__lambda.cfn-lambda-version-tags-added-on-update-planned-as-in-place-modify [mismatch]: AssertionError: Version tag update: change set ('FAILED', 'UNAVAILABLE')
    cloudformation__lambda.deploy-cfn-lambda-layer-version-license-info-change-replaces-the-version [mismatch]: AssertionError: change set ended 'FAILED'
    cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config [mismatch]: AssertionError: the change set ended 'FAILED'
    cloudformation__lambda.deploy-lambda-alias-function-name-change-replaces-the-alias [mismatch]: AssertionError: change set ended 'FAILED'
    cloudformation__lambda.deploy-lambda-alias-name-change-replaces-alias-and-frees-old-name [mismatch]: AssertionError: change set ended 'FAILED'
    cloudformation__lambda.deploy-lambda-eventinvokeconfig-function-name-change-replaces-the-config [mismatch]: AssertionError: change set ended 'FAILED'
    cloudformation__lambda.deploy-lambda-function-name-change-replaces-the-function [mismatch]: AssertionError: change set ended 'FAILED'
    cloudformation__lambda.deploy-lambda-permission-source-account-change-replaces-statement [mismatch]: AssertionError: change set 'FAILED': 'Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation.'
    cloudformation__lambda.deploy-lambda-function-tenancy-config-change-replaces-the-function [error]: botocore.exceptions.WaiterError: Waiter ChangeSetCreateComplete failed: Waiter encountered a terminal failure state: For expression "Status" we matched expected path: "FAILED"
    cloudformation__lambda.deploy-lambda-version-description-change-replaces-the-version [error]: same WaiterError on ChangeSetCreateComplete / Status FAILED
    cloudformation__lambda.deploy-permission-principal-change-replaces-the-statement [error]: same WaiterError on ChangeSetCreateComplete / Status FAILED
    cloudformation__lambda.deploy-permission-url-auth-type-change-replaces-the-grant [error]: same WaiterError on ChangeSetCreateComplete / Status FAILED

  The property the validator blames (DescribeEvents on the change set, EventType VALIDATION_ERROR), from cloudformation__lambda.cfn-lambda-function-logformat-lowercase-json-update-rejected [mismatch]:
    Expected (AWS): [('Fmt', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Fmt/Properties/LoggingConfig/LogFormat')]
    Actual (emulator): [('Fmt', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Fmt/Properties/Role')]
  ('Fmt' is the template's logical id, a per-run value; the tuple is (LogicalResourceId, ValidationName, ValidationStatus, ValidationFailureMode, ValidationPath).)

  The Role expression the validator rejects, identical in every one of these templates and accepted at CreateStack:
    "Role": {"Fn::GetAtt": ["<in-stack AWS::IAM::Role logical id>", "Arn"]}

Cause 2 — the enum violation is never reported:
  Expected (AWS): exactly one VALIDATION_ERROR at ValidationPath '/Resources/<fn>/Properties/LoggingConfig/LogFormat' for LogFormat='json'; ExecuteChangeSet then refused InvalidChangeSetStatus 'ChangeSet [<id>] cannot be executed in its current status of [FAILED]'.
  Actual (emulator): no event names that path; the only event names /Properties/Role.

## Steps to Reproduce
1. cloudformation:CreateStack with a template holding an AWS::IAM::Role trusting lambda.amazonaws.com and an AWS::Lambda::Function whose Properties include "Role": {"Fn::GetAtt": ["<that role's logical id>", "Arn"]}, Runtime python3.13, Handler index.handler and an inline Code.ZipFile. Capabilities: CAPABILITY_IAM. Wait for CREATE_COMPLETE (it succeeds).
2. cloudformation:CreateChangeSet with ChangeSetType='UPDATE' on the same stack id, passing the same template with ONE property changed — e.g. the function's LoggingConfig.LogFormat set to 'json', or a create-only property changed (AWS::Lambda::Permission Action/Principal/FunctionName/SourceArn/SourceAccount/EventSourceToken/FunctionUrlAuthType, AWS::Lambda::Alias Name or FunctionName, AWS::Lambda::Version Description, AWS::Lambda::EventInvokeConfig FunctionName, AWS::Lambda::LayerVersion LicenseInfo, AWS::Lambda::Function FunctionName or TenancyConfig), or a mutable one (AWS::Lambda::Version Tags).
3. Poll cloudformation:DescribeChangeSet until Status leaves CREATE_PENDING/CREATE_IN_PROGRESS.
   Expected: Status 'CREATE_COMPLETE', ExecutionStatus 'AVAILABLE' for every change except the out-of-enum LogFormat, which is 'FAILED'/'UNAVAILABLE'.
   Actual: Status 'FAILED', ExecutionStatus 'UNAVAILABLE' in every case.
4. cloudformation:DescribeEvents(ChangeSetName=<change set id>) and read the OperationEvents whose EventType is 'VALIDATION_ERROR'.
   Expected: no event for Role; for the LogFormat case one event at ValidationPath '/Resources/<fn>/Properties/LoggingConfig/LogFormat'.
   Actual: a single event at ValidationPath '/Resources/<fn>/Properties/Role'.
