Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-event-metadata-and-session-length-limits
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-event-metadata-and-session-length-limits opensearchmemory-space-and-record-input-bounds opensearchmemory-untag-tag-key-length-bounds
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|CreateEvent|4xx->4xx|$.message
Issue-Key: opensearchmemory|ListTagsForResource|4xx->4xx|$.message
Issue-Key: opensearchmemory|UntagResource|4xx->4xx|$.message
Issue-Key: opensearchmemory|DeleteMemory|4xx->4xx|$.message
Issue-Key: opensearchmemory|DeleteMemory|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: a9e14594c1af6fe140d7787f42d814aac73ddc35

# Validation messages render per-member instead of the whole constrained value, and DeleteMemory not-found answers 404

> _Note: this issue was identified against the code base at commit `a9e14594c1af6fe140d7787f42d814aac73ddc35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent, ListTagsForResource, UntagResource, DeleteMemory

## Description
FOUR net-new causes in the opensearchmemory emulator (service token `opensearchmemory`). A fixer must close ALL FOUR before submitting. None is owned by an open issue: 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md covers the SPACE plane's GetSpace/DeleteSpace/CreateSpace refusals, 20261219T111638Z-opensearchmemory-deleteevent-not-found-refusal-answers-http-404-instead.md covers DeleteEvent only, and 20261218T040850Z-opensearchmemory-batchgetevent-duplicate-eventids-refusal-uses-the-generic-constraint.md covers BatchGetEvent's uniqueness sentence only — none of them carries a replay key for the four steps below.

Causes 1-3 share one root fault: the emulator's constraint-violation renderer reports the FIRST failing leaf member it reaches (naming the path of that leaf, e.g. 'metadata.label' or 'tagKeys.1.member', and quoting only the single constraint it tripped), where the service reports the CONSTRAINED CONTAINER member (naming 'metadata' / 'tagKeys' / 'resourceArn') and lists that target's FULL constraint set in brackets. Cause 4 is the memory plane's not-found refusal.

Cause 1 of 4 — CreateEvent metadata map-value violation names the individual map entry instead of the `metadata` member, and omits the map-value constraint set (CreateEvent, and any operation taking MetadataMap).
AWS: Smithy: CreateEventInput.metadata targets MetadataMap (@length min 0 max 15); MetadataMap's value targets MetadataValue with @length min 0 max 256 and @pattern ^[a-zA-Z0-9\s._:\/=+@-]*$; CreateEvent models ValidationException (errorKind client, httpError 400). Recorded behavior: a 400 ValidationException whose message is "1 validation error detected: Value at 'metadata' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [a-zA-Z0-9\s._:\/=+@-]*, Member must not be null]". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Map value must satisfy constraint: [", the four bracketed clauses and the closing "]". The only variable part is the input member path — here the container member name `metadata` (the offending key is NOT interpolated, and the oversize value is NOT echoed); the bracketed numbers/pattern are the MetadataValue constraints from the model.
Emulator: status 400 and class ValidationException are right, but the message is "1 validation error detected: Value at 'metadata.label' failed to satisfy constraint: Member must have length less than or equal to 256" — it appends the offending map KEY to the path and quotes only the single tripped constraint instead of the map-value constraint list.
Why: a client that parses the validation message to decide WHICH input member to fix is pointed at a synthetic path ('metadata.<key>') that is not a modeled member, and is never shown the pattern/min-length rules the same value must also satisfy, so it can retry with a value that trips the next rule.
Fix: the service's shared request-validation message renderer (the constraint-violation formatter used by the generated input validators), not CreateEvent's handler — the handler already rejects with the right status and error class.
Traces: opensearchmemory-event-metadata-and-session-length-limits#task#5.

Cause 2 of 4 — the resourceArn pattern quoted in the ListTagsForResource refusal is the emulator's single-namespace regex instead of the service's two-namespace one (ListTagsForResource, and every SpaceArn-taking operation whose arn is rejected).
AWS: Smithy: ListTagsForResourceRequest.resourceArn targets SpaceArn (@length 1..2048, @pattern ^arn:aws:osm:[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}$); ValidationException httpError 400. Recorded behavior: the live service's refusal quotes a WIDER pattern than the published model — "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:(ocm|osm):[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}" (recorded behavior only for the `(ocm|osm)` alternation, which the on-disk model does not carry). Fixed text: everything except the single-quoted arn, which is the request's resourceArn value. Hypothesis: the service accepts both the legacy `ocm` and current `osm` arn namespaces and renders that live pattern, while the emulator renders the model's narrowed copy.
Emulator: identical status, class and sentence shape, but the quoted pattern is "arn:aws:osm:[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}" — the `(ocm|osm)` alternation is missing.
Why: the message is the only place a caller learns the accepted arn form, so a client repairing an arn from this text concludes an `arn:aws:ocm:...` space arn is invalid; if the emulator also REJECTS ocm-namespace arns it diverges in acceptance too, not just in wording.
Fix: the SpaceArn pattern used for resourceArn validation (and the pattern string the refusal renders) in the service's input validation for the tagging operations.
Traces: opensearchmemory-space-and-record-input-bounds#task#5.

Cause 3 of 4 — UntagResource tagKeys violation names the list element path instead of `tagKeys`, quotes the bare element instead of the bracketed list, and omits the member constraint set (UntagResource, and any TagKeyList input).
AWS: Smithy: UntagResourceRequest.tagKeys is @required and targets TagKeyList (@length max 200) whose member targets TagKey (@length min 1 max 128); ValidationException httpError 400. Recorded behavior: a 400 ValidationException with "1 validation error detected: Value '[<tagKey>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must not be null]". Fixed text: "1 validation error detected: Value '[", "]' at '", "' failed to satisfy constraint: Member must satisfy constraint: [" plus the three bracketed clauses and "]"; the variable parts are the rendered LIST of submitted tag keys (square-bracketed, comma-separated) and the member path `tagKeys`.
Emulator: "1 validation error detected: Value '<tagKey>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — the offending element alone (no brackets), an element-indexed path, and one constraint instead of the TagKey constraint set.
Why: same client impact as Cause 1 — the member path reported is not a modeled member, and the remaining TagKey rules (min length, non-null) are hidden, so a caller cannot repair the request from the message in one round trip.
Fix: the same shared constraint-violation renderer as Cause 1, in its list-member branch.
Traces: opensearchmemory-untag-tag-key-length-bounds#task#6 (the same divergence recurs at task#7 of that fixture).

Cause 4 of 4 — DeleteMemory's memory-not-found refusal answers HTTP 404 with an emulator-authored message where the recorded awsJson1_0 refusal is 400 with the id-bearing sentence (DeleteMemory, and any memory-plane delete for an unknown memoryId).
AWS: Smithy: DeleteMemoryInput.memoryId is @required (@length 1..128); DeleteMemory models both ResourceNotFoundException (errorKind client, httpError 404) and ValidationException (errorKind client, httpError 400). Recorded behavior: the refusal for a memoryId that does not exist in the space is answered with HTTP status 400 and message "No memory record <memoryId> in <spaceId>" — fixed text "No memory record " and " in ", with the request's memoryId and spaceId as the only variable parts.
Emulator: HTTP 404 with message "No memory record with the requested id exists in the space." — neither id is interpolated, and the status is the modeled httpError rather than the recorded one.
Why: a client branching on HTTP status sees 404 where the recorded service answers 400, so retry/classification logic keyed on the status class takes the wrong branch; and because neither the memoryId nor the spaceId appears in the message, a caller deleting many records cannot tell from the refusal WHICH id was unknown.
Fix: the DeleteMemory handler's not-found path and the memory-not-found refusal builder in the service's memory state module — it must carry the request's memoryId and spaceId into the message and answer with the status the corpus records for this refusal class (the same status question the open space-plane issue 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md raises for GetSpace/DeleteSpace; this cause is the memory plane's, and is not covered there).
Traces: opensearchmemory-space-and-record-input-bounds#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health answered 200; 138 steps, 69 passed).

Cause 1 — fixture opensearchmemory-event-metadata-and-session-length-limits, step task#5, operation CreateEvent, verdict mismatch, status 400 -> 400:
  $.message: value_mismatch
    expected: "1 validation error detected: Value at 'metadata' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [a-zA-Z0-9\\s._:\\/=+@-]*, Member must not be null]"
    actual:   "1 validation error detected: Value at 'metadata.label' failed to satisfy constraint: Member must have length less than or equal to 256"
  'label' is the metadata key this run submitted; the required message does not interpolate it at all.

Cause 2 — fixture opensearchmemory-space-and-record-input-bounds, step task#5, operation ListTagsForResource, verdict mismatch, status 400 -> 400:
  $.message: value_mismatch
    expected: "1 validation error detected: Value 'arn:aws:osm:us-west-2:000000000000:space/sp-gggggggggggg' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:(ocm|osm):[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}"
    actual:   "1 validation error detected: Value 'arn:aws:osm:us-west-2:000000000000:space/sp-gggggggggggg' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:osm:[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}"
  The only textual difference is `(ocm|osm)` vs `osm`. The quoted arn is this run's request value, not fixed text.

Cause 3 — fixture opensearchmemory-untag-tag-key-length-bounds, step task#6 (recurs at task#7), operation UntagResource, verdict mismatch, status 400 -> 400:
  $.message: value_mismatch
    expected: "1 validation error detected: Value '[tagkey-xxxx...y]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must not be null]"
    actual:   "1 validation error detected: Value 'tagkey-xxxx...y' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"
  The 129-character tag key is this run's value; the requirement is the square-bracketed list rendering, the 'tagKeys' path and the three-clause constraint set.

Cause 4 — fixture opensearchmemory-space-and-record-input-bounds, step task#9, operation DeleteMemory, verdict mismatch, status 400 -> 404:
  status: expected 400, got 404
  $.message: value_mismatch
    expected: 'No memory record <memoryId> in <spaceId>' (this run: 'No memory record qqqq...qqq in sp-000000000001')
    actual:   'No memory record with the requested id exists in the space.'
  The long memoryId and sp-000000000001 are this run's request values filling the template, not part of it.

## Steps to Reproduce
1. CreateSpace with a memory strategy and poll GetSpace until ACTIVE.
2. CreateEvent(spaceId, actorId, payload, metadata={'label': <257-character value>}) — Cause 1: the 400 ValidationException message names 'metadata.label' with a single constraint instead of 'metadata' with the bracketed map-value constraint set.
3. ListTagsForResource(resourceArn='arn:aws:osm:<region>:<account>:space/sp-gggggggggggg') with a non-hex space suffix — Cause 2: the refusal quotes the pattern 'arn:aws:osm:...' instead of 'arn:aws:(ocm|osm):...'.
4. UntagResource(resourceArn=<valid space arn>, tagKeys=[<valid key>, <129-character key>]) — Cause 3: the refusal quotes the bare offending key at path 'tagKeys.1.member' with one constraint instead of the bracketed key list at 'tagKeys' with the TagKey constraint set.
5. DeleteMemory(spaceId=<the space>, memoryId=<an id that was never created>) — Cause 4: the emulator answers HTTP 404 with 'No memory record with the requested id exists in the space.' instead of HTTP 400 with 'No memory record <memoryId> in <spaceId>'.
