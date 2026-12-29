Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-managed-api-association-and-discovery-defaults
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-managed-api-association-and-discovery-defaults
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|ListDiscoveryStatuses|2xx->4xx|$.items
Issue-Key: apiportal|ListDiscoveryStatuses|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: d33cd96073941eca3a4b42e0e81457a29e7e22c4

# apiportal ListDiscoveryStatuses refuses with 404 instead of returning an empty items list when no discovery has run

> _Note: this issue was identified against the code base at commit `d33cd96073941eca3a4b42e0e81457a29e7e22c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDiscoveryStatuses

## Description
Cause 1 of 1: ListDiscoveryStatuses answers a not-found refusal on an account with no discovery statuses, instead of the empty collection a list operation owes its caller.

AWS: Smithy: ListDiscoveryStatuses, GET /discovery/statuses, HTTP 200; output ListDiscoveryStatusesResponse.items is REQUIRED, target DiscoveryStatusList (list of DiscoveryStatus), with nextToken optional and @paginated {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: items}. The operation is account-scoped and takes no resource identifier — only the optional query parameters discoverySource, maxResults and nextToken — so there is no resource that can be missing. ResourceNotFoundException (404) is modelled on the operation, but a collection that is simply empty is not a missing resource: the recorded response for this exact step is 200 with items = []. Because items is required, an empty account must still produce the member, as an empty list.

Emulator: the step returns HTTP 404 and no items member at all (status: expected 200, got 404; $.items: missing (expected [], got None)). Hypothesis: the discovery-status collection is read out of state and the absence of any entry (or of any initialized discovery container for the account) is mapped onto the operation's ResourceNotFoundException path rather than onto an empty result.

Why: every client treats a 404 as fatal rather than as "nothing yet". An SDK call raises ResourceNotFoundException, a paginator aborts on the first page instead of yielding zero items, and any converge loop that polls discovery progress on a fresh account errors out before discovery can ever report a status — the exact bootstrap case this operation exists to serve. A caller cannot distinguish "no discovery configured" from "the endpoint is wrong".

Fix: the ListDiscoveryStatuses handler — the empty-collection path. It must return 200 with items serialized as an empty list (and nextToken omitted) whenever the account has no discovery statuses, reserving the 404 ResourceNotFoundException for a genuinely absent referenced resource; the required items member must always be emitted, never elided when empty.

Traces: apiportal-product-managed-api-association-and-discovery-defaults#task#6.

No open apiportal issue covers this operation: the existing open issues concern CloudFormation resource types, product-page and ListTagsForResource not-found messages, GetProductSharingPolicy read-back, and an unimplemented GetApiInventoryItem stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (19 fixtures, 185 steps, 142 passed, 43 mismatched, score 76.8%).

Fixture apiportal-product-managed-api-association-and-discovery-defaults, step task#6, operation ListDiscoveryStatuses:
  expected_status 200, actual_status 404
  status: expected 200, got 404
  $.items: missing (expected [], got None)
Verdict: mismatch. No stub_path (the operation is implemented) and no owning open issue.

Expected: HTTP 200 with body {"items": []} — items is the required member and is empty because no discovery has run for the account; nextToken absent.
Actual: HTTP 404 with no items member.

Model evidence (Smithy, com-amazonaws-apiportal-apiportalcontrolservice):
  ListDiscoveryStatuses: http {method: GET, uri: /discovery/statuses, code: 200}; readonly.
  Input: discoverySource (httpQuery), maxResults (httpQuery, range 1..100), nextToken (httpQuery, length 1..2048) — no resource identifier.
  Output: items (required, DiscoveryStatusList), nextToken (length 1..2048).
  paginated: {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: items}.
  Errors: AccessDeniedException 403, BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the apiportal wire fixtures (replay_wire_corpus on trace set simparity-wire-aws-v1).
2. Reach the state of fixture apiportal-product-managed-api-association-and-discovery-defaults at step task#6: a product/managed-API association flow on an account where no discovery has produced a status.
3. Issue GET /discovery/statuses with no query parameters (equivalently, call ListDiscoveryStatuses with no arguments).
4. Observe HTTP 404 with no items member in the body. Expected: HTTP 200 with {"items": []}.
5. Repeat with maxResults set, or paginate the operation, to confirm the refusal is independent of the query parameters and that a paginator aborts on the first page.
