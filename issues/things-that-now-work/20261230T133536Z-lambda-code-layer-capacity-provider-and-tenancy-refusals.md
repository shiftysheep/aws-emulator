Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-create-function-absent-capacity-provider
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-create-function-absent-capacity-provider lambda-create-function-absent-capacity-provider-memory-and-runtimes lambda-create-function-absent-capacity-provider-memory-sizes-and-runtimes lambda-create-function-missing-members-and-absent-network-refusals lambda-function-layers-attach-replace-clear-and-refusals lambda-function-layers-two-versions-and-foreign-account-refused lambda-updates-failing-two-checks-at-once lambda-function-code-from-missing-or-incomplete-s3-locations-refused esm-sqs-to-tenant-isolated-function
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|CreateFunction|4xx->4xx|status
Issue-Key: lambda|CreateFunction|4xx->4xx|$.Type
Issue-Key: lambda|CreateFunction|4xx->4xx|$.Message
Issue-Key: lambda|CreateEventSourceMapping|4xx->4xx|$.message
Issue-Key: lambda|UpdateEventSourceMapping|4xx->4xx|$.message
Issue-Related: 20261218T104925Z-lambda-createfunction-the-timeout-ceiling-is-900-instead.md
Issue-Related: 20261230T133536Z-lambda-the-5120-byte-request-body-ceiling-is.md
Issue-Related: 20261230T133536Z-lambda-updatefunctioncode-skips-the-pending-state-and-mis.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: code, layer, capacity-provider and tenancy refusals use the wrong error class and order

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
8 causes. When a create/update request is wrong in more than one way, AWS reports a specific refusal in a specific order; the emulator resolves referenced resources first (or reports its own text), so the caller is told about a missing resource, a missing layer or a stale revision instead of the defect AWS reports.

Cause 1 of 8: CreateFunction - the MemorySize floor for managed-instance functions is reported as a missing capacity provider.
AWS: Smithy: CreateFunction.MemorySize @range 128..32768, CapacityProviderConfig; errors include InvalidParameterValueException @400 and ResourceNotFoundException @404. Recorded behavior: 400 with `message` = "'MemorySize' value failed to satisfy constraint: Lambda Managed Instance functions must have memory size greater than or equal to 2048" - fixed text; the member name 'MemorySize' and the 2048 floor are part of the rule.
Emulator: 404 ResourceNotFoundException 'Capacity provider not found: <capacity provider ARN>. Check that the ARN is correct and the capacity provider exists in this Region.' (x-amzn-errortype: ResourceNotFoundException).
Why: the caller never learns about the 2048 MiB floor; it goes looking for a capacity provider instead of raising MemorySize, and a 404 routes differently in SDK error handling than a 400.
Fix: the CreateFunction handler - apply the managed-instance member constraints before resolving the capacity provider.
Traces: lambda-create-function-absent-capacity-provider#task#2 (cluster of 13: also lambda-create-function-absent-capacity-provider-memory-and-runtimes#task#2..7 and lambda-create-function-absent-capacity-provider-memory-sizes-and-runtimes#task#2..7).

Cause 2 of 8: CreateFunction - the runtime/feature-support refusal is likewise masked.
AWS: 400 with `message` = 'Runtime Enum <runtime> does not support specified feature: Lambda Managed Instances' - fixed text with the requested runtime substituted - and no `Type` member.
Emulator: 404 ResourceNotFoundException with the capacity-provider-not-found text, plus `Type`: 'User'.
Why: as cause 1 - the unsupported-runtime rule is invisible.
Fix: as cause 1.
Traces: lambda-create-function-absent-capacity-provider#task#3 (cluster of 10: also lambda-create-function-absent-capacity-provider-memory-and-runtimes#task#8..10, lambda-create-function-absent-capacity-provider-memory-sizes-and-runtimes#task#8..10,#13, lambda-create-function-missing-members-and-absent-network-refusals#task#13).

Cause 3 of 8: CreateFunction with a layer in another account is refused not-found instead of unauthorized.
AWS: 403 with `Message` = 'User: <caller principal ARN> is not authorized to perform: lambda:GetLayerVersion on resource: <layer version ARN> because no resource-based policy allows the lambda:GetLayerVersion action'. The fixed text is 'User: ', ' is not authorized to perform: ', ' on resource: ', ' because no resource-based policy allows the ', ' action'; the principal, the layer version ARN and the action name are the variable parts.
Emulator: 400 InvalidParameterValueException 'Layer version <layer version ARN> does not exist.'.
Why: cross-account layer access is an authorization outcome; reporting non-existence tells the caller to publish the layer rather than to add a layer-version permission, and 403 vs 400 is a different retry/alarm class.
Fix: the CreateFunction handler's layer resolution - a layer in another account without a policy is an authorization failure.
Traces: lambda-function-layers-attach-replace-clear-and-refusals#task#26 (cluster of 5: also lambda-function-layers-two-versions-and-foreign-account-refused#task#13,#14, lambda-updates-failing-two-checks-at-once#task#36,#37).

