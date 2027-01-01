Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-resiliency-policy-rto-lower-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-resiliency-policy-rto-lower-bound resiliencehub-app-version-draft-composition resiliencehub-app-version-publish
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|CreateResiliencyPolicy|2xx->2xx|$.policy.policyDescription
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Key: resiliencehub|DescribeResiliencyPolicy|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# resiliencehub response bodies diverge from the recording: omitted policyDescription, resolutionId form, 404 discriminator

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResiliencyPolicy

## Description
THREE causes, one family: the JSON documents this service serves do not agree with the recorded AWS bodies — a response member AWS always carries is omitted, a server-generated identifier is minted in a lexical class AWS does not use, and a 404 refusal body's discriminator is spelled as the bare shape name. In each cluster the HTTP status already matches the recording and exactly one key diverges, so each cause is a serialization/response-construction defect rather than a wrong decision by a handler. A fixer must close ALL THREE before submitting; each is a separate recorded step and must be re-replayed individually.

Not already filed: none of the three clusters carries a stub_path or an owned_by. Cause 3 shares a serializer with the open issue 20261228T123550Z-resiliencehub-404-resourcenotfoundexception-bodies-still-serialize-type-as, but that issue's replay keys cover only StartResourceGroupingRecommendationTask and DescribeApp; it carries NO key for the DescribeResiliencyPolicy step below, so that step is not gated by it. Cause 2's lineage of RESOLVED issues (most recently 20261220T081000Z-resiliencehub-resolveappversionresources-resolutionid-uses-an-unhyphenated-32-hex) covers nothing: the replay still reports the cluster diverging after the minter was changed.

Cause 1 of 3: CreateResiliencyPolicy's 200 omits `policy.policyDescription` when the request states no description — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#3.
  AWS: Smithy: CreateResiliencyPolicy (restJson1, POST /create-resiliency-policy, success 200) returns policy -> ResiliencyPolicy (required), whose members include policyDescription -> EntityDescription with @length min 0, max 500 — a minimum of ZERO, i.e. the empty string is a valid value of the member. Recorded behavior for presence: the recorded AWS 200 body CARRIES `policy.policyDescription` with the empty string as its value for a policy created without a description; AWS does not drop the member. (Same shape, same rule, on DescribeResiliencyPolicy / ListResiliencyPolicies, which read the stored policy back.)
  Emulator: answers 200 with `policy.policyDescription` ABSENT (replay detail: `$.policy.policyDescription: missing (expected '', got None)`), because the handler stores the member straight from the request (services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/create_resiliency_policy.rs:223, `policy_description: input.policy_description`) and a `None` serializes to nothing — unlike the neighbouring members in the same constructor, which deliberately default (dataLocationConstraint at lines 227-231, tags at line 239 "An untagged policy answers tags as an empty map, not as an absent member").
  Why: a client that reads `policy.policyDescription` unconditionally — a typed SDK field it expects present, a schema validation of the response, a UI that renders the description, a round-trip that reads a policy and sends it back — gets a missing key against the emulator where AWS gives an empty string, so the response shape differs from AWS's for the ordinary no-description case.
  Fix: the CreateResiliencyPolicy handler's ResiliencyPolicy construction (and the stored record the read paths serialize), which must default an unstated description to the empty string, exactly as it already defaults dataLocationConstraint and tags.
  Traces: resiliencehub-resiliency-policy-rto-lower-bound#task#3.

