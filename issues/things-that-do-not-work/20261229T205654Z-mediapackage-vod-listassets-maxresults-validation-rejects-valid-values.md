Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-vod-list-assets-max-results-range
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-vod-list-assets-max-results-range
Issue-Shape-Id: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Key: mediapackage-vod|ListAssets|4xx->4xx|$.message
Issue-Key: mediapackage-vod|ListAssets|2xx->4xx|$.assets
Issue-Key: mediapackage-vod|ListAssets|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Trace-Services: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# MediaPackage VOD ListAssets maxResults validation rejects valid values and mis-words the 422

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAssets

## Description
Two net-new causes on MediaPackage VOD (restJson1) ListAssets maxResults handling: the rejection message for an out-of-range value is not AWS's, and a maxResults value AWS accepts is rejected 422 instead of returning the listing. A fixer MUST close both causes below before submitting.

=== Cause 1 of 2: out-of-range maxResults is rejected with the wrong 422 message ===
AWS: Smithy (services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): ListAssets GET /assets, code 200, input ListAssetsRequest {MaxResults @httpQuery("maxResults") -> MaxResults (integer, @range min 1 max 1000), NextToken @httpQuery("nextToken"), PackagingGroupId @httpQuery("packagingGroupId")}; modeled error UnprocessableEntityException @httpError(422) {Message @jsonName("message")}. Recorded behavior for a maxResults below the range: HTTP 422 with $.message = `maxResults must be an integer greater than 0` — the whole string is fixed text for this error class, and it names the member by its WIRE query-parameter name (maxResults, camelCase) and states the lower-bound rule only; it does not quote the upper bound or the member's snake_case internal name.
Emulator: answers HTTP 422 (status matches) with $.message = 'max_results must be between 1 and 1000' — the member is named in the emulator's internal snake_case form (`max_results`, which is not a parameter the client sent) and the sentence states a two-sided range instead of AWS's greater-than-zero wording.
Why: a client that surfaces the service message to an operator, or matches on it, is shown a field name that does not appear in its own request and a rule in different terms than AWS's. Error-message assertions in SDK integration tests and user-facing consoles diverge even though the status and error class are right.
Fix: the ListAssets input validation / error rendering in the mediapackagevod service crate — the maxResults range check must report violations using the wire member name and AWS's fixed sentence for this error class, not the handler's internal parameter name and a generated range sentence.
Traces: fixture mediapackage-vod-list-assets-max-results-range step task#2 (ListAssets), verdict mismatch, 422 -> 422, diverging key $.message.

=== Cause 2 of 2: an in-range maxResults is rejected 422 instead of returning the listing ===
AWS: Smithy as above: MaxResults carries @range(min 1, max 1000), so every integer in [1,1000] is a valid page size and ListAssets answers HTTP 200 with ListAssetsResponse {Assets @jsonName("assets") -> __listOfAssetShallow, NextToken @jsonName("nextToken")} — the `assets` member is present even when the account has no matching asset, in which case it is an empty list rather than an omitted member. Recorded behavior: HTTP 200 with $.assets = [].
Emulator: rejects the request with HTTP 422 (`status: expected 200, got 422`) and therefore returns no body members at all (`$.assets: missing (expected [], got None)`). The boundary value the fixture sends is inside the modeled range, so the emulator's range check is off — it refuses a page size AWS accepts, i.e. the accepted interval it enforces is narrower than @range(min 1, max 1000) (Hypothesis: an exclusive comparison at a boundary of that interval).
Why: this is the worse half of the defect — a legitimate paginated listing fails outright. Any SDK paginator that passes an explicit page size at the boundary gets an UnprocessableEntityException instead of a page, so enumeration of assets stops with an error rather than returning (possibly empty) results, and callers cannot distinguish a client mistake from the emulator's narrower check.
Fix: the same ListAssets validation: accept every integer in the modeled inclusive range [1,1000] and fall through to the listing handler, which must serialize `assets` (empty list when nothing matches) and 200. Only values outside that range may produce the 422 of cause 1.
Traces: fixture mediapackage-vod-list-assets-max-results-range step task#3 (ListAssets), verdict mismatch, expected 200 / actual 422, diverging keys status and $.assets.

Related open issue, not a duplicate: "MediaPackage VOD responses drop required fields: filtered ListAssets body and empty-204 Content-Length" (20261029T174428Z) covers ListAssets returning an empty body for a packagingGroupId-filtered listing (fixture mediapackage-vod-list-assets-filtered-by-packaging-group#task#9) and 204 Content-Length framing; it says nothing about maxResults range validation and does not carry either replay key filed here. Fixing the filter does not make either step below pass.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the booted emulator (emulator_up true, bootstrap_signal false, /__admin/health 200): 129 steps total, 110 passed, 19 mismatched, 0 errored, 0 blocked, score 85.3%, divergence_count 13. mediapackage-vod is bootstrapped. Neither cluster carries a stub_path or an owned_by.

Cause 1 — fixture mediapackage-vod-list-assets-max-results-range, step task#2, operation ListAssets, service mediapackage-vod, verdict mismatch, affected_count 1
  divergence_key: service=mediapackage-vod|ListAssets|status=422->422|keys=$.message
  expected: HTTP 422, $.message 'maxResults must be an integer greater than 0'
  actual:   HTTP 422, $.message 'max_results must be between 1 and 1000'
  status and error class match; only the message text diverges.

Cause 2 — fixture mediapackage-vod-list-assets-max-results-range, step task#3, operation ListAssets, service mediapackage-vod, verdict mismatch, affected_count 1
  divergence_key: service=mediapackage-vod|ListAssets|status=200->422|keys=$.assets,status
  expected: HTTP 200 with $.assets = []
  actual:   HTTP 422 and no $.assets member (`status: expected 200, got 422`; `$.assets: missing (expected [], got None)`)

Model citations (smithy_query, model_path services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): ListAssets http {GET /assets, code 200}; input MaxResults @httpQuery("maxResults") target MaxResults with range {min 1, max 1000}; output ListAssetsResponse {Assets @jsonName("assets") -> __listOfAssetShallow, NextToken @jsonName("nextToken")}; @paginated {inputToken NextToken, outputToken NextToken, items Assets, pageSize MaxResults}; errors include UnprocessableEntityException @httpError(422) {Message @jsonName("message")}. The exact 422 sentence is recorded behavior (the model constrains the range but not the message text).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture mediapackage-vod-list-assets-max-results-range step task#2 — GET /assets with a maxResults below the modeled minimum. By hand: `curl -i 'http://<emulator-host>:<data-port>/assets?maxResults=0'` with credentials the emulator accepts. Observe 422 with 'max_results must be between 1 and 1000'; AWS answers 422 with 'maxResults must be an integer greater than 0'.
4. Cause 2: the same fixture, step task#3 — GET /assets with a maxResults INSIDE the modeled inclusive range [1,1000] (the boundary value the fixture sends). Observe HTTP 422 instead of HTTP 200 with an `assets` array; AWS returns 200 with assets [] when nothing matches.
5. Sweep the boundaries by hand to localize the off-by-one: maxResults=1 and maxResults=1000 must both answer 200; maxResults=0 and maxResults=1001 must answer the 422 of cause 1.
6. After fixing, re-replay and confirm BOTH steps pass: mediapackage-vod-list-assets-max-results-range#task#2 and mediapackage-vod-list-assets-max-results-range#task#3.
