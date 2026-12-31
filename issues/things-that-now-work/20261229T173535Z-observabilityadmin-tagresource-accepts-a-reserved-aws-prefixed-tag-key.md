Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 996e06bdeeb5eff337d081d8de0a25baaf3742d8

# TagResource accepts a reserved aws:-prefixed tag key with 200 instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `996e06bdeeb5eff337d081d8de0a25baaf3742d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
1 cause, on observabilityadmin.

Cause 1 of 1 - TagResource does not enforce AWS's reserved `aws:` tag-key prefix: a caller-supplied key under that prefix is accepted and written instead of being refused. Failing check: observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected.

AWS: the `aws:` tag-key prefix is reserved for AWS's own system tags and cannot be set, changed or removed by a caller on any taggable AWS resource, so a tag write carrying such a key is refused for the whole request and no tag in it is applied. Smithy (services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json): TagResource input `ResourceARN` (ResourceArn, required) and `Tags` (TagMapInput, required, map length 1..50) whose key shape `TagKey` is length 1..128 with pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ — ':' is inside the character class, so an `aws:`-prefixed key is SYNTACTICALLY well formed and therefore is not caught by the modeled pattern; the refusal is a semantic rule the handler must apply. The modeled error for it is `ValidationException` (errorKind client, HTTP 400, "Indicates input validation failed. Check your request parameters and retry the request."). Recorded behavior: the call is refused with HTTP 400, error code `ValidationException` and message `Tags starting with 'aws:' are reserved for AWS use` — that message is entirely FIXED text for this error class (it names the reserved prefix, not the offending key, so it carries no value taken from the request or from state), and the resource's listed tag set is unchanged by the refused call.

Emulator: answers HTTP 200 with an empty body (`{'ResponseMetadata': {'HTTPStatusCode': 200, ...'content-length': '0'}}`) for TagResource(ResourceARN=<pipeline arn>, Tags={"aws:owner": "platform"}) on an ACTIVE telemetry pipeline, and the check fails at `_refusal(...)` with "expected the request to be refused, but it succeeded". src/ops/tag_resource.rs:171-235 performs no key inspection at all and the only refusals its state call can produce are `crate::state::TagWriteRefusal::NotFound` and `::QuotaExceeded` — there is no reserved-prefix branch anywhere on the write path, so the key is passed straight into `state::tagging::tag_resource`.

Why: a client that relies on AWS rejecting reserved keys gets a silent success here. The caller believes it set a system-namespace tag; AWS would have rejected the request and left the tag set alone. Because the key lands in state, every later read of that resource reports a tag set that could never exist on AWS (or, where a read filters the prefix back out, a write that "succeeded" is invisible), so round-trip assertions, cost-allocation/scope logic keyed on `aws:` tags, and negative tests that assert the 400 all invert against the emulator. Untag/retag flows then operate on a key AWS would never have let the caller create.

Fix: the TagResource handler's input validation (services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/tag_resource.rs) together with the shared tag-write path in src/state/tagging.rs — reject the whole request, before any mutation, when ANY submitted key begins with the reserved `aws:` prefix, mapping it to the modeled `ValidationException` (HTTP 400) with AWS's wording, and apply the same rule to every caller-facing tag write on this service (CreateTelemetryPipeline/CreateTelemetryRule `Tags`, UntagResource keys) so the rule is not operation-local. Note the related open issue 20261229T015010Z-observabilityadmin-listtagsforresource-omits-the-aws-prefixed-tag-a-telemetry.md: it concerns a READ dropping an `aws:`-prefixed key that a resource already holds (AWS-side system tagging, which must be reported verbatim) and does NOT cover this one — this cause is the caller-facing WRITE that must be refused in the first place; a fix must keep both behaviors (refuse caller writes of `aws:` keys, report system-set `aws:` keys on reads).

Traces: observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected.

## Resolution