Cause 2 of 3: ResolveAppVersionResources mints a `resolutionId` whose form the recorded body's shape assertion rejects — fixture resiliencehub-app-version-draft-composition, step task#12.
  AWS: Smithy: ResolveAppVersionResources (restJson1, POST /resolve-app-version-resources, 200) returns resolutionId -> String255 (required, @length 1..255) with NO @pattern, so the model constrains only the length and the recording is the only statement of the FORM. Recorded behavior only: the harness asserts the recorded value's lexical class ('<shaped-not-asserted>' — the shape, never one run's literal id) and the emulator's value is not of that class. The exact recorded form must be read off the fixture; it is neither the 32-character unhyphenated hex a previous fix emitted nor the canonical hyphenated 8-4-4-4-12 UUID the current code emits, both of which the same assertion rejected. Hypothesis: AWS's resolution handle carries additional structure (a prefix or a wider opaque token) beyond a bare UUID.
  Emulator: answers 200 with resolutionId = a canonical hyphenated v4 UUID (replay detail: `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '7d20e9fa-af59-4fac-898d-4e7e048b9c0f')`; the literal id is one run's value, the class is the point). Status, appArn, appVersion and status all matched.
  Why: the handle is opaque but its length and character class are observable; a client that stores it in a field shaped for AWS's form, parses it, or matches it in logs or fixtures diverges from AWS while believing it succeeded.
  Fix: the resolution-handle minter in this service's state (`mint_identifier` / the resolution-handle path in services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1571-1598), not the handler — DescribeAppVersionResourcesResolutionStatus and the resolution-scoped listings read back the same value, so correcting the minter fixes every reader.
  Traces: resiliencehub-app-version-draft-composition#task#12 (cluster also hit from resiliencehub-app-version-publish#task#6).

Cause 3 of 3: DescribeResiliencyPolicy's 404 body serializes `__type` as the bare exception name — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6.
  AWS: Smithy: DescribeResiliencyPolicy (restJson1, POST /describe-resiliency-policy, success 200) models ResourceNotFoundException (errorKind client, httpError 404) whose members are message/resourceId/resourceType only — the shape declares NO `__type` member, so the body discriminator is a protocol artifact of restJson1 error serialization. Recorded behavior only for its form: the recorded AWS 404 body DOES carry `__type`, and the harness classifies its value as a shaped value the emulator's does not match, i.e. AWS does not spell it as the bare exception name. Hypothesis: restJson1 serializes the discriminator in its namespaced shape-id form (com.amazonaws.resiliencehub#ResourceNotFoundException). The rest of the refusal already matches and remains the requirement: HTTP 404 and error code ResourceNotFoundException, with the message's variable part (the requested policyArn) taken from the request.
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: a client, proxy or recorder that dispatches on the body discriminator rather than the x-amzn-errortype header sees a discriminator AWS never emits, and strict body-schema or recorded-body comparison fails.
  Fix: the shared restJson1 error serializer behind this service's error channel — the `__type` value is rendered from `OperationError::shape_name` (documented at services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/scaffolded.rs:65-69), not by the DescribeResiliencyPolicy handler, which already picks the right error class and wording.
  Traces: resiliencehub-resiliency-policy-rto-lower-bound#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up — /__admin/health answered 200 and the :40375 data listener accepts; 15 fixtures replayed, 134 steps: 104 passed, 30 mismatched, 0 errored, 0 blocked; score 77.6%; bootstrap_signal false). Three mismatch clusters, each with a single diverging key and expected_status == actual_status:

Cause 1 — divergence_key: service=resiliencehub|CreateResiliencyPolicy|status=200->200|keys=$.policy.policyDescription
  representative: fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#3; affected (1): resiliencehub-resiliency-policy-rto-lower-bound#task#3
  expected_status 200, actual_status 200; verdict mismatch
  detail: $.policy.policyDescription: missing (expected '', got None)

Cause 2 — divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  representative: fixture resiliencehub-app-version-draft-composition, step task#12; affected (2): resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6
  expected_status 200, actual_status 200; verdict mismatch
  detail: $.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '7d20e9fa-af59-4fac-898d-4e7e048b9c0f')

Cause 3 — divergence_key: service=resiliencehub|DescribeResiliencyPolicy|status=404->404|keys=$.__type
  representative: fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6; affected (1): resiliencehub-resiliency-policy-rto-lower-bound#task#6
  expected_status 404, actual_status 404; verdict mismatch
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

None of the three carries a stub_path; none carries an owned_by (the open __type issue carries keys only for StartResourceGroupingRecommendationTask and DescribeApp).

Model citations (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json):
  ResiliencyPolicy.policyDescription = EntityDescription, @length 0..500 (minimum zero: the empty string is a value of the member); CreateResiliencyPolicy / DescribeResiliencyPolicy both return policy -> ResiliencyPolicy (required).
  ResolveAppVersionResources output: appArn (required), appVersion (required), resolutionId -> String255 (required, @length 1..255, no @pattern), status -> ResourceResolutionStatusType (required).
  ResourceNotFoundException = client / httpError 404, members message/resourceId/resourceType only — no __type member; modeled on DescribeResiliencyPolicy.

Emulator source backing the diagnosis:
  src/ops/create_resiliency_policy.rs:220-240 — ResiliencyPolicy is built with `policy_description: input.policy_description` (absent stays absent) while dataLocationConstraint (227-231) and tags (237-239) are explicitly defaulted so they are always answered.
  src/state.rs:1571-1598 — `mint_identifier` returns `Uuid::new_v4().hyphenated()`, documented as the form used for app/policy/assessment id segments AND for a resource resolution's handle.
  src/scaffolded.rs:65-69 — documents that the wire `__type` comes from `OperationError::shape_name`, which is where the bare exception name originates.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus). All three steps below must be re-replayed after a fix.
2. Cause 1 — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#3: POST /create-resiliency-policy with a valid policyName, tier and policy map and NO policyDescription member. Inspect the 200 body: `policy.policyDescription` is absent, where the recorded AWS body carries it as the empty string.
3. Cause 2 — fixture resiliencehub-app-version-draft-composition, step task#12: create an application, compose its draft app version, then POST /resolve-app-version-resources with that appArn and appVersion "draft". Read `$.resolutionId` from the 200: it is a hyphenated v4 UUID, which still fails the shape the recorded response asserts for that member. Same cluster reproduces at resiliencehub-app-version-publish#task#6.
4. Cause 3 — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6: POST /describe-resiliency-policy with a policyArn no policy exists under (deleted earlier in the fixture). Observe HTTP 404 whose body contains "__type": "ResourceNotFoundException" — the status, error code and message match the recording, only the discriminator's form diverges.
5. Compare each body against the recorded AWS response for the same step: in every case exactly one key differs.
