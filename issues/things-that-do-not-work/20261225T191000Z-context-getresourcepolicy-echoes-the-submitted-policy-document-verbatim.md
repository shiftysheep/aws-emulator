Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.resource-policy-put-get-delete-round-trip
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.resource-policy-put-get-delete-round-trip|run#14|AssertionError|assert got["policy"] == _minified(sent), (
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 7da0e78829e54c4cc9a46a126432e97f1ce83d66

# context: GetResourcePolicy echoes the submitted policy document verbatim instead of AWS's canonical re-serialization (compact JSON, one-element Action collapsed)

> _Note: this issue was identified against the code base at commit `7da0e78829e54c4cc9a46a126432e97f1ce83d66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourcePolicy

## Description
Cause 1 of 1: PutResourcePolicy stores the `policy` document byte-for-byte as the client submitted it, and GetResourcePolicy serves those bytes back, so the policy a caller reads is whatever whitespace and element form the caller happened to send rather than the form AWS stores.

AWS: PutResourcePolicy/GetResourcePolicy carry `policy` as `ResourcePolicy` (Smithy: `mediaType: application/json`, `@length` 1..20480, `@pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$`) — the member is a JSON *document*, not an opaque blob, and AWS parses it on write and re-serializes it on read. Recorded behavior shows the canonical form AWS returns from GetResourcePolicy: compact JSON with no whitespace after `:` or `,` (separators `","`/`":"`), and an IAM statement element submitted as a one-element array collapsed to its bare scalar — a `Statement[].Action` of `["context:GetAgentContext"]` reads back as `"context:GetAgentContext"`. This is the same canonicalization AWS applies service-wide to attached resource policies; the check's `_minified()` helper encodes exactly that rule ("The policy as AWS stores it: compact JSON, a one-element Action list as its string"). The ARN, account, region, agent-context id and action name in the failing assertion are values of that one run filling the template — the requirement is the *form*, for any statement the request submits.

Emulator: GetResourcePolicy returns the document unchanged from the request. For the replayed check it answered `{"Version": "2012-10-17", "Statement": [{"Sid": "OwnAccountRead", "Effect": "Allow", "Principal": {"AWS": "arn:aws:iam::<account>:root"}, "Action": ["context:GetAgentContext"], "Resource": "arn:aws:context:<region>:<account>:agent-context/<ac-id>"}]}` — pretty-printed separators retained and `Action` still a one-element array — where AWS answers `{"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountRead","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"context:GetAgentContext","Resource":"arn:aws:context:<region>:<account>:agent-context/<ac-id>"}]}`. The HTTP status (200), `resourceArn` and `revisionId` all match; only the policy representation diverges.

Why: a client that reads back a policy it wrote and compares it to the document it submitted — the standard read-modify-write cycle for a resource policy, and what policy-drift detection, IaC providers and `assert got == canonical(sent)` tests all do — sees a document that is byte-identical to its own input against real AWS only by coincidence. Against AWS the read form differs structurally from the written form (array collapsed, whitespace stripped), so code written against the emulator either breaks on AWS or masks real drift: a caller that round-trips the emulator's output back into PutResourcePolicy also never exercises the collapse, and any consumer keying off `Statement[].Action` being a string gets a list instead.

Fix: belongs in the resource-policy state/representation layer shared by PutResourcePolicy and GetResourcePolicy — the policy document must be parsed and canonically re-serialized (compact separators; single-element IAM statement elements collapsed to their scalar) at the point it is stored or at the point it is serialized out, rather than being carried through as the request's raw string.

Traces: context.resource-policy-put-get-delete-round-trip. The verbatim store is visible at services/service-com-amazonaws-context-context/src/ops/put_resource_policy.rs:179 (`record.put_resource_policy(input.policy)`), which hands the request string straight to the store with no parse.

Note: an open issue 20261223T124917Z-context-getresourcepolicy-stub.md ("Implement context GetResourcePolicy: unimplemented scaffold stub") names this operation, but it is stale with respect to this replay — the operation answered 200 with a policy body, so it is implemented and this is a fidelity defect in its representation, not a missing implementation.

## Evidence
Failing check: [mismatch] context.resource-policy-put-get-delete-round-trip

AssertionError at check_context_resource_policy_put_get_delete_round_trip.py:220:
  assert got["policy"] == _minified(sent)

GetResourcePolicy returned policy:
  '{"Version": "2012-10-17", "Statement": [{"Sid": "OwnAccountRead", "Effect": "Allow", "Principal": {"AWS": "arn:aws:iam::000000000000:root"}, "Action": ["context:GetAgentContext"], "Resource": "arn:aws:context:us-west-2:000000000000:agent-context/ac-aaff349b13194b918d40d96e01c5e6f1"}]}'

Expected (AWS canonical form):
  '{"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountRead","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::000000000000:root"},"Action":"context:GetAgentContext","Resource":"arn:aws:context:us-west-2:000000000000:agent-context/ac-aaff349b13194b918d40d96e01c5e6f1"}]}'

Two representation differences, both general, neither run-specific:
  1. whitespace: emulator keeps the request's `", "`/`": "` separators; AWS serializes compactly.
  2. element form: emulator keeps `"Action": ["..."]` (one-element array); AWS collapses a one-element Action to the bare string.
The account id, region, agent-context id and action string are this run's values filling the template, not requirements.

Smithy (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json):
  GetResourcePolicy.output.policy -> ResourcePolicy, required, mediaType application/json, @length 1..20480, @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$
  PutResourcePolicy.input.policy  -> same shape, required

Status 200, resourceArn and revisionId all matched; the divergence is confined to the policy document's representation.

## Steps to Reproduce
1. Create a Glue-catalog-backed connection and an ACTIVE agent context in the context service; note its ARN (`arn:aws:context:<region>:<account>:agent-context/<id>`).
2. Submit a resource policy whose single statement has a ONE-ELEMENT `Action` array and pretty-printed JSON whitespace, e.g.
   PutResourcePolicy(resourceArn=<ac-arn>, policy=json.dumps({"Version":"2012-10-17","Statement":[{"Sid":"OwnAccountRead","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":["context:GetAgentContext"],"Resource":"<ac-arn>"}]}))
   (json.dumps' default separators insert a space after ':' and ',').
3. Call GetResourcePolicy(resourceArn=<ac-arn>) and compare `policy` to the canonical form: json.dumps(doc, separators=(",",":")) with any one-element Statement[].Action replaced by its single string.
4. Observed: the emulator returns the submitted bytes verbatim (spaced separators, Action still a list). Expected: AWS's compact re-serialization with the one-element Action collapsed to a string.
