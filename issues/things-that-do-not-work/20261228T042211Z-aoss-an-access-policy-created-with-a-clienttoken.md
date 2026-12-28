Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|$.accessPolicyDetail
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|status
Issue-Key: aoss|DeleteAccessPolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# aoss: an access policy created with a clientToken cannot be read or deleted — GetAccessPolicy and DeleteAccessPolicy answer 400

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
Shared fault: after CreateAccessPolicy has successfully created a `data` access policy (including the @idempotencyToken replay of the same `clientToken`, which the emulator answered correctly), EVERY later call that addresses that policy by its own `(type, name)` pair is refused with HTTP 400 instead of being served from the stored record. Both read and delete of the just-created policy fail, so the resource the emulator reports as created is unreachable for the rest of its lifecycle. 2 causes.

Cause 1 of 2 — GetAccessPolicy on the just-created policy answers 400 instead of 200 (fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4).
  AWS: GetAccessPolicy takes `type` (AccessPolicyType, required, only value `data`) and `name` (PolicyName, required, @length 3..32, @pattern ^[a-z][a-z0-9-]+$) and answers HTTP 200 with `accessPolicyDetail` — `name`, `type`, `policy` (the stored document), `policyVersion`, `description`, `createdDate`, `lastModifiedDate` — for a policy that exists. Its ONLY modelled client failures are ResourceNotFoundException (HTTP 404) "Thrown when accessing or deleting a resource that does not exist" and ValidationException (HTTP 400) "Thrown when the HTTP request contains invalid input or is missing required input" (Smithy: GetAccessPolicy input/output/errors; shapes AccessPolicyType, PolicyName, AccessPolicyDetail). A policy name of the recorded form (lowercase letters, digits and hyphens, 30 characters) satisfies both the @length and the @pattern clause, so a 400 is not an answer AWS gives for it, and a policy that existed is not a 404 either. Recorded response: HTTP 200 carrying accessPolicyDetail for the policy the preceding create returned.
  Emulator: HTTP 400, and `$.accessPolicyDetail` absent from the body entirely (replay detail: "status: expected 200, got 400" / "$.accessPolicyDetail: missing"). The 400 cannot come from the handler body: src/ops/get_access_policy.rs answers ResourceNotFoundException (404) with "Policy with name <name> and type <type> is not found" when nothing is stored under the pair, and its only 400 is the AccessPolicyType enum guard, which the identical guard in src/ops/create_access_policy.rs had already accepted for the same `type` value on the create that passed. Hypothesis: the request is refused ahead of the handler by the boundary constraint walk this service wraps every operation in (src/service/stated_refusal.rs -> ValidationException, HTTP 400), which refuses a `(type, name)` pair the create accepted.
  Why: a client that creates an access policy and then reads it back — the normal create-then-confirm sequence, and what every IaC and SDK wrapper does — gets a 400 ValidationException for a request that is valid and for a resource that exists. 400 is not retryable and not a "not found", so the client neither waits nor recreates: it reports the caller's own input as malformed and aborts, and the policy's content, policyVersion and timestamps are never observable.
  Fix: the pre-handler boundary validation of GetAccessPolicyRequest (src/service/stated_refusal.rs and the input constraint walk it binds to that shape) must not refuse `type`/`name` values that CreateAccessPolicy accepted for the same policy; the read must reach src/ops/get_access_policy.rs, which then answers the stored AccessPolicyRecord with 200 or, when truly absent, ResourceNotFoundException with HTTP 404.
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4.

