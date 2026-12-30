Issue-Source: trace-sweep-divergence
Issue-Trace: amplifybackend-enum-violation-sdk-withdrawal-precedence
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifybackend-enum-violation-sdk-withdrawal-precedence
Issue-Shape-Id: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Key: amplifybackend|CreateBackendAPI|4xx->4xx|$.code
Issue-Key: amplifybackend|CreateBackendAPI|4xx->4xx|$.message
Issue-Key: amplifybackend|CreateBackendAPI|4xx->4xx|$headers.content-type
Issue-Key: amplifybackend|CreateBackendAPI|4xx->4xx|$headers.etag
Issue-Key: amplifybackend|DeleteBackendStorage|4xx->4xx|$.code
Issue-Key: amplifybackend|DeleteBackendStorage|4xx->4xx|$.message
Issue-Key: amplifybackend|DeleteBackendStorage|4xx->4xx|$headers.content-type
Issue-Key: amplifybackend|DeleteBackendStorage|4xx->4xx|$headers.etag
Issue-Finder-Service: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Trace-Services: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Commit: deddbcabfdb0924307012d8625a2d590b0d41eba

# AmplifyBackend Studio-only operations CreateBackendAPI and DeleteBackendStorage validate input instead of refusing

> _Note: this issue was identified against the code base at commit `deddbcabfdb0924307012d8625a2d590b0d41eba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBackendAPI, DeleteBackendStorage

## Description
Two root causes, 2 wire divergence clusters in one fixture: AmplifyBackend has withdrawn its resource-mutating operations from SDK/CLI callers and refuses them UNCONDITIONALLY, before it looks at the request body at all. The emulator instead runs the modelled input validation and answers whatever the first constraint violation is, so the refusal it emits is input-dependent where AWS's is fixed. Each cause is a separate fix (same withdrawal gate, two different handlers).

NOTE ON AN EXISTING ISSUE: the open issue 20261022T142056Z-amplifybackend-createbackend-createbackendauth-getbackendjob-error-contract-wrong-status.md describes the same withdrawal for CreateBackendAuth (its Cause 2) and the same error-envelope gaps, but it names only CreateBackend/CreateBackendAuth/GetBackendJob; the replay reported owned_by=[] for both clusters below, so neither CreateBackendAPI nor DeleteBackendStorage is covered by it and a fix validated only against it will leave these two steps diverging.

=== Cause 1 of 2: CreateBackendAPI answers an enum-validation error instead of the fixed SDK-withdrawal refusal ===
AWS: recorded behavior only for the withdrawal — Smithy models CreateBackendAPI as an ordinary success operation (POST /backend/{AppId}/api, code 200, output appId/backendEnvironmentName/jobId/operation/status; errors BadRequestException 400, GatewayTimeoutException 504, NotFoundException 404, TooManyRequestsException 429) and models ResourceConfig.ConflictResolution.ResolutionStrategy as an enum. The recording shows real AmplifyBackend refusing EVERY SDK/CLI CreateBackendAPI call with HTTP 400, error code `ValidationException` and the message "An error occurred while processing your request: Operation not supported through SDK/AWS CLI. Please use Amplify Studio" — and refusing it EVEN WHEN the body carries an illegal enum value, i.e. the withdrawal takes precedence over input validation. That whole sentence is fixed service text: it interpolates nothing from the request, so it is the requirement, not an example. The response is served with Content-Type 'application/json; charset=utf-8' and an ETag header (its value is body-derived and asserted shaped-only, so only its presence is required).
Emulator: status is 400, but the body is the emulator's own validation report — message "An error occurred while processing your request: 1 validation error detected: Value '<value>' at 'resourceConfig.conflictResolution.resolutionStrategy' failed to satisfy constraint: Member must satisfy enum value set: [OPTIMISTIC_CONCURRENCY, LAMBDA, AUTOMERGE, NONE]" (the recorded instance names the rejected value LAST_WRITER_WINS from the request; the fixed part is the '1 validation error detected ... Member must satisfy enum value set' template, which AWS does not use on this path at all) — with NO `code` member in the body, Content-Type 'application/json' (no charset) and no ETag header.
Why: a client branching on code 'ValidationException' plus the Studio-only guidance never learns the operation is unavailable through the SDK. It reads the response as "my enum value was wrong", corrects the value, retries, and against the emulator the corrected call then SUCCEEDS and creates an API resource AWS would never create — so the emulator both hides a permanent refusal and diverges in state. With no `code` member the error is also unclassifiable by any SDK error-code branch.
Fix: CreateBackendAPI's handler (services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/create_backend_api.rs) — refuse unconditionally with the modelled BadRequestException (400) carrying the `ValidationException` code and the fixed Studio-only message, ahead of input/enum validation and before any state lookup, and store nothing; plus the service's restJson1 error channel, which must emit the `code` member and the service's Content-Type/ETag headers.
Traces: amplifybackend-enum-violation-sdk-withdrawal-precedence#task#7.

=== Cause 2 of 2: DeleteBackendStorage answers a ServiceName enum-validation error instead of the fixed SDK-withdrawal refusal ===
AWS: recorded behavior only for the withdrawal — Smithy models DeleteBackendStorage at POST /backend/{AppId}/storage/{BackendEnvironmentName}/remove, code 200, with ServiceName a required enum member (value set [S3]) and the same four errors. The recording shows the identical fixed refusal: HTTP 400, code `ValidationException`, message "An error occurred while processing your request: Operation not supported through SDK/AWS CLI. Please use Amplify Studio", regardless of whether ServiceName is a legal member — again withdrawal before validation. Envelope as in Cause 1 (charset-bearing Content-Type, ETag present).
Emulator: HTTP 400 with its own report instead — message "An error occurred while processing your request: 1 validation error detected: Value '<value>' at 'serviceName' failed to satisfy constraint: Member must satisfy enum value set: [S3]" (the recorded instance's value DYNAMODB comes from the request), no `code` member, Content-Type 'application/json', no ETag.
Why: same as Cause 1 — the caller is told to fix its input for an operation that can never be driven from the SDK, and on a legal ServiceName the emulator proceeds to delete storage state AWS would have refused to touch. A deletion the real service never performs is the dangerous direction of this divergence.
Fix: DeleteBackendStorage's handler (services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/delete_backend_storage.rs) — the same unconditional withdrawal refusal ahead of enum validation and state access; shared error-envelope fix as above.
Traces: amplifybackend-enum-violation-sdk-withdrawal-precedence#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 (67 steps, 34 passed, 33 mismatched, score 50.7%). Both clusters reported stub_path="" and owned_by=[].

Cause 1 — fixture amplifybackend-enum-violation-sdk-withdrawal-precedence, step task#7, CreateBackendAPI (status 400 expected, 400 actual):
  expected: $.message 'An error occurred while processing your request: Operation not supported through SDK/AWS CLI. Please use Amplify Studio'; $.code 'ValidationException'; $headers.content-type 'application/json; charset=utf-8'; $headers.etag present (shaped, not asserted exactly)
  actual:   $.message "An error occurred while processing your request: 1 validation error detected: Value 'LAST_WRITER_WINS' at 'resourceConfig.conflictResolution.resolutionStrategy' failed to satisfy constraint: Member must satisfy enum value set: [OPTIMISTIC_CONCURRENCY, LAMBDA, AUTOMERGE, NONE]"; $.code missing; $headers.content-type 'application/json'; $headers.etag missing

Cause 2 — fixture amplifybackend-enum-violation-sdk-withdrawal-precedence, step task#9, DeleteBackendStorage (status 400 expected, 400 actual):
  expected: $.message 'An error occurred while processing your request: Operation not supported through SDK/AWS CLI. Please use Amplify Studio'; $.code 'ValidationException'; $headers.content-type 'application/json; charset=utf-8'; $headers.etag present
  actual:   $.message "An error occurred while processing your request: 1 validation error detected: Value 'DYNAMODB' at 'serviceName' failed to satisfy constraint: Member must satisfy enum value set: [S3]"; $.code missing; $headers.content-type 'application/json'; $headers.etag missing

Message anatomy: in the required message, the entire sentence after the 'An error occurred while processing your request: ' prefix is FIXED text; nothing in it comes from the request or from state. In the emulator's message the value in quotes and the member path come from the request, but the surrounding validation-report template is not text AWS emits on these operations at all.

Model citations (services/service-com-amazonaws-amplifybackend-amplifybackend/smithy-model/com-amazonaws-amplifybackend-amplifybackend.json): CreateBackendAPI POST /backend/{AppId}/api code 200, required AppId(httpLabel)/BackendEnvironmentName/ResourceConfig/ResourceName; DeleteBackendStorage POST /backend/{AppId}/storage/{BackendEnvironmentName}/remove code 200, required ServiceName enum [S3]; both bind BadRequestException(400)/GatewayTimeoutException(504)/NotFoundException(404)/TooManyRequestsException(429). No `code` member and no `ValidationException` shape exist in the model, so that error code is recorded behavior only.

## Steps to Reproduce
Boot the emulator and replay fixture amplifybackend-enum-violation-sdk-withdrawal-precedence:

1. setup — register the Amplify app the fixture uses (CreateApp) and create the backend environment it names.
2. Cause 1, task#7 — POST /backend/{appId}/api (CreateBackendAPI) with resourceConfig.conflictResolution.resolutionStrategy set to a value outside the modelled enum. Expect HTTP 400 with code 'ValidationException' and the fixed message 'An error occurred while processing your request: Operation not supported through SDK/AWS CLI. Please use Amplify Studio'. Observe the emulator's '1 validation error detected ... Member must satisfy enum value set' message with no `code` member instead. Repeat with a LEGAL resolutionStrategy: the same fixed refusal is still required, and the emulator succeeds instead.
3. Cause 2, task#9 — POST /backend/{appId}/storage/{env}/remove (DeleteBackendStorage) with serviceName outside [S3]. Same expectation, same divergence against 'serviceName'. Repeat with serviceName='S3': the refusal is still required, and the emulator performs the removal instead.
4. On each response inspect the headers: Content-Type is 'application/json' rather than 'application/json; charset=utf-8', and no ETag is sent.
