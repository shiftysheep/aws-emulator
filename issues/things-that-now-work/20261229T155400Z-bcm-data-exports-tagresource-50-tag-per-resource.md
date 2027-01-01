Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-data-exports.tag-resource-fifty-first-export-tag-rejected bcm-data-exports.tag-resource-key-over-128-characters-rejected
Issue-Shape-Id: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Key: bcm-data-exports.tag-resource-fifty-first-export-tag-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: bcm-data-exports.tag-resource-key-over-128-characters-rejected|run#13|AssertionError|assert got == expected, f"a {len(too_long)}-character key gave {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Trace-Services: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Commit: 3270b5c251969970d629a7774d333cb45d3f781e

# bcm-data-exports TagResource: 50-tag-per-resource limit not enforced, and the key-length ValidationException message quotes the offending value

> _Note: this issue was identified against the code base at commit `3270b5c251969970d629a7774d333cb45d3f781e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Two distinct root causes in the bcm-data-exports TagResource request path. Both are grounded in failing behavioral checks and both are net-new (the two open bcm-data-exports issues — 20261124T090000Z-...gettable-forty-cost-and-usage-column-descriptions... and 20261229T145018Z-...createexport-accepts-a-destination-whose... — cover GetTable column descriptions and CreateExport destination-policy validation, neither of which is TagResource).

Cause 1 of 2: TagResource does not enforce the 50-tag-per-resource limit.
AWS: a Data Exports export holds at most 50 tags (https://docs.aws.amazon.com/cur/latest/userguide/dataexports-edit-export-tags.html). Smithy models only the request-shape bound (TagResource.ResourceTags -> ResourceTagList @length max 200, ResourceTag.Key @length 1..128, ResourceTag.Value @length 0..256) and the modeled error ValidationException (errorKind client, httpError 400); the per-resource count ceiling is a service rule, and the recorded behavior shows how it is reported: once the export already holds 50 distinct keys, a TagResource adding one further NEW key is refused with HTTP 400, error code `ValidationException` and message `The request exceeds the maximum number of tags allowed per resource.` — that message is entirely fixed text with no variable parts. The refusal is on the resulting DISTINCT-KEY COUNT only, not on the request: re-sending a key the export already holds while it is at 50 keys is accepted and overwrites that key's value, and after freeing one slot with UntagResource the identical previously-refused request is accepted. A refused request applies none of its tags.
Emulator: the 51st distinct key is accepted — TagResource answers HTTP 200 with an empty body (`{'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`) and the key is applied, so the export carries more than 50 tags. No count ceiling exists in the handler at all.
Why: a client that relies on AWS refusing the 51st key never sees the limit. Tag-management code that catches ValidationException to prune/roll back silently grows a resource past a state real AWS cannot hold, so the same program against real AWS fails at exactly the call the emulator accepted, and quota-exercising tests pass against the emulator and break in production.
Fix: TagResource's handler/validation for bcm-data-exports — after merging the request's tags into the resource's existing tag map, reject when the resulting number of DISTINCT keys exceeds 50 with a 400 ValidationException carrying the fixed message above, and make the rejection atomic (apply none of the request's tags). Keys already present must not count toward the overflow, so overwrite-at-limit stays accepted.

Cause 2 of 2: the key-length ValidationException message quotes the offending tag key value.
AWS: ResourceTag.Key is @length min 1 max 128, and ValidationException is the modeled 400. Recorded behavior shows the refusal for a 129-character key in a two-entry ResourceTags list: HTTP 400, code `ValidationException`, message `1 validation error detected: Value at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128`. Fixed text: `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts taken from the request and the model: the member path `resourceTags.<1-based index of the offending entry in ResourceTags>.member.key` and the bound `128`. Notably AWS does NOT interpolate the offending value for this member — there is no `Value '<key>' at ...` form here. The refused request applies none of its tags, and the same request with a 128-character key is accepted.
Emulator: it emits the right code and status but inserts the value: `1 validation error detected: Value 'kkkk…kkk' at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128` (the 129 'k's of the request echoed verbatim between `Value ` and ` at`).
Why: the message is part of the contract. Clients that match, log or assert on the refusal text (and any user-facing surface that renders it) see a different string than AWS produces, and echoing a caller-supplied tag key back into an error message also reflects unvalidated input into logs.
Fix: the constraint-violation message formatter used by bcm-data-exports' TagResource input validation — emit the `Value at '<path>'` form (no quoted value) for this member, keeping the member path and the modeled bound as the only interpolated parts.

## Evidence
Cause 1 — check bcm-data-exports.tag-resource-fifty-first-export-tag-rejected:
  Expected: ClientError, HTTP 400, Code 'ValidationException', Message 'The request exceeds the maximum number of tags allowed per resource.', export still listing exactly its 50 tags.
  Actual:   {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}} — AssertionError: the call was expected to be refused but returned ... (the 51st key was applied).

Cause 2 — check bcm-data-exports.tag-resource-key-over-128-characters-rejected:
  Expected: ('ValidationException', "1 validation error detected: Value at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128", 400)
  Actual:   ('ValidationException', "1 validation error detected: Value 'kkkkkkkk…kkk' at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128", 400)
  (status and code match; the message differs only by the interpolated 129-character key.)

Smithy (com.amazonaws.bcmdataexports): TagResource input {ResourceArn required, ResourceTags required -> ResourceTagList @length 0..200}; ResourceTag.Key required @length 1..128; ResourceTag.Value required @length 0..256; errors include ValidationException (client, httpError 400).

## Steps to Reproduce
Cause 1:
1. CreateExport with one ResourceTag, then TagResource with 49 further distinct keys so the export holds exactly 50.
2. TagResource(ResourceArn=<export arn>, ResourceTags=[{'Key':'cc-50','Value':'unit-50'}]).
   Expect 400 ValidationException 'The request exceeds the maximum number of tags allowed per resource.'; the emulator returns 200 and applies the key.
3. Sanity neighbours that must keep working: re-sending an EXISTING key while at 50 is accepted and overwrites its value; after UntagResource of one key the previously refused TagResource is accepted.

Cause 2:
1. CreateExport with one ResourceTag.
2. TagResource(ResourceArn=<export arn>, ResourceTags=[{'Key':'region-team','Value':'west'}, {'Key':'k'*129,'Value':'over'}]).
   Compare the ValidationException Message against "1 validation error detected: Value at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128"; the emulator inserts "Value '<the 129-char key>' at ...".
3. Confirm the refused request applied no tag, and that the same request with a 128-character key is accepted.