Cause 4 of 8: UpdateFunctionConfiguration with a foreign-account layer, same divergence.
AWS: 403 with the same sentence naming lambda:GetLayerVersion and the layer version ARN.
Emulator: 400 'Layer version <arn> does not exist.'.
Why: as cause 3.
Fix: the UpdateFunctionConfiguration handler's layer resolution.
Traces: lambda-function-layers-two-versions-and-foreign-account-refused#task#15 (cluster of 2: also lambda-updates-failing-two-checks-at-once#task#32).

Cause 5 of 8: UpdateFunctionCode with a partial S3 location reports the wrong rule.
AWS: 400 InvalidParameterValueException with `message` = 'S3 Bucket and Key are required for uploading with S3 parameters.' (fixed text).
Emulator: 'Please provide a source for function code.'.
Why: a request that DID name a source (just an incomplete S3 location) is told it named none, so the caller re-sends the same incomplete pair.
Fix: the UpdateFunctionCode handler's code-source validation - distinguish 'no source' from 'incomplete S3 source'.
Traces: lambda-function-code-from-missing-or-incomplete-s3-locations-refused#task#28.

Cause 6 of 8: UpdateFunctionCode reports a stale revision instead of the missing S3 object.
AWS: 400 with `message` = 'Error occurred while GetObject. S3 Error Code: NoSuchKey. S3 Error Message: The specified key does not exist.' The fixed text is the 'Error occurred while GetObject. S3 Error Code: <code>. S3 Error Message: <message>' template; the code and message are relayed from S3.
Emulator: 412 PreconditionFailedException 'The Revision Id provided does not match the latest Revision Id. Call the GetFunction/GetAlias API to retrieve the latest Revision Id'.
Why: the caller is sent to refresh a revision id when the real fault is a missing object; re-reading the revision and retrying fails forever.
Fix: the UpdateFunctionCode handler - fetch/validate the code source before (or alongside) the revision precondition, per the recorded order.
Traces: lambda-updates-failing-two-checks-at-once#task#24 (cluster of 3: also task#26, task#28).

Cause 7 of 8: CreateEventSourceMapping's tenancy refusal is reworded.
AWS: 400 with `message` = 'Event source is not supported for functions enabled with tenancy configuration.' - fixed text with NO request-derived part.
Emulator: 'Event source mapping is not supported for function <function name>, which is enabled with tenancy configuration TenantIsolationMode <mode>.' - a sentence AWS does not emit, interpolating the function name and isolation mode.
Why: a client matching the documented sentence does not recognize the refusal.
Fix: the CreateEventSourceMapping handler's tenancy guard message.
Traces: esm-sqs-to-tenant-isolated-function#task#8.

Cause 8 of 8: UpdateEventSourceMapping's tenancy refusal is reworded the same way.
AWS: 400 'Event source is not supported for functions enabled with tenancy configuration.'
Emulator: the same interpolated sentence as cause 7.
Why: as cause 7.
Fix: the UpdateEventSourceMapping handler's tenancy guard message.
Traces: esm-sqs-to-tenant-isolated-function#task#12.

Note: the open issue 20261230T123919Z-lambda-reopens-lambda-durable-tenancy-invoke-and-event-source covers the durable/tenancy invoke guards; these two event-source-mapping message causes are reported against the step keys above and are not carried by that issue's replay key.

## Evidence
Cause 1: expected 400 / "'MemorySize' value failed to satisfy constraint: Lambda Managed Instance functions must have memory size greater than or equal to 2048"; actual 404 ResourceNotFoundException / 'Capacity provider not found: <arn>. Check that the ARN is correct and the capacity provider exists in this Region.'
Cause 2: expected 400 / 'Runtime Enum python3.12 does not support specified feature: Lambda Managed Instances' with no `Type`; actual 404 with the capacity-provider text and `Type` 'User'.
Causes 3-4: expected 403 / 'User: <principal> is not authorized to perform: lambda:GetLayerVersion on resource: <layer version arn> because no resource-based policy allows the lambda:GetLayerVersion action'; actual 400 InvalidParameterValueException / 'Layer version <arn> does not exist.'
Cause 5: expected 'S3 Bucket and Key are required for uploading with S3 parameters.'; actual 'Please provide a source for function code.'
Cause 6: expected 400 / 'Error occurred while GetObject. S3 Error Code: NoSuchKey. S3 Error Message: The specified key does not exist.'; actual 412 PreconditionFailedException / revision-id message.
Causes 7-8: expected 'Event source is not supported for functions enabled with tenancy configuration.'; actual 'Event source mapping is not supported for function <name>, which is enabled with tenancy configuration TenantIsolationMode PER_TENANT.'

## Steps to Reproduce
Replay lambda-create-function-absent-capacity-provider steps task#2 and task#3; lambda-function-layers-attach-replace-clear-and-refusals step task#26; lambda-function-layers-two-versions-and-foreign-account-refused step task#15; lambda-function-code-from-missing-or-incomplete-s3-locations-refused step task#28; lambda-updates-failing-two-checks-at-once step task#24; esm-sqs-to-tenant-isolated-function steps task#8 and task#12.
