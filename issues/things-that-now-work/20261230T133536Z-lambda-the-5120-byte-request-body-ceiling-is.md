Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-alias-and-publish-description-5120-byte-limit
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-alias-and-publish-description-5120-byte-limit lambda-alias-and-publish-large-bodies-with-invalid-members lambda-request-body-5120-byte-limit lambda-environment-variables-4kb-size-boundary update-function-configuration-request-ceiling-before-lookup
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateAlias|4xx->4xx|$.Message
Issue-Key: lambda|CreateAlias|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|CreateAlias|4xx->4xx|status
Issue-Key: lambda|PublishVersion|4xx->4xx|$.Message
Issue-Key: lambda|PublishVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|PublishVersion|4xx->4xx|status
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$.Message
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: the 5120-byte request-body ceiling is never enforced on control-plane operations

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
4 causes. The Lambda control plane refuses any request whose serialized body exceeds 5120 bytes with HTTP 413 BEFORE it validates members, before it checks per-member quotas and before it resolves the function. The emulator has no such gate at all, so an oversize body falls through to whatever check happens to fire next and the client sees a 400 or a 404.

Cause 1 of 4: CreateAlias with an oversize body.
AWS: recorded behavior only - the Smithy model binds no 413 error to CreateAlias (errors: AliasLimitExceededException, InvalidParameterValueException, ResourceConflictException, ResourceNotFoundException, ServiceException, TooManyRequestsException), and the recording shows HTTP 413 with body member `Message` = 'Request must be smaller than 5120 bytes for the CreateAlias operation'. Fixed text: 'Request must be smaller than 5120 bytes for the ' + <operation name> + ' operation'; the only variable part is the operation name taken from the request's route. The byte ceiling 5120 is a fixed service limit.
Emulator: answers 400 with a ValidationException-style body quoting the oversize Description value ('1 validation error detected: Value \'ddd...\' at ...'), i.e. member validation ran instead of the size gate.
Why: a client that sizes its payloads against the 5120-byte envelope limit and retries/splits on 413 never sees the 413; it sees a member validation error naming Description instead, so it blames its own value rather than the request size.
Fix: CreateAlias request pre-handler - the body-size gate must run before input validation.
Traces: lambda-alias-and-publish-description-5120-byte-limit#task#6 (cluster of 7 steps, also lambda-alias-and-publish-large-bodies-with-invalid-members#task#5..7, lambda-request-body-5120-byte-limit#task#8).

Cause 2 of 4: PublishVersion with an oversize body.
AWS: recorded behavior only - HTTP 413, `Message` = 'Request must be smaller than 5120 bytes for the PublishVersion operation' (same template, operation name substituted).
Emulator: 400 with a validation error quoting the oversize Description.
Why: same as cause 1 for the publish path.
Fix: PublishVersion request pre-handler.
Traces: lambda-alias-and-publish-description-5120-byte-limit#task#11 (cluster of 7).

Cause 3 of 4: UpdateFunctionConfiguration - the 4 KB environment-variable quota is reported instead of the request-size refusal.
AWS: recorded behavior only - HTTP 413, `Message` = 'Request must be smaller than 5120 bytes for the UpdateFunctionConfiguration operation'. The envelope ceiling is checked before the per-member environment quota, so an oversize body never reaches the environment check.
Emulator: 400 InvalidParameterValueException 'Lambda was unable to configure your environment variables because the environment variables you have provided exceeded the 4KB limit. Measured size: <n> bytes'.
Why: the client is told to shrink its environment to 4 KB when the real constraint is the 5120-byte request envelope; shrinking the environment to just under 4 KB still fails.
Fix: UpdateFunctionConfiguration request pre-handler - order the body-size gate ahead of the environment-size validation.
Traces: lambda-environment-variables-4kb-size-boundary#task#8 (cluster of 5, also lambda-request-body-5120-byte-limit#task#4..6,#task#10).

Cause 4 of 4: UpdateFunctionConfiguration - the function lookup runs before the size gate.
AWS: recorded behavior only - HTTP 413 with the same message even when the named function does not exist: the envelope check precedes resource resolution.
Emulator: 404 ResourceNotFoundException 'Function not found: <function ARN>' (x-amzn-errortype: ResourceNotFoundException).
Why: a caller probing the size limit against a throwaway name gets 404 and concludes the limit does not exist.
Fix: UpdateFunctionConfiguration request pre-handler - size gate before function resolution.
Traces: update-function-configuration-request-ceiling-before-lookup#task#3.

## Evidence
Cause 1: expected 413 / 'Request must be smaller than 5120 bytes for the CreateAlias operation'; actual 400 / "1 validation error detected: Value 'ddd...' at ...".
Cause 2: expected 413 / '...for the PublishVersion operation'; actual 400 / validation error on Description.
Cause 3: expected 413 / '...for the UpdateFunctionConfiguration operation'; actual 400 InvalidParameterValueException / 'Lambda was unable to configure your environment variables ... exceeded the 4KB limit. Measured size: 5201 bytes'.
Cause 4: expected 413 / '...for the UpdateFunctionConfiguration operation'; actual 404 ResourceNotFoundException / 'Function not found: arn:aws:lambda:us-west-2:000000000000:function:<name>'.

## Steps to Reproduce
Replay fixture lambda-alias-and-publish-description-5120-byte-limit step task#6 (and task#11), lambda-environment-variables-4kb-size-boundary step task#8, update-function-configuration-request-ceiling-before-lookup step task#3: each sends a request whose JSON body exceeds 5120 bytes and asserts the 413 refusal.
