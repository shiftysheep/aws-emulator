Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-default-environments-and-tags
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-default-environments-and-tags amplifygen3-app-tag-untag-and-list amplifygen3-app-tag-merge-and-untag amplifygen3-environment-variables-and-app-tags
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|ListTagsForResource|2xx->2xx|$.Tags.stage
Issue-Key: amplifygen3|ListTagsForResource|2xx->2xx|$.Tags.team
Issue-Key: amplifygen3|ListTagsForResource|4xx->4xx|$.message
Issue-Key: amplifygen3|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: amplifygen3|ListTagsForResource|2xx->2xx|$.Tags.owner
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 7b91d685d4433a9e4edd80eabb0862fcc68ef913

# amplifygen3 ListTagsForResource tagging surface diverges: stale create-time tag map and an emulator-authored 404

> _Note: this issue was identified against the code base at commit `7b91d685d4433a9e4edd80eabb0862fcc68ef913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
This issue bundles FIVE causes, all on amplifygen3 `ListTagsForResource`. Four are the same fault in the tag state the operation reads; the fifth is the wording of its 404. A fixer must close all five before submitting.

Shared root: `ListTagsForResource` reads `ComAmazonawsAmplifygen3OmegaState::resource_tags` (services/service-com-amazonaws-amplifygen3-omega/src/state.rs), whose own doc says it reports only "the tags `CreateApp` and `CreateEnvironment` stored". There is no write path into that map after create: `TagResource` and `UntagResource` are still unmodified scaffolds answering HTTP 501, so the map can never be anything but the resource's create-time tag set. On AWS the tag set is live, mutable state shared by all three tagging operations.

NOTE: the open issue `20261222T124330Z-amplifygen3-listtagsforresource-stub.md` ("Implement amplifygen3 ListTagsForResource: unimplemented scaffold stub") does NOT cover these: that issue is stale — the handler is now implemented and answers 200, and the replay reports no stub for these steps. The open issue `20261221T041734Z-...-identity-provider-config-refusals-use-emulator-authored.md` describes the same class of defect as Cause 5 but for a different operation and message helper, so it does not cover it either.

Cause 1 of 5: ListTagsForResource reports the wrong tag set for a resource created with default environments.
  AWS: Smithy: ListTagsForResource GET /tags/{resourceArn}, output `Tags` (TagMap) @required, "The tags for the resource"; TagMap key @length 1..128 @pattern ^[a-zA-Z0-9 _\.:\/=+\-@]+$, value @length 0..256. The model does not say which tags a resource carries, so for the tag set itself this is recorded behavior only: the recording shows the resource carrying the tag key `stage`, and NOT carrying the key `team`.
  Emulator: answers 200 but omits the expected key entirely (`$.Tags.stage: missing`) while serving an extra key the recording does not carry (`$.Tags.team: extra`). So the map it returns is neither a subset nor a superset of the real one — it is a different resource's/different moment's map.
  Why: a client that reads tags to drive cost allocation, environment routing or policy decisions reads a key that was never set and fails to read the key that was. Because the extra key is served with a plausible value, the client cannot detect the substitution; it acts on tags that do not exist on the resource.
  Fix: the state that backs the tagging surface — `resource_tags` in services/service-com-amazonaws-amplifygen3-omega/src/state.rs — and the create paths that seed it, which must record a resource's tags per resource (app ARN vs environment ARN) rather than letting one resource's create-time map answer for another's ARN. Hypothesis: the default environments a create provisions do not get their own tag map, so the lookup resolves the ARN to the app's create-time tags.
  Traces: amplifygen3-app-default-environments-and-tags#task#11.

Cause 2 of 5: tags written after create are never visible, so ListTagsForResource under-reports a multi-key tag set.
  AWS: Smithy: TagResource POST /tags/{resourceArn} @idempotent, input `Tags` (TagMap) @required, doc "Adds tags to an Amplify resource" — ADDS, i.e. it merges into the resource's existing tag set; ListTagsForResource then reports the merged set. Recorded behavior: after the tag writes, the resource carries both `owner` and `stage`.
  Emulator: answers 200 with both keys absent (`$.Tags.owner: missing`, `$.Tags.stage: missing`) — the tag writes landed nowhere, because `TagResource` is a 501 scaffold (services/service-com-amazonaws-amplifygen3-omega/src/ops/tag_resource.rs) and `resource_tags` is write-only at create time.
  Why: a client tags a resource, gets no error it can act on for the read, and then reads an empty/short tag map back — tagging appears to silently not persist. Any read-after-write assertion on tags fails.
  Fix: implement the tag write path (`TagResource`'s handler) to merge into the resource's tag map in state, and make `resource_tags` the single live tag state all three tagging operations share.
  Traces: amplifygen3-app-tag-merge-and-untag#task#6 (cluster also covers amplifygen3-app-tag-merge-and-untag#task#8, amplifygen3-app-tag-untag-and-list#task#5).

Cause 3 of 5: a tag overwritten by a later TagResource is not reported at all.
  AWS: Smithy: TagResource @idempotent, `Tags` @required — re-tagging an existing key REPLACES that key's value, and ListTagsForResource reports the new value. Recorded behavior: the resource carries `stage` with the later-written value.
  Emulator: answers 200 with `$.Tags.stage: missing` — neither the earlier nor the later value is present, since no tag write ever reaches state.
  Why: a client that updates a tag value (e.g. promoting an environment between stages) reads back a map with the key gone, so it cannot distinguish "never tagged" from "tagged and updated".
  Fix: same component as Cause 2 — the tag write path and the tag map in state; an existing key must be replaced, not dropped.
  Traces: amplifygen3-app-tag-merge-and-untag#task#10 (cluster also covers amplifygen3-app-tag-merge-and-untag#task#13, amplifygen3-app-tag-untag-and-list#task#7, amplifygen3-app-tag-untag-and-list#task#9).

Cause 4 of 5: a tag added to an app alongside environment-variable writes is not reported.
  AWS: Smithy: TagResource/ListTagsForResource as above; recorded behavior shows the app carrying the key `team` after it is tagged.
  Emulator: answers 200 with `$.Tags.team: missing`.
  Why: same as Cause 2 — tagging a resource does not survive to the read, so clients see tag writes vanish. This cause is listed separately because it exercises the APP ARN on a fixture whose tag writes are interleaved with environment-variable writes, and so must be re-replayed on its own to confirm the fix.
  Fix: same component as Cause 2 — the tag write path and the tag map in state.
  Traces: amplifygen3-environment-variables-and-app-tags#task#14.

Cause 5 of 5: the 404 for an unknown resource ARN uses an emulator-authored sentence instead of AWS's fixed message.
  AWS: Smithy: ListTagsForResource error `ResourceNotFoundException` @httpError 404, doc "The requested resource was not found", member `message` @required ("A message that describes the error"). The model does not fix the text, so the text is recorded behavior: AWS answers HTTP 404, error code `ResourceNotFoundException`, message `Resource was not found`. That message is ENTIRELY fixed text — it has NO variable parts: it names no ARN, no resource class and no account, so nothing in it is taken from the request or from emulator state.
  Emulator: answers HTTP 404 with error code `ResourceNotFoundException` — status and code are right — but the message is `Resource with ARN '<resourceArn>' not found`, built by `resource_not_found_message` in services/service-com-amazonaws-amplifygen3-omega/src/state.rs, which interpolates the request's `resourceArn`. The replay also reports `$headers.x-amzn-errortype: shape_mismatch` against the recorded header, i.e. the emulator's error-type header does not match the recorded header's shape.
  Why: clients and SDK error-mapping layers that match on AWS's message text do not match this sentence, so a not-found is surfaced as an unrecognised failure; and interpolating the caller's ARN leaks a request value into a message AWS keeps constant, which makes the emulator's 404s non-comparable with AWS's.
  Fix: the 404 message helper and ListTagsForResource's error construction — `resource_not_found_message` must return AWS's fixed text for this error class rather than an ARN-interpolated sentence, and the `x-amzn-errortype` header the error serializer emits must match AWS's shape.
  Traces: amplifygen3-app-default-environments-and-tags#task#16 (cluster also covers amplifygen3-app-tag-untag-and-list#task#11, amplifygen3-app-tag-untag-and-list#task#14).

## Evidence
Replay of trace set simparity-wire-aws-v1 (48 fixtures, 579 steps, 370 passed, score 63.9%). Five net-new divergence clusters, all service=amplifygen3, operation=ListTagsForResource, none carrying stub_path or owned_by:

Cause 1 — amplifygen3-app-default-environments-and-tags#task#11, verdict mismatch, expected 200 / actual 200:
  $.Tags.stage: missing (expected 'probe', got None)
  $.Tags.team: extra (expected None, got 'web')

Cause 2 — amplifygen3-app-tag-merge-and-untag#task#6, verdict mismatch, expected 200 / actual 200 (affected_count 3: +#task#8, amplifygen3-app-tag-untag-and-list#task#5):
  $.Tags.owner: missing (expected 'probe', got None)
  $.Tags.stage: missing (expected 'blue', got None)

Cause 3 — amplifygen3-app-tag-merge-and-untag#task#10, verdict mismatch, expected 200 / actual 200 (affected_count 4: +#task#13, amplifygen3-app-tag-untag-and-list#task#7 and #task#9):
  $.Tags.stage: missing (expected 'green', got None)

Cause 4 — amplifygen3-environment-variables-and-app-tags#task#14, verdict mismatch, expected 200 / actual 200:
  $.Tags.team: missing (expected 'web', got None)

Cause 5 — amplifygen3-app-default-environments-and-tags#task#16, verdict mismatch, expected 404 / actual 404 (affected_count 3: +amplifygen3-app-tag-untag-and-list#task#11 and #task#14):
  $.message: value_mismatch (expected 'Resource was not found', got "Resource with ARN 'arn:aws:amplifygen3:us-west-2:000000000000:app/sim2real-probe-ag3-envs-77b96a5b' not found")
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
(the quoted ARN is one run's value filling the emulator's template; the requirement is that the message carry no such variable part at all)

Code evidence:
- services/service-com-amazonaws-amplifygen3-omega/src/ops/list_tags_for_resource.rs:151-159 — reads `store.resource_tags(&input.resource_arn)`, and on miss returns `not_found(crate::state::resource_not_found_message(&input.resource_arn))`.
- services/service-com-amazonaws-amplifygen3-omega/src/state.rs:291-312 — `resource_tags` returns the create-time `App::tags` / `Environment::tags` map; nothing else writes it.
- services/service-com-amazonaws-amplifygen3-omega/src/state.rs:1025-1027 — `resource_not_found_message` = `format!("Resource with ARN '{resource_arn}' not found")`.
- services/service-com-amazonaws-amplifygen3-omega/src/ops/tag_resource.rs:158 and src/ops/untag_resource.rs:4 — both still `SCAFFOLDED, NOT IMPLEMENTED` / `Scaffolded::not_implemented`, so no tag write reaches state.

Smithy (services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json): ListTagsForResource GET /tags/{resourceArn}, @readonly, output Tags (TagMap) @required, errors incl. ResourceNotFoundException @httpError 404; TagResource POST /tags/{resourceArn} @idempotent, input Tags (TagMap) @required, doc "Adds tags to an Amplify resource"; UntagResource DELETE /tags/{resourceArn} @idempotent, input TagKeys @length 1..50 bound @httpQuery tagKeys; ResourceNotFoundException.message String @required.

## Steps to Reproduce
1. Boot the amplifygen3 emulator from this checkout.
2. Replay amplifygen3-app-default-environments-and-tags and stop at task#11: CreateApp with default environments, then ListTagsForResource on the resource's ARN. Observe 200 whose Tags omits the `stage` key the recording carries and adds a `team` key it does not (Cause 1).
3. Continue that fixture to task#16: ListTagsForResource on an ARN the store holds no resource under. Observe 404 ResourceNotFoundException whose message is "Resource with ARN '<arn>' not found" instead of AWS's fixed "Resource was not found", and an x-amzn-errortype header that does not match the recorded shape (Cause 5).
4. Replay amplifygen3-app-tag-merge-and-untag: TagResource the app with owner+stage, then ListTagsForResource at task#6 — observe 200 with both keys absent (Cause 2); re-tag `stage` with a new value and ListTagsForResource at task#10 — observe 200 with `stage` still absent (Cause 3). The TagResource calls themselves answer 501.
5. Replay amplifygen3-environment-variables-and-app-tags to task#14: tag the app with `team`, then ListTagsForResource — observe 200 with `team` absent (Cause 4).
6. Confirm the shared root: grep `resource_tags` in services/service-com-amazonaws-amplifygen3-omega/src/state.rs — it is seeded only by CreateApp/CreateEnvironment and no handler writes it.
