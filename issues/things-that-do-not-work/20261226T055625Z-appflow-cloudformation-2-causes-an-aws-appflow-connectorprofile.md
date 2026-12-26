Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__cloudformation.deploy-appflow-connector-profile-connector-type-change-replacement-rejected appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete
Issue-Key: appflow__cloudformation.deploy-appflow-connector-profile-connector-type-change-replacement-rejected|_profile_change#17|AssertionError|assert cs["Status"] == "CREATE_COMPLETE", f"change set {name} ended {cs['Status']!r}"
Issue-Key: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete|run#44|AssertionError|assert got == want, f"UnregisterConnector of the deleted label: {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.cloudformation#CloudFormation
Issue-Commit: f65a67f13b1c8dd85b057303aae715c3fb22d403

# appflow__cloudformation: 2 causes — an AWS::AppFlow::ConnectorProfile credentials-only UPDATE change set ends FAILED, and UnregisterConnector's not-found message uses the wrong AWS wording

> _Note: this issue was identified against the code base at commit `f65a67f13b1c8dd85b057303aae715c3fb22d403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Two independent defects surface on the AppFlow surface when it is driven through CloudFormation. They are bundled because both are listed under the suite's `### appflow__cloudformation` heading. A fixer must close BOTH before submitting.

Cause 1 of 2: CreateChangeSet of type UPDATE over a stack whose only change is an AWS::AppFlow::ConnectorProfile credentials change ends Status 'FAILED' instead of CREATE_COMPLETE.
AWS: The stack holds an AWS::AppFlow::CustomConnector-style registration plus an AWS::AppFlow::ConnectorProfile; only the profile's ConnectorProfileConfig.ConnectorProfileCredentials.CustomConnector.Basic Username/Password differ between the two templates. Per the AWS::AppFlow::ConnectorProfile resource reference, ConnectorProfileConfig (credentials included) is an update-in-place property, while ConnectorProfileName/ConnectorType/ConnectorLabel are create-only; the service-side call for an in-place credentials change is UpdateConnectorProfile. Smithy (appflow): UpdateConnectorProfile POST /update-connector-profile takes connectorProfileName (@required, @length 0..256, @pattern ^[\w/!@#+=.-]+$), connectionMode (@required) and connectorProfileConfig (@required), and models ConflictException(409), ConnectorAuthenticationException(401), InternalServerException(500), ResourceNotFoundException(404), ValidationException(400). Smithy (cloudformation): DescribeChangeSet.Status is the ChangeSetStatus enum CREATE_PENDING | CREATE_IN_PROGRESS | CREATE_COMPLETE | DELETE_PENDING | DELETE_IN_PROGRESS | DELETE_COMPLETE | DELETE_FAILED | FAILED; each Changes[].ResourceChange carries Action (ChangeAction), Replacement (Replacement enum) and Details[].Target as a ResourceTargetDefinition with Attribute, Name and RequiresRecreation (Never | Conditionally | Always). So AWS must reach Status CREATE_COMPLETE with exactly one ResourceChange whose LogicalResourceId is the profile, Action 'Modify' and Replacement 'False'.
Emulator: DescribeChangeSet settles at Status 'FAILED'. The check asserts on Status before reading StatusReason, so the recording shows only the terminal status, not the reason — recorded behavior only for the reason text. The stack itself reaches CREATE_COMPLETE and AppFlow's DescribeConnectorProfiles reads the profile back correctly (connectorProfileArn, connectorType, connectorLabel all match), so the failure is isolated to change-set creation over the already-provisioned profile, not to provisioning it.
Why: a client cannot plan any change to a deployed connector profile. Because the change set never reaches CREATE_COMPLETE, ExecuteChangeSet can never run, so neither the in-place credentials rotation nor the create-only ConnectorType replacement path is reachable; `aws cloudformation deploy`, CDK and any change-set-gated pipeline over an AppFlow connector profile stops here. It also hides the downstream contract the same check grades — that a ConnectorType change plans Action 'Modify' with Replacement 'True' and one Details entry ('ConnectorType', RequiresRecreation 'Always'), and that executing it fails on the profile alone, leaves UPDATE_ROLLBACK_COMPLETE and keeps the original profile (same connectorProfileArn, connectorType, connectorLabel and createdAt). None of that is verified while change-set creation fails.
Fix: the AWS::AppFlow::ConnectorProfile resource provider's update/change-set path — its property-diff and create-only classification for ConnectorProfileConfig/ConnectorProfileCredentials, and whatever validation runs during CreateChangeSet and marks the change set FAILED. The change set must be produced from the diff rather than refused.
Failing check ids for this cause: appflow__cloudformation.deploy-appflow-connector-profile-connector-type-change-replacement-rejected.

