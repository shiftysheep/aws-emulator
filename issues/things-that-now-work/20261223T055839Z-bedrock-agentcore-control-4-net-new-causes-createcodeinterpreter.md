Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected bedrock-agentcore-control.create-gateway-rule-four-fallback-errors-rejected bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected bedrock-agentcore-control.create-memory-summary-namespace-without-session-rejected bedrock-agentcore-control.update-memory-add-summary-strategy-without-session-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected|run#23|AssertionError|raise AssertionError("two access points with no mount target were accepted")
Issue-Key: bedrock-agentcore-control.create-gateway-rule-four-fallback-errors-rejected|_refused#30|AssertionError|raise AssertionError(f"call was accepted where a refusal was expected: {answer!r}")
Issue-Key: bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected|run#5|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agentcore-control.create-memory-summary-namespace-without-session-rejected|run#17|AssertionError|assert (code, message) == expected, (
Issue-Key: bedrock-agentcore-control.update-memory-add-summary-strategy-without-session-rejected|run#11|AssertionError|assert (code, message) == expected, (
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 57c5ecca6b558798f61704856355d336835049aa

# bedrock-agentcore-control: 4 net-new causes — CreateCodeInterpreter skips the S3 Files mount-target prerequisite, CreateGatewayRule accepts model/fallback on a non-inference target, and the memory strategy ValidationException messages are emulator-authored

