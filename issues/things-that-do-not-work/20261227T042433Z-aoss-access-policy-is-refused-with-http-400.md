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
Issue-Commit: a804e6c077d8be42e521bc01651fd6ab2f53d1b1

# aoss access policy is refused with HTTP 400 after an idempotent clientToken replay instead of being readable and deletable

> _Note: this issue was identified against the code base at commit `a804e6c077d8be42e521bc01651fd6ab2f53d1b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
2 net-new causes, one shared fault: in the `opensearchserverless-create-access-policy-idempotent-clienttoken` fixture the two CreateAccessPolicy calls (the create and the retry carrying the SAME clientToken) are both answered 200, but EVERY subsequent request that addresses that same `(type, name)` pair is refused with HTTP 400 instead of being served. The data access policy the create reports as created is therefore neither readable nor deletable: it is an orphaned resource for the rest of the account's lifetime.

Cause 1 of 2: GetAccessPolicy of a policy that CreateAccessPolicy reported as created is answered HTTP 400 instead of 200 + accessPolicyDetail.
  AWS: GetAccessPolicy is a read of the stored `(type, name)` pair. Smithy: GetAccessPolicy input = `type` (AccessPolicyType, required, one of: data) + `name` (PolicyName, required, @length 3..32, @pattern ^[a-z][a-z0-9-]+$); output `accessPolicyDetail` (AccessPolicyDetail); modelled errors are InternalServerException (500), ResourceNotFoundException (404) and ValidationException (400, "Thrown when the HTTP request contains invalid input or is missing required input"). The recorded AWS response for this step is HTTP 200 carrying an `accessPolicyDetail` whose `type`, `name`, `policy` and `description` are exactly what the preceding CreateAccessPolicy was given, with `policyVersion`, `createdDate` and `lastModifiedDate` server-derived (the fixture asserts the first literally and treats the latter as shaped-not-asserted). A request whose `type` is the modelled enum value and whose `name` satisfies PolicyName — which is the case here, the name being a 30-character lowercase/digit/hyphen name beginning with a letter — carries no invalid input, so AWS has NO 400 to raise for it; a correct read is 200, and the only legitimate non-200 for a pair that is not stored is ResourceNotFoundException (404) with the message `Policy with name <name> and type <type> is not found` (fixed text, with the name and type taken from the request).
  Emulator: the step is answered HTTP 400 with no `accessPolicyDetail` at all (replay detail: "status: expected 200, got 400" / "$.accessPolicyDetail: missing"). 400 is the status this service reserves for ValidationException, i.e. the emulator classifies a well-formed read of a policy it had just reported as created as invalid input. Hypothesis (not stated by the model or the recording): the idempotent-replay branch of CreateAccessPolicy answers from the stored record without the request that follows it being able to address that record — either the request's `(type, name)` pair is being rejected by the pre-dispatch constraint walk the operation is served behind (`src/service/stated_refusal.rs`, which renders exactly a ValidationException/400 envelope) or by the handler's own AccessPolicyType enum check. Neither the model nor the recording states which, so the requirement filed here is the STATUS and BODY: 200 with the stored `accessPolicyDetail`.
  Why: a client that creates a data access policy and then reads it back — which is what every console flow, CloudFormation-style converger and SDK waiter does — sees a 400 ValidationException for a request it built correctly. It cannot distinguish "my request was malformed" (retry never helps, fix the input) from "the policy is not there" (404), so it reports a bogus input error to its user and abandons a policy that the create said exists.
  Fix: GetAccessPolicy's handler/validation path for an existing `(type, name)` pair — the boundary refusal must not fire for an input that satisfies PolicyName and AccessPolicyType, and the handler must answer the stored record (see Traces for the files involved).
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4. Handler: services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_access_policy.rs lines 163-204 (the enum refusal at 163-180 is the handler's only 400); pre-dispatch refusal layer: .../src/service/stated_refusal.rs lines 99-125; create path that reported the policy: .../src/ops/create_access_policy.rs lines 243-328.

Cause 2 of 2: DeleteAccessPolicy of that same policy is answered HTTP 400 instead of an empty 200.
  AWS: Smithy: DeleteAccessPolicy input = `type` (AccessPolicyType, required) + `name` (PolicyName, required, @length 3..32, @pattern ^[a-z][a-z0-9-]+$) + `clientToken` (ClientToken, @idempotencyToken, @length 1..512); output shape declares NO members, so a successful delete is HTTP 200 with an empty body; modelled errors ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ValidationException (400). The recorded AWS response for the teardown step is HTTP 200 with an empty body. As in cause 1, an input satisfying the two member constraints gives AWS nothing to raise 400 for; the only legitimate refusal for an absent pair is ResourceNotFoundException (404) worded `Policy with name <name> and type <type> is not found`, the name and type coming from the request.
  Emulator: the step is answered HTTP 400 (replay detail: "status: expected 400 -> see expected 200, got 400", i.e. "status: expected 200, got 400" with no body keys to compare because the modelled output is empty). Same 400/ValidationException classification as cause 1, on the same `(type, name)` pair, in the same fixture run.
  Why: teardown is impossible. The policy cannot be removed, so the `(type, name)` pair stays occupied — a later CreateAccessPolicy for it answers ConflictException (`Policy with name <name> and type <type> already exists`) — and any test, stack rollback or cleanup script that deletes what it created fails with an input-validation error for a correctly formed delete, leaking the resource and the account's access-policy quota slot.
  Fix: DeleteAccessPolicy's handler/validation path for an existing `(type, name)` pair — same seam as cause 1; the delete must remove the record and answer an empty 200.
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5. Handler: services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/delete_access_policy.rs lines 140-208 (enum refusal at 167-184, removal at 186-207); state removal: .../src/state.rs lines 3929-3935.

No open issue covers either cause: the three open OpenSearch Serverless issues on record concern UpdateIndex validation against a non-ACTIVE collection and two CloudFormation resource-type gaps (AWS::OpenSearchServerless::AccessPolicy never created in a CREATE_COMPLETE stack; ::CollectionGroup / ::LifecyclePolicy unregistered), none of which touches the aoss control-plane read or delete of an access policy, and the replay reported no owning issue and no blocking stub for either cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 (32 fixtures, 215 steps, 211 passed, 2 mismatched) — both mismatches in fixture `opensearchserverless-create-access-policy-idempotent-clienttoken`, service `aoss`, neither carrying a stub_path or an owned_by:

Step task#4, GetAccessPolicy, verdict=mismatch, divergence_key=service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status
  expected_status 200, actual_status 400
  detail: "status: expected 200, got 400\n$.accessPolicyDetail: missing (expected {'createdDate': '<shaped-not-asserted>', 'description': 'idempotent clientToken probe', 'lastModifiedDate': '<shaped-not-asserted>', 'name': '<policy-name>', 'policy': [{'Rules': [{'Resource': ['collection/*'], 'Permission': ['aoss:DescribeCollectionItems'], 'ResourceType': 'collection'}], 'Principal': ['arn:aws:iam::<account-id>:root']}], 'policyVersion': '{{policy_version}}', 'type': 'data'}, got None)"
  => AWS: 200 + accessPolicyDetail echoing the created policy. Emulator: 400, no accessPolicyDetail member at all. 400 is this service's ValidationException status (its only modelled 400 for this operation).

Step teardown#5, DeleteAccessPolicy, verdict=mismatch, divergence_key=service=aoss|DeleteAccessPolicy|status=200->400|keys=status
  expected_status 200, actual_status 400
  detail: "status: expected 200, got 400"
  => AWS: empty 200 (DeleteAccessPolicyResponse declares no members). Emulator: 400.

Both CreateAccessPolicy steps of the same fixture (the create and the same-clientToken retry) passed, so the emulator itself reported the policy as created and then refused every request that addressed it. Per-run values above (account id, generated policy name, policyVersion, createdDate/lastModifiedDate) are template fill, not requirements; the requirements are the 200 statuses, the presence and content of accessPolicyDetail, and — for a pair that genuinely is not stored — ResourceNotFoundException/404 worded "Policy with name <name> and type <type> is not found".

## Steps to Reproduce
1. Boot the emulator built from this checkout (aoss front door, awsJson1_0).
2. CreateAccessPolicy{type:"data", name:<a PolicyName, e.g. 30 chars matching ^[a-z][a-z0-9-]+$>, description:"idempotent clientToken probe", policy:<a one-statement data policy granting aoss:DescribeCollectionItems on collection/* to arn:aws:iam::<account>:root>, clientToken:<T>} -> 200, accessPolicyDetail returned.
3. CreateAccessPolicy with the IDENTICAL body and the SAME clientToken <T> -> 200, the same accessPolicyDetail replayed.
4. GetAccessPolicy{type:"data", name:<same name>} -> AWS answers 200 with accessPolicyDetail; the emulator answers 400 with no accessPolicyDetail (fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4).
5. DeleteAccessPolicy{type:"data", name:<same name>} -> AWS answers an empty 200; the emulator answers 400 (same fixture, step teardown#5).
6. Re-replay the whole fixture to confirm: both named steps must pass, i.e. 200 + stored accessPolicyDetail for the read and an empty 200 for the delete.
