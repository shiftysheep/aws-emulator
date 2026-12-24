Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#7
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 01c63c243f6977c62a0775b2f4e16964c75cccb8

# GetResourceApiKey's 401 refusal carries an x-amzn-errortype that disagrees with AWS's recorded refusal shape

> _Note: this issue was identified against the code base at commit `01c63c243f6977c62a0775b2f4e16964c75cccb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceApiKey

## Description
AWS: Smithy GetResourceApiKey (POST /identities/api-key) models AccessDeniedException (403), ResourceNotFoundException (404), ThrottlingException (429), UnauthorizedException (401), ValidationException (400) and InternalServerException (500). For a refusal, the awsJson/restJson error shape is announced in the x-amzn-errortype response header, which is the first thing the SDKs dispatch on when they map an HTTP error onto an exception class. The recording for this step is a 401 refusal whose x-amzn-errortype does not have the shape the emulator emits (the recorded header's value itself is not asserted by the fixture, so only its shape is compared). Hypothesis: AWS announces the shape in a different form than the bare shape name (AWS commonly emits `<Shape>:<coral-namespace>` or a fully-qualified shape id) -- the recording states only that the emulator's bare `UnauthorizedException` is not it.

Emulator: answers HTTP 401 -- the status AWS answers, so the refusal itself is right -- with the header `x-amzn-errortype: UnauthorizedException`, which the replay classifies as a shape mismatch against the recorded header. Note also that this operation's own handler words its invalid-workloadIdentityToken refusal as AccessDeniedException (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/get_resource_api_key.rs, invalid_workload_access_token), so the 401 observed here is produced by the layer in front of the handler rather than by that path: whichever layer writes it, it must announce the same error shape, in the same form, as AWS.

Why: a client that dispatches on x-amzn-errortype (botocore and every AWS SDK read it before the body) maps this refusal onto a different exception class than it would against AWS, so a caller that catches the real exception for an unusable workload identity token does not catch this one and sees an unmodeled/opaque error instead of retrying its token mint.

Fix: the error serialization for GetResourceApiKey's 401 refusal -- the error shape that refusal is raised as and the x-amzn-errortype value written for it -- in the operation's error path and the service's error serializer. The status (401) and the body are already right; only the announced shape diverges.

Traces: resource-api-key-provider-name-validation#task#7 (GetResourceApiKey, expected 401, got 401). No open issue carries this replay key; the open "Request validation preempts authorization: payments and cross-account runtime calls answer 400 ValidationException where AWS answers 403" (20261217T033722Z) owns the other x-amzn-errortype clusters in this corpus but not this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture resource-api-key-provider-name-validation, step task#7, operation GetResourceApiKey, expected status 401, actual status 401, verdict mismatch:
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')

No other key of the response diverged: the status and the body matched the recording, so the single divergence is the announced error shape in the x-amzn-errortype header.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Drive fixture resource-api-key-provider-name-validation to step task#7: call GetResourceApiKey (POST /identities/api-key) with a workloadIdentityToken/resourceCredentialProviderName combination that AWS refuses with 401.
3. Inspect the response headers: the emulator answers 401 with `x-amzn-errortype: UnauthorizedException`, which does not match the error shape the recorded 401 announces.
