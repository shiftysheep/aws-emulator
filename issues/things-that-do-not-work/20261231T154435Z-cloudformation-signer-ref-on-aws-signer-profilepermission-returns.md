Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__signer.deploy-signer-signingprofile-and-profilepermission-round-trip-and-delete
Issue-Key: cloudformation__signer.deploy-signer-signingprofile-and-profilepermission-round-trip-and-delete|run#9|AssertionError|assert outputs["PermissionRef"] == f"{_STATEMENT_ID}|{profile_name}", (
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.signer#WallabyService
Issue-Commit: 1a6ce7b169b3568f1dc78a341fb9392adf0fb9ff

# cloudformation__signer: Ref on AWS::Signer::ProfilePermission returns a generated physical name instead of the resource's composite id '<StatementId>|<ProfileName>'

> _Note: this issue was identified against the code base at commit `1a6ce7b169b3568f1dc78a341fb9392adf0fb9ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
One net-new root cause on CloudFormation stacks that deploy AWS::Signer::ProfilePermission.

Cause 1 of 1: the physical resource id CloudFormation assigns to an AWS::Signer::ProfilePermission is an auto-generated stack-scoped name, so {"Ref": "Permission"} resolves to that name instead of the resource's composite primary identifier.

AWS: recorded behavior only — AWS::Signer::ProfilePermission is a CloudFormation resource type, not an operation in the Smithy API model (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json models only the stack API; its Output shape carries OutputKey/OutputValue/Description/ExportName). The resource type's primary identifier is composite — StatementId plus ProfileName — and CloudFormation renders a composite primary identifier as its parts joined by '|', so the resource's physical id, and therefore Ref, is exactly '<StatementId>|<ProfileName>' with both parts taken from the resource's own properties (here the declared StatementId and the ProfileName the Fn::GetAtt on the sibling SigningProfile resolved to). No auto-generated name is involved: a resource whose primary identifier is made of declared properties is never given a '<stack>-<logicalId>-<suffix>' name. The call itself is a 200 DescribeStacks, no error code — the defect is the VALUE of an Outputs row.

Emulator: the stack reaches CREATE_COMPLETE and DescribeStacks now returns the Outputs rows with values, but the PermissionRef output reads back as CloudFormation's generic generated physical name for the logical resource — of the shape '<stack-name>-<logical-id>-<random-suffix>' (recorded: 'sim2real-sigprof-72c46bd4bab6-Permission-36CB5F7A65F1', where the stack name, logical id 'Permission' and the suffix are per-run values) — rather than '<StatementId>|<ProfileName>'. AssertionError: "Ref(Permission) 'sim2real-sigprof-72c46bd4bab6-Permission-36CB5F7A65F1' is not 'StatementId|ProfileName'".

Why: the Ref of a ProfilePermission is the handle a client uses to address the permission statement — it is the id DeleteProfilePermission/ListProfilePermissions correlate with (statementId) and the value nested stacks, exports and deploy scripts carry forward. A client that Refs the permission and splits it on '|' to recover the statement id and profile name gets a name that exists nowhere in Signer's state, so follow-on calls address a statement that does not exist. It also means the emulator's internal identity for the resource is not the resource type's primary identifier, so an import, a drift read or a second stack declaring the same StatementId+ProfileName cannot be recognized as the same resource.

Fix: the AWS::Signer::ProfilePermission resource handler in CloudFormation — its create must set the resource's physical resource id to the composite primary identifier '<StatementId>|<ProfileName>' (built from the resolved property values, with the ProfileName side taken from whatever the property resolved to, including a Fn::GetAtt on a sibling SigningProfile) instead of falling back to the generic generated-name path, and Ref resolution for the logical id must return that physical id. Delete/read for the resource must then key off the same composite id.

Note: the open issue 20261109T154607Z-cloudformation-signer-2-net-new-causes-signer-stack.md lists this same check under its Cause 1, but that cause is keyed on DescribeStacks returning Outputs rows with NO OutputValue at all (KeyError: 'OutputValue'); the rows now carry values and the check has advanced past that point to the PermissionRef VALUE assertion, which is why this failure is not covered by it. The remaining assertions of this check (the profile's arn/profileName/profileVersion/profileVersionArn round trip, tags, the permission-dropping update, and the profile left 'Canceled' after the stack delete) are not yet reached and may surface further causes once this one is closed.

Traces: cloudformation__signer.deploy-signer-signingprofile-and-profilepermission-round-trip-and-delete.

## Evidence
Behavioral suite replay against the emulator built from this checkout: service cloudformation__signer 1/2... (report line: cloudformation__signer 0/2 (0%), 2 failed; the other failure is OWNED by 20261109T154607Z-cloudformation-signer-2-net-new-causes-signer-stack.md and is skipped here).

[mismatch] cloudformation__signer.deploy-signer-signingprofile-and-profilepermission-round-trip-and-delete
  File check_cloudformation__signer_deploy_signer_signingprofile_and_profilepermission_round_trip_and_delete.py, line 202, in run
    assert outputs["PermissionRef"] == f"{_STATEMENT_ID}|{profile_name}", (
  AssertionError: Ref(Permission) 'sim2real-sigprof-72c46bd4bab6-Permission-36CB5F7A65F1' is not 'StatementId|ProfileName'

Template under test (from the check source):
  Resources.Profile = AWS::Signer::SigningProfile {ProfileName: <unique name>, PlatformId: 'AWSLambda-SHA384-ECDSA', SignatureValidityPeriod: {Type: 'DAYS', Value: 135}, Tags: [...]}
  Resources.Permission = AWS::Signer::ProfilePermission {ProfileName: {Fn::GetAtt: [Profile, ProfileName]}, Action: 'signer:StartSigningJob', Principal: {Ref: 'AWS::AccountId'}, StatementId: 'AllowStartSigningJob'}
  Outputs.PermissionRef = {Value: {Ref: 'Permission'}}

Expected: DescribeStacks(StackName=<StackId>) returns the PermissionRef Output with OutputValue == '<StatementId>|<ProfileName>' — fixed text is only the '|' separator; both sides are values from the request/state (the declared StatementId, and the ProfileName the Fn::GetAtt resolved to, i.e. the name Signer reports for the created profile).
Actual: OutputValue is CloudFormation's generated physical name '<stack-name>-Permission-<suffix>' (the recorded 'sim2real-sigprof-72c46bd4bab6-Permission-36CB5F7A65F1' is one run's value; the generated-name SHAPE, not that literal, is the divergence).

Model facts used: the CloudFormation Smithy model declares no AWS::Signer::* resource types (DescribeStacks/Output only), so the composite-primary-identifier rendering is recorded CloudFormation resource-type behavior.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this branch.
2. Replay the simparity-behavioral-aws-v1 suite and filter to service cloudformation__signer, check deploy-signer-signingprofile-and-profilepermission-round-trip-and-delete.
3. CreateStack with a template declaring AWS::Signer::SigningProfile (PlatformId AWSLambda-SHA384-ECDSA, SignatureValidityPeriod {Type: DAYS, Value: 135}) and AWS::Signer::ProfilePermission (ProfileName: {Fn::GetAtt: [Profile, ProfileName]}, Action: signer:StartSigningJob, Principal: {Ref: AWS::AccountId}, StatementId: AllowStartSigningJob), with Output PermissionRef = {Ref: Permission}.
4. Wait for CREATE_COMPLETE, then call DescribeStacks(StackName=<StackId>) and read the PermissionRef Output.
5. Observe a generated '<stack>-Permission-<suffix>' physical name instead of '<StatementId>|<ProfileName>' (i.e. 'AllowStartSigningJob|<profile name>').
6. Cross-check against Signer: signer.list_profile_permissions(profileName=<profile>) reports statementId 'AllowStartSigningJob', which is the StatementId half the Ref must carry.
