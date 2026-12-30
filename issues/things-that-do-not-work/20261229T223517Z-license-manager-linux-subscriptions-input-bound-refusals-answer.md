Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound license-manager-linux-subscriptions-list-linux-subscriptions-next-token-length-bound license-manager-linux-subscriptions-untag-resource-tag-keys-count-bound
Issue-Shape-Id: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Key: license-manager-linux-subscriptions|ListLinuxSubscriptionInstances|4xx->2xx|$.message
Issue-Key: license-manager-linux-subscriptions|ListLinuxSubscriptionInstances|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: license-manager-linux-subscriptions|ListLinuxSubscriptionInstances|4xx->2xx|status
Issue-Key: license-manager-linux-subscriptions|ListLinuxSubscriptionInstances|4xx->4xx|$.message
Issue-Key: license-manager-linux-subscriptions|ListLinuxSubscriptions|4xx->4xx|$.message
Issue-Key: license-manager-linux-subscriptions|UntagResource|4xx->4xx|$.message
Issue-Key: license-manager-linux-subscriptions|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: license-manager-linux-subscriptions|UntagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Trace-Services: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# License Manager Linux Subscriptions input-bound refusals answer the wrong status, shape and wording

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLinuxSubscriptionInstances

## Description
Four causes, all in license-manager-linux-subscriptions, share one fault: requests that sit on or past a modelled/documented INPUT BOUND are not refused the way AWS refuses them — one is accepted outright, two are refused with the emulator's own wording instead of AWS's validation message, and one is refused by a tag-count guard that preempts the resource lookup and answers an error shape the operation does not even model. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: ListLinuxSubscriptionInstances accepts a Filter carrying more values than the service admits.
AWS: refuses the request with HTTP 400 and the message 'Invalid Filter values, valid length is 1'. The whole message is fixed text — it carries no value from the request. Smithy says only that Filter$Values is a StringList with @length(min 1, max 100) and @uniqueItems and that ListLinuxSubscriptionInstances models ValidationException (HTTP 400); the one-value-per-filter rule is recorded behavior only, from the fixture step's recorded response.
Emulator: answers HTTP 200 with a normal instance page — no refusal at all, no message, no x-amzn-errortype header.
Why: a client that submits a multi-value filter is told the request succeeded and reads the page it gets back as 'these are the instances matching all of my values', when AWS would have made it fix the request. Filter semantics silently differ, so test suites and scripts written against AWS get a false pass here and wrong data.
Fix: the filter validation ListLinuxSubscriptionInstances runs before it reads the store — crate::state::validate_filters, which today checks only that Filter$Name is addressable and that Values is non-empty, and never checks how many values a filter carries.
Traces: license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound#task#1 (expected 400 / 'Invalid Filter values, valid length is 1', got 200).

Cause 2 of 4: ListLinuxSubscriptionInstances refuses an over-long Filter$Values list with its own wording instead of AWS's constraint-violation message.
AWS: HTTP 400 ValidationException whose message is the standard constraint-violation form, recorded as "1 validation error detected: Value '[<the values exactly as submitted, comma-separated, in brackets>]' ..." followed by the member path and the 'failed to satisfy constraint: Member must have length less than or equal to <max>' clause. Fixed text: '1 validation error detected: Value ', the quoting, ' at ', ' failed to satisfy constraint: Member must have length less than or equal to '. Variable parts: the submitted value list, the member path of the offending list and the bound itself (Smithy: Filter$Values -> StringList @length max 100). NOTE: the replay detail truncates the tail of the expected message; the fixture carries the full text and is the authority for it.
Emulator: answers HTTP 400 but with a different message body (the step diverges on $.message only, status matches). Hypothesis: it is one of this crate's own state-layer refusals — crate::state::validate_filters' 'Filters.Values must carry at least one value to filter ... by' / 'Filters.Name must be one of ...' wording — because the modelled @length(max 100) on Filter$Values is not enforced at the boundary walk at all.
Why: a client parsing AWS's validation message (the SDKs and most test suites surface it verbatim, and tooling greps for the 'failed to satisfy constraint' clause and the member path) cannot tell which member or which bound it violated.
Fix: the boundary validation for ListLinuxSubscriptionInstances' input schema — enforce Filter$Values' modelled @length upper bound there and emit AWS's constraint-violation message, rather than letting the request reach crate::state::validate_filters and be reworded.
Traces: license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound#task#2 (plus task#3 in the same cluster).

