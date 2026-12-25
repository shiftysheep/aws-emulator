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
Issue-Commit: 7474ebfa2b942ab42937549098b12cf8bfdf294b

# Access policy created by the idempotent-clientToken probe is unaddressable: GetAccessPolicy and DeleteAccessPolicy answer 400 instead of 200

> _Note: this issue was identified against the code base at commit `7474ebfa2b942ab42937549098b12cf8bfdf294b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
TWO net-new causes, both from the wire fixture `opensearchserverless-create-access-policy-idempotent-clienttoken`, which creates a `data` access policy, retries the create with the same `clientToken`, then reads the policy back and deletes it. After the retried create, the policy is no longer addressable: both the read and the delete of that `(type, name)` pair are answered HTTP 400, the status this model gives ONLY to `ValidationException`, for requests that break none of the operation's modeled constraints.

=== Cause 1 of 2: GetAccessPolicy of an existing data access policy answers 400 instead of 200 with accessPolicyDetail ===
AWS: Smithy: `GetAccessPolicy` input `{type: AccessPolicyType (values: data) required, name: PolicyName required, @length min 3 max 32, @pattern ^[a-z][a-z0-9-]+$}`, output `accessPolicyDetail: AccessPolicyDetail`, errors `ResourceNotFoundException` (@httpError 404, "Thrown when accessing or deleting a resource that does not exist") and `ValidationException` (@httpError 400, "Thrown when the HTTP request contains invalid input or is missing required input"). For a policy that exists, AWS answers 200 and an `accessPolicyDetail` carrying `type`, `name`, `policyVersion`, `description`, `policy` (the stored document) and the `createdDate`/`lastModifiedDate` pair; the recorded response is exactly that, for the policy the preceding `CreateAccessPolicy` created and the `clientToken` retry replayed. The policy name a request of this class carries (a lower-case name starting with a letter, 3..32 characters of letters, digits and hyphens) satisfies both of `PolicyName`'s constraints and `type` carries the enum's only value `data`, so no `ValidationException` is warranted; and if the pair named no stored policy, the required answer is `ResourceNotFoundException` at HTTP 404 whose message is `Policy with name <name> and type <type> is not found` — fixed text, with `<name>` and `<type>` taken from the request (recorded behavior; this wording is also cited in the open issue 20261109T154357Z-cloudformation-iam-opensearchserverless-...). 400 is not an answer either state permits.
Emulator: answers HTTP 400 and a body with NO `accessPolicyDetail` member at all (replay: `status: expected 200, got 400` / `$.accessPolicyDetail: missing`). 400 is this service's `ValidationException` status, so the request was refused at the boundary even though its only constrained members (`name`, `type`) satisfy every clause the model states for them. Hypothesis: the policy is absent from `access_policies` after the `clientToken`-replayed create, and the refusal is produced ahead of the handler — `src/service/stated_refusal.rs` re-reads and re-validates EVERY request in front of the operation (`StatedRefusal::refusal`, wired in `EmulatedService::override_operation`) and renders its refusal with code `ValidationException`; the handler itself (`src/ops/get_access_policy.rs`) can only answer 400 for a `type` outside `ACCESS_POLICY_TYPE_VALUES` and answers 404 for a missing record, so neither of its own exits explains this status.
Why: a client that creates a data access policy and then reads it back — the documented create/read/delete lifecycle, and what every SDK retry of an `@idempotencyToken` create leaves behind — is told its input is invalid. It cannot distinguish "my request was malformed" (retrying is pointless) from "the policy is gone" (re-create), because the only status AWS uses for the latter is 404; retry loops keyed on 4xx class and client-side validators keyed on `ValidationException` both mis-branch, and the policy the client believes it owns can be neither inspected nor confirmed.
Fix: the GetAccessPolicy request path — the boundary refusal wrapper in `src/service/stated_refusal.rs` must not refuse a request whose members satisfy the model's constraints, and the create path's state write for a replayed `clientToken` (`src/ops/create_access_policy.rs`, the `replayed_access_policy` branch) must leave the policy stored under its `(type, name)` key so the read answers from it; a pair that genuinely names no record belongs in the handler's `ResourceNotFoundException` exit at 404.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4.

=== Cause 2 of 2: DeleteAccessPolicy of that same policy answers 400 instead of an empty 200 ===
AWS: Smithy: `DeleteAccessPolicy` input `{type: AccessPolicyType (values: data) required, name: PolicyName required, @length min 3 max 32, @pattern ^[a-z][a-z0-9-]+$, clientToken: ClientToken @idempotencyToken, @length 1..512}`, `@idempotent`, output shape with no members, errors `ConflictException` (409), `ResourceNotFoundException` (@httpError 404), `ValidationException` (@httpError 400). Deleting a policy that exists is a 200 with an empty body; deleting one that does not exist is `ResourceNotFoundException` at 404 with the same `Policy with name <name> and type <type> is not found` message (fixed text; name and type from the request). The recorded response is the empty 200.
Emulator: answers HTTP 400 (replay: `status: expected 200, got 400`), again the `ValidationException` status, for a request whose `name` and `type` satisfy their constraints and whose `clientToken` is a well-formed 1..512-character token.
Why: the policy cannot be torn down. A client (or a teardown step, or a CloudFormation delete) that removes its data access policy is told the delete request is invalid, so the `(type, name)` pair is never freed and a later create of the same name cannot be reasoned about; because AWS reserves 400 for malformed input, a caller cannot treat it as "already gone" and the resource leaks from the caller's point of view.
Fix: the DeleteAccessPolicy request path — the same boundary refusal wrapper (`src/service/stated_refusal.rs`) must pass a constraint-clean delete through to `src/ops/delete_access_policy.rs`, whose own exits are the empty 200 on removal and `ResourceNotFoundException` at 404 when `remove_access_policy` finds nothing.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5.

## Evidence
Fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` (service `aoss`, trace set simparity-wire-aws-v1).