Cause 2 of 2 — DeleteAccessPolicy on the same policy answers 400 instead of 200 (same fixture, step teardown#5).
  AWS: DeleteAccessPolicy takes `type` (required), `name` (required, same PolicyName constraints) and an optional `clientToken` (@idempotencyToken, @length 1..512) and answers HTTP 200 with an EMPTY body (the model declares no output members) once the policy is removed. Its modelled client failures are ConflictException (409), ResourceNotFoundException (404) and ValidationException (400) (Smithy: DeleteAccessPolicy input/output/errors). Deleting a policy that exists, addressed by the pair its create returned, is a 200. Recorded response: HTTP 200, empty body.
  Emulator: HTTP 400 (replay detail: "status: expected 400 -> expected 200, got 400"; cluster detail "status: expected 200, got 400"). As with the read, src/ops/delete_access_policy.rs itself answers only 404 ResourceNotFoundException "Policy with name <name> and type <type> is not found" for an absent policy, so the 400 is raised before the handler. Hypothesis: the same pre-handler boundary refusal path.
  Why: the policy can never be cleaned up. A caller's teardown fails with a non-retryable 400, the resource stays in the account's state forever, and because CreateAccessPolicy answers ConflictException "Policy with name <name> and type <type> already exists" for an existing pair, the name is permanently unusable — a test or stack that creates and deletes the same policy name deadlocks on the second run.
  Fix: same component — the boundary validation of DeleteAccessPolicyRequest must let a valid `(type, name)` (plus optional `clientToken`) through to src/ops/delete_access_policy.rs, which removes the record, drops its idempotency tokens and answers an empty 200.
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5.

Neither cause is covered by any open issue: the only other aoss/access-policy issue open is "cloudformation__iam__opensearchserverless: an AWS::OpenSearchServerless::AccessPolicy in a CREATE_COMPLETE stack is never created in OpenSearch Serverless", which is filed against cloudformation's resource provisioning, not against the aoss read/delete path, and carries neither of these replay keys.

## Evidence
Replay of fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` (service aoss, trace set simparity-wire-aws-v1); the create and the clientToken replay steps before them PASSED.

Step task#4 — GetAccessPolicy
  expected: HTTP 200 with body $.accessPolicyDetail = {createdDate: <shaped>, description: "idempotent clientToken probe", lastModifiedDate: <shaped>, name: "sim2real-probe-idem-fcc8755bf4", policy: [{Rules: [{Resource: ["collection/*"], Permission: ["aoss:DescribeCollectionItems"], ResourceType: "collection"}], Principal: ["arn:aws:iam::000000000000:root"]}], policyVersion: <bound from the create>, type: "data"}
  actual:   HTTP 400, $.accessPolicyDetail missing (None)
  divergence_key: service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status
  (the name/policy/description values above are that run's values filling the template; the requirement is the 200 and the accessPolicyDetail rendered from the stored record)

Step teardown#5 — DeleteAccessPolicy
  expected: HTTP 200, empty body
  actual:   HTTP 400
  divergence_key: service=aoss|DeleteAccessPolicy|status=200->400|keys=status

Model evidence (smithy_query query="operation", operation="CreateAccessPolicy,GetAccessPolicy,DeleteAccessPolicy", model_path=services/service-com-amazonaws-opensearchserverless-opensearchserverless/smithy-model/com-amazonaws-opensearchserverless-opensearchserverless.json):
  - GetAccessPolicy: input {type: AccessPolicyType required, name: PolicyName required len 3..32 pattern ^[a-z][a-z0-9-]+$}, output {accessPolicyDetail}, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400, readonly.
  - DeleteAccessPolicy: input {type required, name required, clientToken @idempotencyToken len 1..512}, output {} (empty 200), errors ConflictException 409 / InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400, idempotent.
  - CreateAccessPolicy accepts the SAME name/type constraints and answered 200 twice in this fixture (create + clientToken replay), so the pair the read and the delete carry is one this endpoint already accepted.

Code evidence that the 400 is raised before the handler:
  - services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_access_policy.rs:182-204 — absent policy => ResourceNotFoundException (404); only 400 in the body is the AccessPolicyType enum guard at lines 163-180.
  - .../src/ops/delete_access_policy.rs:186-207 — absent policy => ResourceNotFoundException (404); success => empty 200.
  - .../src/service.rs:323-404 and .../src/service/stated_refusal.rs:99-125 — every operation is served behind StatedRefusal, which re-reads the request, runs the constraint walk itself and answers HTTP 400 with code ValidationException before the operation runs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus: replay_wire_corpus().
2. Fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` (service aoss):
   a. CreateAccessPolicy {type: "data", name: <valid PolicyName>, description: ..., policy: <JSON access policy document>, clientToken: <token>} -> emulator answers 200 with accessPolicyDetail (passes).
   b. CreateAccessPolicy again with the SAME clientToken and the same (type, name) -> emulator answers 200 with the same record (idempotent replay; passes).
   c. step task#4: GetAccessPolicy {type: "data", name: <that same name>} -> expected 200 with accessPolicyDetail; emulator answers 400 with no accessPolicyDetail.
   d. step teardown#5: DeleteAccessPolicy {type: "data", name: <that same name>} -> expected empty 200; emulator answers 400.
3. Re-replay the fixture after the fix and confirm steps task#4 and teardown#5 both pass (the read returns the stored policy and the delete returns an empty 200).