Cause 3 of 4: ListLinuxSubscriptions refuses an over-long NextToken as an unrecognised cursor instead of as a length-constraint violation.
AWS: HTTP 400 ValidationException with the same constraint-violation message form, recorded as "1 validation error detected: Value '<the token exactly as submitted>' ..." followed by the member path for nextToken and the 'failed to satisfy constraint: Member must have length less than or equal to <max>' clause (Smithy: ListLinuxSubscriptionsRequest$NextToken -> String @length(min 1, max 16384)). Variable parts: the submitted token value and the bound; the rest is fixed text. The replay detail truncates the tail of the expected message; the fixture carries the full text.
Emulator: HTTP 400 with a different message (status matches, $.message diverges). Hypothesis: the length bound is never checked, the over-long token is handed to the cursor decoder, and the answer is that decoder's refusal — 'NextToken is not a valid pagination token'.
Why: the two conditions are different bugs for a caller. 'Not a valid pagination token' tells a client its cursor was rejected as forged/stale and that it should restart the walk; AWS is telling it the value is too long to be a token at all. A client that retries the walk on a cursor-rejection loops instead of fixing the request.
Fix: the input validation for ListLinuxSubscriptions — enforce NextToken's modelled @length at the boundary walk, ahead of the handler's cursor decode in the pagination helper.
Traces: license-manager-linux-subscriptions-list-linux-subscriptions-next-token-length-bound#task#1.

Cause 4 of 4: UntagResource applies a 'resultant tag set' size guard ahead of the resource lookup, and answers with an error shape it does not model.
AWS: resolves the resource FIRST, so a removal aimed at a resource that does not exist is refused with HTTP 404 and the message 'Resource was not found' (fixed text, no values from the request). Smithy: UntagResource models only ResourceNotFoundException and InternalServerException — no BadRequestException is in its closure — and tagKeys is a TagKeyList with @length(min 0, max 50); the 404 status and that message are recorded behavior only, from the fixture step's recorded response.
Emulator: answers HTTP 400 with x-amzn-errortype 'BadRequestException' and the message 'The resultant tag set must not have more than 50 user tags.' — a TagResource-style guard on the number of keys, run before the existence stage, even though removing keys cannot grow a tag set.
Why: a caller cleaning up tags on a resource that is already gone gets a 400 on a condition that cannot apply to a removal, and gets an error code that is not in the operation's model, so SDK error matching on ResourceNotFoundException never fires and an idempotent cleanup path fails instead of reporting the resource absent.
Fix: UntagResource's validation ordering — drop the resultant-tag-set guard from the removal path (it belongs to TagResource/RegisterSubscriptionProvider) and let the existence lookup in the handler (crate::ops::untag_resource, which already returns UntagResourceError::not_found from store.resource_tags_mut) decide, with the modelled ResourceNotFoundException and AWS's 404/'Resource was not found'.
Traces: license-manager-linux-subscriptions-untag-resource-tag-keys-count-bound#task#1 (expected 404 / 'Resource was not found', got 400 / BadRequestException / 'The resultant tag set must not have more than 50 user tags.').

No open issue covers these: the open license-manager-linux-subscriptions issues concern ListRegisteredSubscriptionProviders cursor identity, RegisterSubscriptionProvider's Clause::value_half doc, DeregisterSubscriptionProvider's unworded-violation doc, and license-manager (a different service) tagging not-found wording.