Cause 2 of 2: UnregisterConnector's ResourceNotFoundException message is the emulator's own generic sentence instead of AWS's wording for that operation.
AWS: Smithy: UnregisterConnector POST /unregister-connector takes connectorLabel (@required, @length 0..256, @pattern ^[a-zA-Z0-9][\w!@#.-]+$) and forceDelete (boolean, default false), and models ConflictException (httpError 409), InternalServerException (500) and ResourceNotFoundException (httpError 404, a client error whose single member is message). Recorded behavior for the text: AWS answers 404 / ResourceNotFoundException with the message 'Connector with Label ' + <connectorLabel> + ' does not exist'. Fixed text: the leading 'Connector with Label ' (capital L on 'Label') and the trailing ' does not exist', with NO terminating period. Variable part: the connectorLabel, taken verbatim from the request.
Emulator: the status and code are right (404, ResourceNotFoundException) but the message is 'Connector with label ' + <connectorLabel> + ' not found.' — lower-case 'label', 'not found.' in place of 'does not exist', and a trailing period AWS does not send.
Why: the status and error code match, so the divergence is silent; any client, test or log rule that matches AWS's sentence for this operation treats an absent connector as an unclassified failure. AWS words this message differently per operation (UpdateConnectorRegistration answers the label-free 'The desired resource does not exist.'), and the emulator collapses them onto one string, so a caller cannot tell the two apart.
Fix: the appflow UnregisterConnector handler's connector-lookup-miss branch, or the shared connector not-found message formatter it calls — each operation must carry its own AWS message template rather than one generic 'Connector with label {} not found.' string.
Failing check ids for this cause: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete.
Related open issue: '20261225T155126Z-appflow-connector-not-found-404s-share-one-emulator' describes this same message defect from the wire corpus and carries the wire replay key appflow|UnregisterConnector|4xx->4xx|$.message; it does not carry this behavioral check's replay key, so this check is still outstanding against it. A fixer closing that issue should re-replay the behavioral check named here as well.

## Evidence
Cause 1 — check appflow__cloudformation.deploy-appflow-connector-profile-connector-type-change-replacement-rejected, verdict [mismatch]:
  AssertionError: change set sim2real-credentials ended 'FAILED'
  raised at check line 235: assert cs["Status"] == "CREATE_COMPLETE", f"change set {name} ended {cs['Status']!r}"
  Expected: DescribeChangeSet Status 'CREATE_COMPLETE' and Changes == one ResourceChange with LogicalResourceId 'Profile', Action 'Modify', Replacement 'False'.
  Actual: Status 'FAILED' (StatusReason not captured by the check).
  Preconditions that DID hold in the same run: CreateStack reached CREATE_COMPLETE; the stack output ProfileArn resolved; DescribeConnectorProfiles returned [(ProfileArn, 'CustomConnector', <connectorLabel>)].
  Still unverified because of this failure: the ConnectorType change set plan (Action 'Modify', Replacement 'True', Details [('ConnectorType', 'Always')]), the executed replacement ending UPDATE_ROLLBACK_COMPLETE with exactly [('Profile', 'UPDATE_FAILED')], and the profile surviving the rollback unchanged.

Cause 2 — check appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete, verdict [mismatch]:
  AssertionError: UnregisterConnector of the deleted label: ('ResourceNotFoundException', 'Connector with label <label> not found.'), expected ('ResourceNotFoundException', 'Connector with Label <label> does not exist')
  raised at check line 382: assert got == want, f"UnregisterConnector of the deleted label: {got!r}, expected {want!r}"
  Expected: HTTP 404, code ResourceNotFoundException, message 'Connector with Label <connectorLabel> does not exist' (fixed text 'Connector with Label ' + ' does not exist', no trailing period; variable part = the connectorLabel from the request).
  Actual: HTTP 404, code ResourceNotFoundException, message 'Connector with label <connectorLabel> not found.'

## Steps to Reproduce
Cause 1:
1. Boot the emulator and create a stack containing an AppFlow custom-connector registration (ConnectorProvisioningType LAMBDA pointing at a stack Lambda) and an AWS::AppFlow::ConnectorProfile with ConnectorType 'CustomConnector', ConnectionMode 'Public' and ConnectorProfileConfig.ConnectorProfileCredentials.CustomConnector.Basic {Username, Password}. Wait for CREATE_COMPLETE and confirm appflow DescribeConnectorProfiles returns the profile.
2. Call CreateChangeSet(StackName=<stack id>, ChangeSetName=<name>, ChangeSetType='UPDATE', TemplateBody=<same template with only the Basic Username/Password changed>, Capabilities=['CAPABILITY_IAM']).
3. Poll DescribeChangeSet until Status is CREATE_COMPLETE or FAILED. The emulator settles at FAILED; AWS reaches CREATE_COMPLETE with one ResourceChange (LogicalResourceId of the profile, Action 'Modify', Replacement 'False').
4. Re-replay check appflow__cloudformation.deploy-appflow-connector-profile-connector-type-change-replacement-rejected to confirm the fix; it also grades the create-only ConnectorType replacement plan and its rollback, which only become reachable once the change set is created.

Cause 2:
1. Register a custom connector with a connectorLabel, then unregister/delete it so the label no longer exists.
2. POST /unregister-connector with that connectorLabel.
3. The emulator answers 404 ResourceNotFoundException with message 'Connector with label <label> not found.'; AWS answers 404 ResourceNotFoundException with 'Connector with Label <label> does not exist' (capital 'Label', no trailing period).
4. Re-replay check appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete.