FIXED. The tag-key namespace AWS keeps for the tags it sets itself is closed to a caller's
WRITES: `src/state/tagging.rs` now carries that rule once (`RESERVED_TAG_KEY_PREFIX`,
`is_reserved_tag_key`, `reserved_tag_key_message`, `reserved_tag_key_rejection` /
`reserved_tag_map_rejection`), and every caller-facing tag write of this service asks it before
touching the store — `TagResource`'s `Tags`, `UntagResource`'s `TagKeys`, and the `Tags` of
`CreateTelemetryRule`, `CreateTelemetryPipeline`, `CreateCentralizationRuleForOrganization`,
`CreateS3TableIntegration`, `CreateDatasetIntegration`, `CreateConnector` and
`StartThirdPartyTelemetryEnrichment`. One such key anywhere in a request refuses the WHOLE request
with the modelled `ValidationException` (HTTP 400) and the fixed sentence naming the prefix, so no
tag of it is applied and a refused create stores nothing.

The READ half is unchanged and pinned: a key of that namespace a resource HOLDS is still reported
verbatim by every reader, the rule being about who may write such a key rather than about which keys
a resource may hold (see 20261229T015010Z-observabilityadmin-listtagsforresource-omits-the-aws-prefixed-tag-a-telemetry.md).
Rows of `tests/all/success_response_projection.rs` that previously asserted a caller write of such a
key was ACCEPTED now use keys that stop short of the prefix, which is what those rows were about
(colon-rich keys surviving verbatim); the namespace itself has its own end-to-end suite row per
tagged resource kind and a state unit test over the prefix's spellings and near misses.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 21/24 passed; observabilityadmin 19/20 (95%), 1 failed.

Failing check [mismatch] observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected:
  File "check_observabilityadmin_telemetry_pipeline_reserved_aws_tag_prefix_rejected.py", line 193, in run
    got = _refusal(lambda: oa.tag_resource(ResourceARN=arn, Tags={"aws:owner": "platform"}))
  File "...", line 39, in _refusal
    raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
  AssertionError: expected the request to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '0', ...}, 'RetryAttempts': 0}}

Expected (AWS / recorded): HTTP 400, Error.Code == "ValidationException", Error.Message == "Tags starting with 'aws:' are reserved for AWS use" (fixed text; no request- or state-derived values), and ListTagsForResource afterwards still reports exactly the pre-call tag set.
Actual (emulator):        HTTP 200, empty body, the tag write accepted.

Model evidence (smithy_query, model_path services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json):
  TagResource: input ResourceARN (ResourceArn, required, len 1..1011, pattern ^arn:aws...), Tags (TagMapInput, required, len 1..50); output Unit; http POST /TagResource, success 200; errors AccessDeniedException 400, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, TooManyRequestsException 429, ValidationException 400.
  TagMapInput: map TagKey -> TagValue; TagKey len 1..128, pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ (':' permitted, so 'aws:owner' passes the modeled pattern and the reserved-prefix refusal must be handler logic).
  ValidationException: client error, httpError 400, member Message.

Code evidence:
  services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/tag_resource.rs:176-218 — the handler comments assert the centralized walk already checked presence/length/pattern, then calls store.tag_resource(...) and maps only TagWriteRefusal::NotFound and ::QuotaExceeded; no reserved-prefix check exists, and the modeled ValidationException variant (line 122) is never constructed.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Create an IAM role CloudWatch Logs may assume, then CreateTelemetryPipeline with that role as the cloudwatch_logs source and Tags={"sim2real": "<check>"}; wait until GetTelemetryPipeline reports Status ACTIVE.
3. Call TagResource(ResourceARN=<pipeline arn>, Tags={"team": "observability", "stage": "test"}) and confirm the plain keys list back.
4. Call TagResource(ResourceARN=<pipeline arn>, Tags={"aws:owner": "platform"}).
   Expected: HTTP 400 ValidationException, message "Tags starting with 'aws:' are reserved for AWS use", and the listed tag set unchanged.
   Actual: HTTP 200 with an empty body; the request is accepted.
5. Call ListTagsForResource(ResourceARN=<pipeline arn>) and observe the tag set after the write that AWS would have refused.
6. Equivalently, replay behavioral check observabilityadmin.telemetry-pipeline-reserved-aws-tag-prefix-rejected, which fails at its `_refusal(...)` assertion on step 4.