## Evidence
Replay of trace set simparity-wire-aws-v1 (28 steps, 23 passed, 5 mismatched, score 82.1%); all 4 divergence clusters are license-manager-linux-subscriptions and none carries a stub_path or owned_by.

1) fixture license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound step task#1, ListLinuxSubscriptionInstances:
   expected status 400, got 200; $.message missing (expected 'Invalid Filter values, valid length is 1', got None); $headers.x-amzn-errortype missing.
2) same fixture, step task#2 (cluster also covers task#3), ListLinuxSubscriptionInstances:
   status 400 == 400; $.message value_mismatch, expected "1 validation error detected: Value '[i-00000000000000001, i-00000000000000002, ... ]'" (over-100-element Filter$Values list; the replay detail truncates the tail of the expected text), emulator returned different text.
3) fixture license-manager-linux-subscriptions-list-linux-subscriptions-next-token-length-bound step task#1, ListLinuxSubscriptions:
   status 400 == 400; $.message value_mismatch, expected "1 validation error detected: Value 'qqqq...' " (a NextToken longer than the modelled 16384-character maximum; tail truncated in the replay detail), emulator returned different text.
4) fixture license-manager-linux-subscriptions-untag-resource-tag-keys-count-bound step task#1, UntagResource:
   expected status 404, got 400; $.message value_mismatch (expected 'Resource was not found', got 'The resultant tag set must not have more than 50 user tags.'); $headers.x-amzn-errortype shape_mismatch (got 'BadRequestException', an error the model does not declare for UntagResource).

Model evidence (services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/smithy-model/com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions.json): restJson1; Filter$Values -> StringList @length(1..100) @uniqueItems, member @length(1..100); ListLinuxSubscriptionInstances/ListLinuxSubscriptions NextToken String @length(1..16384), errors InternalServerException/ThrottlingException/ValidationException; UntagResource errors InternalServerException + ResourceNotFoundException only, tagKeys TagKeyList @length(0..50).

Code evidence: crate::state::validate_filters (services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/state.rs:1497-1516) checks only name addressability and non-empty Values — there is no upper-bound check; decode_page_token (same file, line 1320) refuses any undecodable token with 'NextToken is not a valid pagination token'; ops/untag_resource.rs:171-183 does authorization then the existence lookup, so the 'resultant tag set' guard that answered here runs ahead of that handler.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
3. Cause 1: POST /subscription/ListLinuxSubscriptionInstances with one Filter whose Values carries more than one value (fixture license-manager-linux-subscriptions-list-linux-subscription-instances-filter-values-count-bound, step task#1). Expect HTTP 400 ValidationException 'Invalid Filter values, valid length is 1'; observe HTTP 200 with an instance page.
4. Cause 2: same fixture, step task#2 — POST ListLinuxSubscriptionInstances with a Filter whose Values list holds more than 100 entries. Expect HTTP 400 with AWS's "1 validation error detected: Value '[...]' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 100"; observe HTTP 400 with the emulator's own message.
5. Cause 3: fixture license-manager-linux-subscriptions-list-linux-subscriptions-next-token-length-bound, step task#1 — POST /subscription/ListLinuxSubscriptions with a NextToken longer than 16384 characters. Expect HTTP 400 with AWS's constraint-violation message naming nextToken and the 16384 bound; observe HTTP 400 with a cursor-decode style message.
6. Cause 4: fixture license-manager-linux-subscriptions-untag-resource-tag-keys-count-bound, step task#1 — DELETE /tags/{resourceArn}?tagKeys=... with more than 50 tagKeys against a subscription-provider ARN that does not exist. Expect HTTP 404 ResourceNotFoundException 'Resource was not found'; observe HTTP 400 x-amzn-errortype BadRequestException 'The resultant tag set must not have more than 50 user tags.'
