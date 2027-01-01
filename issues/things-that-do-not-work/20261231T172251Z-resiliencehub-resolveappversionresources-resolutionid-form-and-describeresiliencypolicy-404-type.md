Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish resiliencehub-resiliency-policy-rto-lower-bound
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Key: resiliencehub|DescribeResiliencyPolicy|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: 177ca5d0607a255c1078b5255a118d7d9a3f10d6

# resiliencehub ResolveAppVersionResources resolutionId form and DescribeResiliencyPolicy 404 __type discriminator still diverge from the recording

> _Note: this issue was identified against the code base at commit `177ca5d0607a255c1078b5255a118d7d9a3f10d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
TWO causes, one family: the JSON response documents this service serves do not agree with the recorded AWS bodies for the same step. In each cluster the HTTP status already equals the recorded status and exactly ONE key diverges, so each cause is a response-construction / serialization defect rather than a wrong refusal decision by a handler. A fixer must close BOTH causes below before submitting, and must re-replay BOTH recorded steps (they are separate steps on separate operations).

Not already filed: neither cluster carries a stub_path and neither carries an owned_by. Cause 2 shares the error serializer with the OPEN issue 20261228T123550Z-resiliencehub-404-resourcenotfoundexception-bodies-still-serialize-type-as, but that issue's replay keys cover only StartResourceGroupingRecommendationTask and DescribeApp — it carries NO key for the DescribeResiliencyPolicy step below, which is why the replay still reports this cluster as unowned. Both causes also have a lineage of RESOLVED issues (most recently 20261230T095157Z-resiliencehub-response-bodies-diverge-from-the-recording-omitted, and for the resolutionId minter 20261220T081000Z-resiliencehub-resolveappversionresources-resolutionid-uses-an-unhyphenated-32-hex); a resolved issue covers nothing, and the replay reports both clusters still diverging after those fixes landed.

Cause 1 of 2: ResolveAppVersionResources mints a `resolutionId` in a lexical class the recorded body's shape assertion rejects — fixture resiliencehub-app-version-draft-composition, step task#12.
  AWS: Smithy: ResolveAppVersionResources (restJson1, POST /resolve-app-version-resources, success 200) returns appArn (required, Arn), appVersion (required, EntityVersion), status (required, ResourceResolutionStatusType) and resolutionId -> String255 (required, @length 1..255, NO @pattern). The model therefore constrains only the LENGTH of the handle, so the recording is the only statement of its FORM. Recorded behavior only: the harness asserts the recorded value's lexical class ('<shaped-not-asserted>', i.e. the shape rather than any one run's literal id) and the emulator's value is not of that class. The form must be read off the fixture; it is neither the 32-character unhyphenated hex an earlier fix emitted nor the canonical hyphenated 8-4-4-4-12 UUID the current code emits — the same assertion rejected both. Hypothesis: AWS's resolution handle carries structure beyond a bare UUID (a prefix or a wider opaque token). Everything else in the 200 — appArn, appVersion and status — already matches the recording.
  Emulator: answers 200 with resolutionId = a canonical hyphenated v4 UUID (replay detail: `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'da5f0cc4-08ef-4678-9337-a821656d9f7b')`; the literal id is one run's value and is NOT a requirement — the class it belongs to is the point).
  Why: the handle is opaque, but its length and character class are observable. A client that stores the resolution handle in a field shaped for AWS's form, parses or validates it, correlates it across DescribeAppVersionResourcesResolutionStatus and the resolution-scoped listings, or matches it in logs and recorded fixtures, diverges from AWS while believing the call succeeded.
  Fix: the resolution-handle minter in this service's state, not the ResolveAppVersionResources handler — DescribeAppVersionResourcesResolutionStatus and the resolution-scoped listings read the same stored value back, so correcting the minter (or giving the resolution handle its own minter, distinct from the ARN id-segment one) fixes every reader at once. See Traces for the file and line.
  Traces: resiliencehub-app-version-draft-composition#task#12 (same cluster also hit at resiliencehub-app-version-publish#task#6). Source: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1588-1616 — `mint_identifier` returns `Uuid::new_v4().hyphenated().to_string()` and its doc comment states a resolution's handle is minted here too, "spelled the same way" as an ARN id segment.

Cause 2 of 2: DescribeResiliencyPolicy's 404 refusal body serializes the `__type` discriminator as the bare exception name — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6.
  AWS: Smithy: DescribeResiliencyPolicy (restJson1, POST /describe-resiliency-policy, success 200) models ResourceNotFoundException (errorKind client, httpError 404) whose members are message (String500), resourceId and resourceType only — the shape declares NO `__type` member, so the body discriminator is a protocol artifact of restJson1 error serialization, not a modeled field. Recorded behavior only for its form: the recorded AWS 404 body DOES carry `__type`, and the harness classifies its value as a shaped value the emulator's does not match — i.e. AWS does not spell it as the bare exception name. Hypothesis: restJson1 serializes the discriminator in its namespaced shape-id form (`com.amazonaws.resiliencehub#ResourceNotFoundException`). The rest of the refusal already matches the recording and remains the requirement: HTTP 404, error code ResourceNotFoundException, and the not-found message whose variable part (the requested policyArn) is taken from the request while its surrounding text is fixed.
  Emulator: answers 404 with `$.__type` = "ResourceNotFoundException" (replay detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
  Why: a client, proxy or recorder that dispatches on the body discriminator rather than on the `x-amzn-errortype` header sees a discriminator in a form AWS does not emit, so error dispatch keyed on the namespaced discriminator does not recognise the exception at all, and strict body-schema validation or byte-level comparison against a recorded AWS error body fails.
  Fix: the shared restJson1 error serializer behind this service's error channel — the `__type` value is rendered from `OperationError::shape_name`, not by the DescribeResiliencyPolicy handler, which already picks the right error class, status and wording.
  Traces: resiliencehub-resiliency-policy-rto-lower-bound#task#6. Source: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/scaffolded.rs:65-69 — documents that the wire `__type` / `<Code>` comes from `OperationError::shape_name`.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (bootstrap_signal false; emulator up — /__admin/health answered 200 and the :32905 data listener accepts; 15 fixtures replayed, 134 steps: 105 passed, 29 mismatched, 0 errored, 0 blocked; score 78.4%). Nine mismatch clusters were reported; seven carry an owned_by and are excluded. The two unowned clusters, each with a single diverging key and expected_status == actual_status, are:

Cause 1 — divergence_key: service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId
  representative: fixture resiliencehub-app-version-draft-composition, step task#12
  affected (2): resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6
  expected_status 200, actual_status 200; verdict mismatch
  detail: $.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got 'da5f0cc4-08ef-4678-9337-a821656d9f7b')
  stub_path: (none); owned_by: (none)

