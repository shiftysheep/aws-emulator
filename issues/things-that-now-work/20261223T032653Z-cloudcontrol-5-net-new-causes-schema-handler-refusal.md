Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected cloudcontrol.list-resources-through-role-without-describe-log-groups-refused cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected|run#6|AssertionError|assert got == ("ValidationException",
Issue-Key: cloudcontrol.list-resources-through-role-without-describe-log-groups-refused|run#13|AssertionError|assert parts, f"the refusal message {message!r} does not relay the Logs denial"
Issue-Key: cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies|run#17|AssertionError|assert got == ("InvalidRequestException", expected), (
Issue-Key: cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues|_wait_for#21|Timeout|time.sleep(pause_s)
Issue-Key: cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running|_until#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453

# cloudcontrol: 5 net-new causes — schema/handler refusal messages are hand-written instead of relayed, the assumed-role session name is a literal, and cancelling a held Stack request never progresses

> _Note: this issue was identified against the code base at commit `9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource / UpdateResource / ListResources / CancelResourceRequest

## Description
Five net-new root causes found replaying the behavioral suite against the Cloud Control API emulator. All five are in the cloudcontrol service. Causes 1-3 are refusal messages the emulator invents instead of producing AWS's text; causes 4-5 are request-lifecycle stalls around an in-flight AWS::CloudFormation::Stack request that is held by a WaitCondition.

Related open issues (neither covers these checks; the suite did not mark any of these failures OWNED or ALREADY FILED): 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are.md (DesiredState/PatchDocument schema validation at the top level) and 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md (AWS::Logs::LogGroup handler).

Cause 1 of 5: CreateResource's model-validation refusal for a Tags item missing the nested required key Value carries a hand-written message instead of the schema-validation text.
  AWS: Cloud Control validates DesiredState against the resource type's JSON schema before any handler runs and refuses with ValidationException (HTTP 400) whose message is 'Model validation failed (<json-pointer>: required key [<key>] not found)'. The fixed text is 'Model validation failed (' ... ': required key [' ... '] not found)'; the variable parts are the JSON pointer of the failing instance, taken from the request's DesiredState (for a Tags list item 0 this is #/Tags/0), and the name of the required key the type's schema declares (Value). Smithy: CreateResource.DesiredState targets Properties, required, @length 1..262144; ValidationException is not in CreateResource's modeled error list, so the code/status are recorded behavior only (ValidationException, 400) — and the emulator already uses them.
  Emulator: ValidationException with the message "'Value' in tag must be a non-null string." — a per-property hand-written sentence that names no JSON pointer and no required key, and does not say model validation failed.
  Why: a client or tool that parses the refusal to find WHICH element of a submitted model failed (the #/Tags/0 pointer) gets nothing to locate it, and anything matching on AWS's schema-validation wording sees an unknown message; the hand-written form also cannot generalise to other nested required keys.
  Fix: the cloudcontrol CreateResource DesiredState validation component — generate the refusal from the resource type's JSON schema (pointer + required key) rather than from per-property ad-hoc checks.
  Traces: cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected.

Cause 2 of 5: the role session Cloud Control assumes for a RoleArn-scoped call is named by a literal, not by a per-request session name.
  AWS: recorded behavior only. ListResources with RoleArn assumes that role and relays the downstream denial as InvalidRequestException (HTTP 400) with the message 'AWS::Logs::LogGroup Handler returned status FAILED: User: arn:aws:sts::<account>:assumed-role/<role-name>/<session> is not authorized to perform: logs:DescribeLogGroups on resource: arn:aws:logs:<region>:<account>:log-group::log-stream: because no identity-based policy allows the logs:DescribeLogGroups action (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)'. Everything outside the angle brackets is fixed text; <account>, <role-name> and <region> come from the request and caller, <id>/<n>/<token> are per-call values, and <session> is the session name Cloud Control assumes the role under — the recording shows a UUID-shaped session name, i.e. one minted per request, not a constant. Smithy: ListResources.RoleArn @pattern ^arn:.+:iam::[0-9]{12}:role/.+$; InvalidRequestException is modeled, httpError 400.
  Emulator: the identical message except that the session segment is the literal string 'AWSCloudControlAPI' (recorded: 'arn:aws:sts::<account>:assumed-role/<role>/AWSCloudControlAPI'), so the denial does not read as a relayed STS-assumed-role identity.
  Why: a caller that asserts on, logs or correlates the assumed-role identity in a denial (session name per request) cannot distinguish one Cloud Control request's session from another's, and anything validating the session-name shape rejects the message.
  Fix: the cloudcontrol role-assumption component used by the RoleArn code path — mint a per-request session name for the assumed role and let the relayed denial carry it.
  Traces: cloudcontrol.list-resources-through-role-without-describe-log-groups-refused.

Cause 3 of 5: UpdateResource given a log group's Arn as Identifier is refused with an invented 'Invalid resourceArn' text instead of the CloudWatch Logs constraint violation.
  AWS: recorded behavior only for the message; InvalidRequestException is modeled on UpdateResource with httpError 400. Naming AWS::Logs::LogGroup by its Arn (which contains ':' and a trailing '*') makes the handler pass that string to CloudWatch Logs, which refuses it on the logGroupIdentifiers member pattern, and Cloud Control relays it verbatim: 'AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at \'logGroupIdentifiers\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\w#+=/:,.@-]*] (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)'. Fixed text: the type name, 'Handler returned status FAILED:', the whole validation-error sentence including the member name logGroupIdentifiers and the three constraint clauses, 'Service: CloudWatchLogs, Status Code: 400', and 'HandlerErrorCode: InvalidRequest'. Variable: <id>, <n>, <token> (per call).
  Emulator: same code (InvalidRequestException) but the message 'AWS::Logs::LogGroup Handler returned status FAILED: Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)' — the downstream constraint violation is replaced by a two-word invented phrase naming a member ('resourceArn') CloudWatch Logs does not report here.
  Why: a client diagnosing why an identifier was rejected learns neither the member nor the constraint that failed, and tooling matching AWS's '1 validation error detected: Value at ... failed to satisfy constraint' shape sees an unknown message.
  Fix: the AWS::Logs::LogGroup update handler in cloudcontrol — pass the given identifier into the Logs call and relay its constraint-violation message rather than short-circuiting with a custom string.
  Traces: cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies.

Cause 4 of 5: cancelling an in-flight UpdateResource on AWS::CloudFormation::Stack whose update is held by a WaitCondition never reaches the states AWS reports, and the check exhausts its replay budget.
  AWS: an UpdateResource on AWS::CloudFormation::Stack whose new template adds an AWS::CloudFormation::WaitCondition with a CreationPolicy ResourceSignal returns a ProgressEvent with Operation 'UPDATE' and OperationStatus PENDING/IN_PROGRESS; while the stack update waits for SignalResource the Hold resource reads CREATE_IN_PROGRESS and GetResourceRequestStatus reads IN_PROGRESS; CancelResourceRequest on that token answers CANCEL_IN_PROGRESS or CANCEL_COMPLETE, the request settles CANCEL_COMPLETE as an UPDATE naming the stack ARN, ListResourceRequests lists it under Operations=[UPDATE]/OperationStatuses=[CANCEL_COMPLETE], and it stays CANCEL_COMPLETE after the signalled stack update reaches UPDATE_COMPLETE. Smithy: CancelResourceRequest takes RequestToken (required, @length 1..128, @pattern ^[-A-Za-z0-9+/=]+$) and models only RequestTokenNotFoundException (404) and ConcurrentModificationException (500) — a cancel of a live request is expected to succeed.
  Emulator: the replay makes no progress and the check is cut off ('Check timed out after 60.0s') — none of the awaited observations (the Hold resource reading CREATE_IN_PROGRESS, the request reading IN_PROGRESS while held, the cancelled request settling CANCEL_COMPLETE) is reached inside the budget. Hypothesis: a WaitCondition with a ResourceSignal CreationPolicy is not held pending SignalResource (or a Cloud Control request over a Stack never surfaces an IN_PROGRESS/CANCEL_COMPLETE phase), so the sequence polls a state the emulator never enters.
  Why: a client that drives long-running Cloud Control requests — polling GetResourceRequestStatus and cancelling one that is still running — gets no observable in-flight or cancelled phase at all, so cancellation is untestable and never terminal.
  Fix: the cloudcontrol resource-request lifecycle/state for AWS::CloudFormation::Stack together with the CloudFormation wait-condition hold it depends on.
  Traces: cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues.

Cause 5 of 5: cancelling an in-flight CreateResource of AWS::CloudFormation::Stack held by a WaitCondition likewise never progresses.
  AWS: a CreateResource of AWS::CloudFormation::Stack whose template holds on a WaitCondition stays IN_PROGRESS; CancelResourceRequest on its token drives the request to CANCEL_COMPLETE while the stack create CloudFormation already started keeps running to its own terminal status (cancelling stops Cloud Control's handler calls only). Smithy: as in cause 4, CancelResourceRequest models no refusal for a live request.
  Emulator: the replay again makes no progress and is cut off ('Check timed out after 60.0s'); the request never shows the running-then-CANCEL_COMPLETE progression, and the downstream stack create is never observed continuing independently. Hypothesis: shares the held-request mechanism of cause 4, but it must be confirmed on the CREATE path and on the independence of the downstream stack create.
  Why: a client cannot abandon a long-running create through Cloud Control, and cannot rely on the documented guarantee that the already-started downstream work continues.
  Fix: the cloudcontrol resource-request lifecycle/state for the CREATE path on AWS::CloudFormation::Stack.
  Traces: cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running.

## Evidence
Suite: 232/277 passed; the five failures below are the cloudcontrol failures the report marked neither ALREADY FILED nor OWNED.

Cause 1 — cloudcontrol.desired-state-tag-item-missing-nested-required-key-rejected [mismatch]
  Request: CreateResource TypeName=AWS::Logs::LogGroup DesiredState={"LogGroupName":"<name>","Tags":[{"Key":"sim2real"}]}
  Expected: ('ValidationException', 'Model validation failed (#/Tags/0: required key [Value] not found)')
  Actual:   ('ValidationException', "'Value' in tag must be a non-null string.")

Cause 2 — cloudcontrol.list-resources-through-role-without-describe-log-groups-refused [mismatch]
  Request: ListResources TypeName=AWS::Logs::LogGroup RoleArn=<role allowed only logs:ListTagsForResource>
  Expected message shape: '... User: arn:aws:sts::<account>:assumed-role/<role>/<uuid-session> is not authorized to perform: logs:DescribeLogGroups ...'
  Actual: 'AWS::Logs::LogGroup Handler returned status FAILED: User: arn:aws:sts::000000000000:assumed-role/sim2real-cclist-a7d2b3afb0d4/AWSCloudControlAPI is not authorized to perform: logs:DescribeLogGroups on resource: arn:aws:logs:us-west-2:000000000000:log-group::log-stream: because no identity-based policy allows the logs:DescribeLogGroups action (Service: CloudWatchLogs, Status Code: 400, Request ID: df1ef7d0-dc2f-49da-b42a-b38a13171161) (SDK Attempt Count: 1) (HandlerErrorCode: InvalidRequest, RequestToken: 703589dd-e32e-49f3-86ce-4224cddf00f6)' — assertion: 'the refusal message ... does not relay the Logs denial' (the session segment is the literal AWSCloudControlAPI, not a per-request session name).

Cause 3 — cloudcontrol.update-resource-by-log-group-arn-refused-while-progress-event-identifier-applies [mismatch]
  Request: UpdateResource TypeName=AWS::Logs::LogGroup Identifier=arn:aws:logs:<region>:<account>:log-group:<name>:* PatchDocument=[{"op":"replace","path":"/RetentionInDays","value":14}]
  Expected: ('InvalidRequestException', "AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at 'logGroupIdentifiers' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\w#+=/:,.@-]*] (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)")
  Actual:   ('InvalidRequestException', 'AWS::Logs::LogGroup Handler returned status FAILED: Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)')

Cause 4 — cloudcontrol.cancel-held-update-request-reaches-cancel-complete-while-stack-update-continues [mismatch]
  Actual: 'Check timed out after 60.0s'. The sequence is: CreateResource(AWS::CloudFormation::Stack) -> SUCCESS; UpdateResource replacing /TemplateBody with a template adding a WaitCondition (ResourceSignal Count=1) -> expects Operation=UPDATE and OperationStatus in {PENDING,IN_PROGRESS}; DescribeStackResource('Hold') -> expects CREATE_IN_PROGRESS; GetResourceRequestStatus -> expects IN_PROGRESS; CancelResourceRequest -> expects CANCEL_IN_PROGRESS/CANCEL_COMPLETE then CANCEL_COMPLETE, listed by ListResourceRequests, and still CANCEL_COMPLETE after SignalResource lets the stack reach UPDATE_COMPLETE. No awaited state was reached before the cut-off.

Cause 5 — cloudcontrol.cancel-resource-request-leaves-the-downstream-stack-create-running [mismatch]
  Actual: 'Check timed out after 60.0s'. CreateResource(AWS::CloudFormation::Stack) with a WaitCondition hold -> CancelResourceRequest -> expects the request CANCEL_COMPLETE while the stack create keeps running to its own terminal status. No awaited state was reached before the cut-off.

## Steps to Reproduce
Boot the emulator and run, against the cloudcontrol endpoint:
1. Cause 1: CreateResource(TypeName='AWS::Logs::LogGroup', DesiredState='{"LogGroupName":"g1","Tags":[{"Key":"k"}]}') and read Error.Code/Error.Message — expect ValidationException with 'Model validation failed (#/Tags/0: required key [Value] not found)'.
2. Cause 2: create an IAM role trusted by cloudformation.amazonaws.com allowing only logs:ListTagsForResource, then ListResources(TypeName='AWS::Logs::LogGroup', RoleArn=<that role>) and inspect the assumed-role identity in the refusal message — expect a per-request session name, not the literal AWSCloudControlAPI.
3. Cause 3: CreateResource a log group, read its Arn via GetResource, then UpdateResource(TypeName='AWS::Logs::LogGroup', Identifier=<that Arn>, PatchDocument='[{"op":"replace","path":"/RetentionInDays","value":14}]') — expect the relayed CloudWatch Logs "1 validation error detected: Value at 'logGroupIdentifiers' ..." message.
4. Cause 4: CreateResource an AWS::CloudFormation::Stack with a WaitConditionHandle, then UpdateResource replacing /TemplateBody with a template that adds an AWS::CloudFormation::WaitCondition (CreationPolicy ResourceSignal Count=1, Timeout PT15M); poll DescribeStackResource(LogicalResourceId='Hold') for CREATE_IN_PROGRESS and GetResourceRequestStatus for IN_PROGRESS, then CancelResourceRequest(RequestToken=<update token>) and poll for CANCEL_COMPLETE.
5. Cause 5: CreateResource an AWS::CloudFormation::Stack whose template holds on a WaitCondition, CancelResourceRequest its token, poll GetResourceRequestStatus for CANCEL_COMPLETE and DescribeStacks for the create still running.

Or replay the five checks named in trace_ids with the behavioral suite.