> _Note: this issue was identified against the code base at commit `57c5ecca6b558798f61704856355d336835049aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCodeInterpreter, CreateGatewayRule, CreateMemory, UpdateMemory

## Description
Four independent root causes in the bedrock-agentcore-control control plane, found by replaying the behavioral suite. Two are missing refusals (the emulator creates a resource AWS refuses); two are refusal-message divergences on the memory strategy validators. All four are net-new: no open issue carries any of these replay keys (the nearest open neighbours — 20261217T035604Z-bedrock-agentcore-control-10-net-new-causes-clienttoken.md, 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md, 20261216T200854Z-...-kms-creatememory-accepts.md — cover clientToken/idempotency, KMS key validation and KMS-grant behaviour, none of them these rules).

Cause 1 of 4: CreateCodeInterpreter does not enforce the S3 Files mount-target prerequisite.
AWS: filesystemConfigurations may carry an s3FilesConfiguration naming an S3 Files access point (Smithy: CreateCodeInterpreter.filesystemConfigurations -> ToolsFileSystemConfigurations @length max 10; member union ToolsFileSystemConfiguration with s3FilesConfiguration -> S3FilesConfiguration{accessPointArn, mountPath, fileSystemArn all required}; modeled error ValidationException, httpError 400). Beyond the per-request count rule (at most 2 S3 Files access point configurations, which the emulator already enforces correctly), AWS additionally requires the named file system to have at least one mount target, and refuses a request whose file system has none with ValidationException and the message "No mount targets found for the S3 Files file system associated with the access point". That whole sentence is fixed text — it carries no value from the request.
Emulator: the same request with two S3 Files access points on a file system that has no mount target is ACCEPTED; the replay reports "two access points with no mount target were accepted", i.e. CreateCodeInterpreter returned 202 and a code interpreter resource was created.
Why: a client that provisions a sandbox mount against a not-yet-mountable S3 Files file system is told the configuration is good. Against AWS the call is refused at create time and the client fixes the file system first; against the emulator the interpreter is created and the defect surfaces only when a session tries to mount, or never, so mount misconfiguration is never caught and the emulator's resource inventory diverges from AWS's.
Fix: the CreateCodeInterpreter handler's filesystemConfigurations validation — after the access-point count rule, resolve each s3FilesConfiguration's fileSystemArn in the s3files state and refuse with ValidationException when it has no mount target.

Cause 2 of 4: CreateGatewayRule accepts routeToTarget model/fallback pointed at a non-inference target.
AWS: Smithy StaticRoute.model documents "The model ID to send to the target. Supported only for inference targets." and StaticRoute.fallback documents "The fallback configuration for this route. Supported only for inference targets."; CreateGatewayRule models ValidationException (httpError 400). When the named target's protocol type is not an inference target, the request is refused with ValidationException and the message "routeToTarget model and fallback are only supported for inference targets, but target '<targetName>' has protocol type '<protocolType>'". Fixed text: "routeToTarget model and fallback are only supported for inference targets, but target '" / "' has protocol type '" / "'"; variable parts: the target name from actions[].routeToTarget.staticRoute.targetName and the protocol type of that target in the emulator's state (in the replayed check, an HTTP passthrough target, so 'HTTP').
Emulator: the request is accepted with HTTP 202, a ruleId, status 'CREATING' and the fallback echoed back verbatim, and the rule is created. Note the neighbouring length rule works: the four-entry fallback.triggerOn.errors request is correctly refused with the modeled constraint message, so only the inference-target rule is missing.
Why: a client building a weighted/fallback inference route against an HTTP target gets a rule that AWS would never have stored. The rule then appears in ListGatewayRules (the check observes the gateway should list only priority [10]) and routing behaviour silently diverges, instead of the client being told at create time that fallback is inference-only.
Fix: CreateGatewayRule's action validation — resolve each staticRoute.targetName in gateway-target state and refuse with ValidationException when model or fallback is present and the resolved target is not an inference target.

Cause 3 of 4: CreateMemory's custom-strategy-without-execution-role refusal uses an emulator-authored message.
AWS: CreateMemory (Smithy: memoryExecutionRoleArn -> Arn, optional; memoryStrategies -> MemoryStrategyInputList; modeled error ValidationException, httpError 400). A request whose strategies include a custom/overriding strategy configuration but no memoryExecutionRoleArn is refused with ValidationException and the message "Validation failed during CreateMemory: Please provide memoryExecutionRoleArn as memory contains one or more Custom strategies" — entirely fixed text for this error class, with only the operation name in the "Validation failed during <Operation>:" prefix varying.
Emulator: same code ValidationException, but the message is "Validation failed during CreateMemory: memoryExecutionRoleArn is required for strategies with a custom extraction, consolidation or reflection configuration" — the emulator keeps AWS's prefix and substitutes its own sentence for the rule.
Why: clients and test suites that match on this message (or surface it to operators) see text AWS never emits, so message-based handling and golden-output comparisons break even though the status and code are right.
Fix: the CreateMemory handler's strategy validation — emit AWS's sentence for this rule.

Cause 4 of 4: the SUMMARIZATION namespace {sessionId} refusal uses an emulator-authored message on both CreateMemory and UpdateMemory.
AWS: a summaryMemoryStrategy's namespaceTemplates must contain the {sessionId} placeholder. A request whose summary strategy's template lacks it is refused with ValidationException (Smithy: CreateMemory/UpdateMemory both model ValidationException, httpError 400) and the message "Validation failed during <Operation>: Memory strategy <strategyName> is of Summarization type requiring {sessionId} as a mandatory part of namespace". Fixed text: "Validation failed during " / ": Memory strategy " / " is of Summarization type requiring {sessionId} as a mandatory part of namespace"; variable parts: the operation name (CreateMemory or UpdateMemory) and the offending strategy's name from the request (summaryMemoryStrategy.name).
Emulator: ValidationException with "Validation failed during CreateMemory: namespace templates for SUMMARIZATION strategies must include {sessionId}" and, for the add-strategy path, "Validation failed during UpdateMemory: namespace templates for SUMMARIZATION strategies must include {sessionId}". The emulator's sentence is generic and, critically, never names the strategy AWS's message identifies.
Why: the request may carry several strategies; AWS's message names which one is wrong, the emulator's does not, so a client cannot tell from the refusal which strategy to fix, and any message matching fails.
Fix: the shared memory-strategy validator behind the CreateMemory and UpdateMemory handlers — render AWS's per-strategy sentence with the strategy name from the request and the calling operation's name.

## Evidence
Cause 1 — check bedrock-agentcore-control.code-interpreter-third-s3-files-access-point-rejected:
  expected: ('ValidationException', 'No mount targets found for the S3 Files file system associated with the access point')
  actual:   call accepted — AssertionError: "two access points with no mount target were accepted" (CreateCodeInterpreter returned a codeInterpreterId and the check had to register a cleanup to delete it). The three-access-point count refusal in the same check matched AWS exactly, so only this rule is absent.

Cause 2 — check bedrock-agentcore-control.create-gateway-rule-four-fallback-errors-rejected:
  expected: ('ValidationException', "routeToTarget model and fallback are only supported for inference targets, but target 'routedest' has protocol type 'HTTP'")
  actual:   HTTP 202 with {'ruleId': '<uuid>', 'gatewayArn': 'arn:aws:bedrock-agentcore:<region>:<account>:gateway/<gateway-id>', 'priority': 30, 'actions': [{'routeToTarget': {'staticRoute': {'targetName': 'routedest', 'model': 'amazon.nova-micro-v1:0', 'fallback': {'triggerOn': {'errors': ['CONNECTION_ERROR','FIRST_BYTE_TIMEOUT','UNROUTABLE']}, 'targetFallback': [{'targetName': 'routedest', 'model': 'amazon.nova-lite-v1:0'}]}}}}], 'status': 'CREATING'} — AssertionError: "call was accepted where a refusal was expected". (The ruleId, gatewayArn and timestamp above are per-run values, not requirements.)

Cause 3 — check bedrock-agentcore-control.create-memory-override-strategy-without-execution-role-rejected:
  expected: ('ValidationException', 'Validation failed during CreateMemory: Please provide memoryExecutionRoleArn as memory contains one or more Custom strategies')
  actual:   ('ValidationException', 'Validation failed during CreateMemory: memoryExecutionRoleArn is required for strategies with a custom extraction, consolidation or reflection configuration')

Cause 4 — checks bedrock-agentcore-control.create-memory-summary-namespace-without-session-rejected and bedrock-agentcore-control.update-memory-add-summary-strategy-without-session-rejected:
  expected (create, strategy named 'sessionDigest'): ('ValidationException', 'Validation failed during CreateMemory: Memory strategy sessionDigest is of Summarization type requiring {sessionId} as a mandatory part of namespace')
  actual:   ('ValidationException', 'Validation failed during CreateMemory: namespace templates for SUMMARIZATION strategies must include {sessionId}')
  expected (update, strategy named 'runningRecap'): ('ValidationException', 'Validation failed during UpdateMemory: Memory strategy runningRecap is of Summarization type requiring {sessionId} as a mandatory part of namespace')
  actual:   ('ValidationException', 'Validation failed during UpdateMemory: namespace templates for SUMMARIZATION strategies must include {sessionId}')
  (The strategy names above are the values each check happens to send; the requirement is that the message carries the request's strategy name.)

## Steps to Reproduce
Cause 1: create a versioned S3 bucket, an S3 Files file system over it with NO mount target, and three access points on that file system; create an execution role trusting bedrock-agentcore.amazonaws.com and a network configuration. Call CreateCodeInterpreter with filesystemConfigurations listing two of those access points (each {s3FilesConfiguration:{accessPointArn, fileSystemArn, mountPath:'/mnt/shareN'}}). AWS refuses with ValidationException 'No mount targets found for the S3 Files file system associated with the access point'; the emulator returns 202 and creates the interpreter.

Cause 2: create a gateway (authorizerType AWS_IAM) and a gateway target whose targetConfiguration is {http:{passthrough:{endpoint:<any HTTP endpoint>, protocolType:'CUSTOM'}}}; wait for both READY. Call CreateGatewayRule with priority 30 and actions=[{routeToTarget:{staticRoute:{targetName:<that target>, model:'amazon.nova-micro-v1:0', fallback:{triggerOn:{errors:['CONNECTION_ERROR','FIRST_BYTE_TIMEOUT','UNROUTABLE']}, targetFallback:[{targetName:<that target>, model:'amazon.nova-lite-v1:0'}]}}}}]. AWS refuses with the inference-target ValidationException; the emulator returns 202 and ListGatewayRules then shows the rule.

Cause 3: call CreateMemory with eventExpiryDuration=7, no memoryExecutionRoleArn, and memoryStrategies=[{customMemoryStrategy:{name:'PreferenceOverride', namespaceTemplates:['/prefs/{actorId}/'], configuration:{userPreferenceOverride:{extraction:{appendToPrompt:'...', modelId:'amazon.nova-lite-v1:0'}}}}}]. Compare the ValidationException message to AWS's.

Cause 4: (a) call CreateMemory with eventExpiryDuration=7 and memoryStrategies=[{summaryMemoryStrategy:{name:'sessionDigest', namespaceTemplates:['/digest/{actorId}/']}}] — no {sessionId}. (b) create a strategy-free memory, wait for ACTIVE, then call UpdateMemory with memoryStrategies={addMemoryStrategies:[{summaryMemoryStrategy:{name:'runningRecap', namespaceTemplates:['/recaps/{actorId}/']}}]}. Both are refused with ValidationException; compare each message to AWS's per-strategy sentence.