Cause 1 — step `task#4`, operation GetAccessPolicy:
  Expected (recorded AWS): HTTP 200 with
    accessPolicyDetail = {type: 'data', name: <the created policy name>, policyVersion: <the version the create minted>, description: <the description the create carried>, policy: [{Rules: [{ResourceType: 'collection', Resource: ['collection/*'], Permission: ['aoss:DescribeCollectionItems']}], Principal: [<the principal ARN the create carried>]}], createdDate: <epoch millis>, lastModifiedDate: <epoch millis>}
    (the name, description, principal, version and timestamps are this run's request/state values; the requirement is the 200 and the presence and shape of accessPolicyDetail.)
  Actual (emulator): HTTP 400 — `status: expected 200, got 400`; `$.accessPolicyDetail: missing (expected {...}, got None)`. 400 is the @httpError of this model's ValidationException; the modeled statuses for this operation are 200 (found), 404 ResourceNotFoundException (absent) and 500 InternalServerException.

Cause 2 — step `teardown#5`, operation DeleteAccessPolicy:
  Expected (recorded AWS): HTTP 200, empty body (the output shape declares no members).
  Actual (emulator): HTTP 400 — `status: expected 200, got 400`.

Both requests address the SAME `(type='data', name=<policy name>)` pair the two preceding CreateAccessPolicy calls (the second replaying the first's clientToken) reported as created, and both carry only members that satisfy every constraint the model states: `name` is 3..32 characters matching ^[a-z][a-z0-9-]+$ and `type` is the AccessPolicyType enum's only value `data`.

## Steps to Reproduce
1. Boot the emulator and point an opensearchserverless (aoss) client at it.
2. CreateAccessPolicy(type='data', name=<3..32 char lower-case name>, description='idempotent clientToken probe', policy='[{"Rules":[{"ResourceType":"collection","Resource":["collection/*"],"Permission":["aoss:DescribeCollectionItems"]}],"Principal":["arn:aws:iam::000000000000:root"]}]', clientToken=<token T>) -> 200 with accessPolicyDetail; note its policyVersion.
3. CreateAccessPolicy again with the SAME clientToken T and the same input -> 200 replaying the first call's accessPolicyDetail (idempotent retry).
4. GetAccessPolicy(type='data', name=<the same name>)
   -> EXPECTED: 200 with accessPolicyDetail carrying that name, type 'data' and the policyVersion from step 2.
   -> ACTUAL: 400, no accessPolicyDetail in the body. (If the policy were truly absent, the required answer is 404 ResourceNotFoundException `Policy with name <name> and type data is not found`.)
5. DeleteAccessPolicy(type='data', name=<the same name>)
   -> EXPECTED: 200 with an empty body.
   -> ACTUAL: 400.
6. Replay fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` to confirm: steps `task#4` and `teardown#5` must both pass.