Cause 2 — divergence_key: service=resiliencehub|DescribeResiliencyPolicy|status=404->404|keys=$.__type
  representative: fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6
  affected (1): resiliencehub-resiliency-policy-rto-lower-bound#task#6
  expected_status 404, actual_status 404; verdict mismatch
  detail: $.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  stub_path: (none); owned_by: (none)

In both clusters the reported key is the ONLY diverging key, so the status, and (for cause 2) the error code and message, agree with the recording.

Model citations (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json, via smithy_query query=operation):
  ResolveAppVersionResources output = appArn (required, Arn), appVersion (required, EntityVersion ^\\S{1,50}$), resolutionId -> String255 (required, @length 1..255, no @pattern), status -> ResourceResolutionStatusType (required); http POST /resolve-app-version-resources, code 200.
  DescribeResiliencyPolicy: input policyArn (required, Arn); output policy -> ResiliencyPolicy (required); errors include ResourceNotFoundException (client, httpError 404); http POST /describe-resiliency-policy, code 200. ResourceNotFoundException members: message/resourceId/resourceType — no __type member.

Emulator source backing the diagnosis:
  src/state.rs:1588-1616 — `mint_identifier` returns a canonical hyphenated v4 UUID; its documentation states the handle for a resource resolution is minted by the same function as ARN id segments.
  src/scaffolded.rs:65-69 — the wire `__type` / `<Code>` is rendered from `OperationError::shape_name` by the shared runtime, which is where the bare exception name originates.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus). Both steps below must be re-replayed after a fix; they are separate recorded steps on separate operations.
2. Cause 1 — fixture resiliencehub-app-version-draft-composition, step task#12: POST /create-app, compose the draft app version (create app components and resources), then POST /resolve-app-version-resources with that appArn and appVersion "draft". Read `$.resolutionId` from the 200 body: it is a canonical hyphenated 8-4-4-4-12 UUID, which fails the lexical class the recorded AWS response asserts for that member (appArn, appVersion and status all match). The same cluster reproduces at resiliencehub-app-version-publish#task#6.
3. Cause 2 — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#6: POST /describe-resiliency-policy with a policyArn no policy exists under (created and deleted earlier in the fixture). Observe HTTP 404 whose body contains "__type": "ResourceNotFoundException"; the status, error code and message agree with the recording, only the discriminator's form diverges.
4. Compare each body against the recorded AWS response for the same step: in both cases exactly one key differs.
