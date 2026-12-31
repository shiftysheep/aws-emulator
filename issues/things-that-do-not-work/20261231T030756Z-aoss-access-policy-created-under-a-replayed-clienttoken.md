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
Issue-Commit: ab46399146ea6f80dac60eacdd8201ec3aeed084

# aoss access policy created under a replayed clientToken is unreadable: GetAccessPolicy and DeleteAccessPolicy answer 400

> _Note: this issue was identified against the code base at commit `ab46399146ea6f80dac60eacdd8201ec3aeed084`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
2 net-new causes in the OpenSearch Serverless (aoss) emulator, both from the wire fixture opensearchserverless-create-access-policy-idempotent-clienttoken. The fixture creates a data access policy, repeats CreateAccessPolicy under the SAME idempotency clientToken (both creates are served and PASS), then reads the policy back and finally deletes it. Both of the read-back paths fail with HTTP 400 while AWS answers 200. Neither cause is marked ALREADY FILED or OWNED. The open issue 20261229T174652Z-opensearchserverless-4-net-new-causes-one-endpoint-per.md covers CreateVpcEndpoint/DeleteVpcEndpoint/Create+DeleteIngestionStream behavior and does NOT cover access policies; 20261109T154357Z-cloudformation-iam-opensearchserverless-an-aws-opensearchserverless-accesspolicy-in.md covers CloudFormation stack provisioning of AWS::OpenSearchServerless::AccessPolicy, not the aoss API itself.

=== Cause 1 of 2: GetAccessPolicy for an existing access policy returns 400 instead of 200 with accessPolicyDetail ===
AWS: GetAccessPolicy(type, name) for a policy that exists returns HTTP 200 and an accessPolicyDetail carrying name, type, description, policy, policyVersion, createdDate and lastModifiedDate (Smithy: GetAccessPolicy input members type (required, AccessPolicyType) and name (required, PolicyName, @length 3..32, @pattern ^[a-z][a-z0-9-]+$); output member accessPolicyDetail -> AccessPolicyDetail; modeled errors ResourceNotFoundException httpError 404, ValidationException httpError 400, InternalServerException httpError 500). A 400 ValidationException is reserved for an input that violates those constraints; a policy that is absent is a 404 ResourceNotFoundException. A name that satisfies @length 3..32 and ^[a-z][a-z0-9-]+$ — the fixture's name is a 30-character lowercase/digit/hyphen name beginning with a letter — is a VALID input and can never produce 400. CreateAccessPolicy is @idempotent with an @idempotencyToken clientToken, so replaying the create under the same token leaves exactly one policy under that name, readable by GetAccessPolicy.
Emulator: the read-back immediately after the two accepted creates answers HTTP 400 with NO accessPolicyDetail in the body (replay reports `status: expected 200, got 400` and `$.accessPolicyDetail: missing`). The emulator thus answers neither of AWS's two legal outcomes for this request: not the 200 + detail for a policy it had just accepted a create for, and not the 404 it would owe for an absent one.
Why: a client that creates an access policy and reads it back — the standard create-then-confirm flow, and the flow every retry-safe client uses after a timed-out create — gets a client-fault 400 for a policy the service accepted. The policy is unreadable, its policyVersion (needed for UpdateAccessPolicy) is unobtainable, and because 400 is not a retryable or not-found class the client cannot recover by re-creating or by treating the policy as missing.
Fix: the CreateAccessPolicy idempotent-replay path and the (type, name) lookup shared by GetAccessPolicy — either the replayed create does not leave the policy in state under its name, or the read path rejects the request before the lookup. Hypothesis: the second create under the already-seen clientToken returns the cached response without committing (or while overwriting) the named record, so the subsequent (type, name) lookups fail; the 400 rather than 404 points at the lookup failure being turned into a validation-class error. Whichever it is, a policy whose create was accepted MUST be returned by GetAccessPolicy with 200, and a genuinely absent one MUST be 404 ResourceNotFoundException, never 400.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4

=== Cause 2 of 2: DeleteAccessPolicy for that same existing access policy returns 400 instead of 200 ===
AWS: DeleteAccessPolicy(type, name[, clientToken]) for a policy that exists succeeds with HTTP 200 and an empty body (Smithy: DeleteAccessPolicy input type (required) and name (required, PolicyName, @length 3..32, @pattern ^[a-z][a-z0-9-]+$), clientToken @idempotencyToken; the operation is @idempotent; output has no members; modeled errors ConflictException 409, ResourceNotFoundException 404, ValidationException 400, InternalServerException 500). As with the read, 400 is only for an input violating those constraints and 404 is the answer for an absent policy.
Emulator: the teardown delete of the policy the fixture had just created answers HTTP 400 (`status: expected 200, got 400`), so the policy can neither be read nor deleted.
Why: teardown and cleanup break. A client — or any test harness, or CloudFormation-style resource deletion — that deletes a policy it created gets a 400 it cannot act on: it is not told the policy is gone (404, which such callers treat as success) and not told the delete succeeded, so the resource leaks and the name stays held for subsequent creates.
Fix: the same (type, name) lookup and the state written by CreateAccessPolicy's idempotent-replay path, consumed here by the DeleteAccessPolicy handler; the status-class mapping must yield 200 for a policy present and 404 ResourceNotFoundException for one absent.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5

## Evidence
Fixture: opensearchserverless-create-access-policy-idempotent-clienttoken (service aoss). The two CreateAccessPolicy steps under one idempotency clientToken were served and PASSED; the two steps below diverged.

Cause 1 — step task#4, GetAccessPolicy (divergence_key service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status):
  Expected: HTTP 200 with accessPolicyDetail = {name: <the created policy name>, type: 'data', description: <the create's description>, policy: <the create's policy document>, policyVersion: <the service-assigned version>, createdDate: <timestamp>, lastModifiedDate: <timestamp>} (the recording asserts the dates and policyVersion are shaped-but-not-compared; the name, type, description and policy document are the request's own values).
  Actual:   HTTP 400, $.accessPolicyDetail missing (got None).

Cause 2 — step teardown#5, DeleteAccessPolicy (divergence_key service=aoss|DeleteAccessPolicy|status=200->400|keys=status):
  Expected: HTTP 200, empty body.
  Actual:   HTTP 400.

In both cases the only legal AWS statuses for this request are 200 (policy present) and 404 ResourceNotFoundException (policy absent); 400 ValidationException requires an input violating PolicyName's @length 3..32 / @pattern ^[a-z][a-z0-9-]+$ or a missing required member, and the fixture's request satisfies all of them.

## Steps to Reproduce
1. Pick a policy name that satisfies PolicyName (@length 3..32, @pattern ^[a-z][a-z0-9-]+$), e.g. a lowercase-with-hyphens name of about 30 characters, and a fixed clientToken T.
2. CreateAccessPolicy(type='data', name=<name>, description=<any text>, policy=<a one-rule data access policy document granting a collection permission to a principal>, clientToken=T) -> 200 with accessPolicyDetail.
3. CreateAccessPolicy with the IDENTICAL request and clientToken=T again (idempotent replay) -> 200, same accessPolicyDetail.
4. GetAccessPolicy(type='data', name=<name>) -> AWS returns 200 with the accessPolicyDetail; the emulator returns 400 with no accessPolicyDetail (Cause 1).
5. DeleteAccessPolicy(type='data', name=<name>) -> AWS returns 200 with an empty body; the emulator returns 400 (Cause 2).
6. For contrast, call GetAccessPolicy/DeleteAccessPolicy with a valid-but-unused name: the answer must be 404 ResourceNotFoundException, never 400.
