Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-catalog-list-available-metered-products
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-catalog-list-available-metered-products deadline-queue-limit-association-list-filters
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListAvailableMeteredProducts|2xx->2xx|$.meteredProducts[*]
Issue-Key: deadline|ListQueueLimitAssociations|4xx->2xx|$.message
Issue-Key: deadline|ListQueueLimitAssociations|4xx->2xx|$.resourceId
Issue-Key: deadline|ListQueueLimitAssociations|4xx->2xx|$.resourceType
Issue-Key: deadline|ListQueueLimitAssociations|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: deadline|ListQueueLimitAssociations|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: e33b895f641351e826c4ef150532929b436d4029

# deadline management-plane list operations: incomplete metered-product catalog and missing limit-not-found 404

> _Note: this issue was identified against the code base at commit `e33b895f641351e826c4ef150532929b436d4029`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableMeteredProducts

## Description
Two independent defects in the deadline emulator's read-only management-plane list operations. BOTH must be closed before this issue is submitted.

Cause 1 of 2: ListAvailableMeteredProducts serves an incomplete metered-product catalog (fixture deadline-catalog-list-available-metered-products, step task#1).
AWS: Smithy ListAvailableMeteredProducts -> GET /2023-10-12/metered-products, output ListAvailableMeteredProductsResponse.meteredProducts (required, MeteredProductSummaryList of MeteredProductSummary{productId, family, vendor, port} all required), paginated with maxResults default 100 / range 1..100. The model does not enumerate which products exist, so the catalog's contents are recorded behavior only: the recording shows a single page of metered products covering every licensed vendor/family the service offers, in a stable order, including the SideFX families (product-karma on port 1716 and product-mantra on port 1717, one summary per supported product version) alongside the Autodesk, Maxon, Foundry and Chaos families. Each entry's family/vendor/port are fixed attributes of the product, not per-run values.
Emulator: returns 200 with a SHORTER list whose tail does not match. From element 19 onward the entries differ and the list then runs out entirely: index 19 expected {productId: karma-19.5, family: product-karma, vendor: sidefx, port: 1716} but got {productId: 3dsmax-2024, family: product-3dsmax, vendor: autodesk, port: 2702}; indices 20-23 likewise expected the remaining product-karma versions; indices 24+ expected the product-mantra (sidefx, port 1717) versions; and from index 26 on the emulator returns nothing at all (got None). The whole SideFX portion of the catalog is absent and the surviving entries are shifted/reordered relative to it. 20 json paths diverge in one step ($.meteredProducts[19] .. $.meteredProducts[38]).
Why: ListAvailableMeteredProducts is how a client discovers which products it may meter before calling PutMeteredProduct/CreateLicenseEndpoint. A client that enumerates the catalog to validate or offer a product sees the SideFX (karma/mantra) products as unavailable and cannot proceed with them, and any client that indexes or counts the page reads a different catalog than AWS serves.
Fix: the seed catalog behind the ListAvailableMeteredProducts handler in the deadline service -- the static metered-product table must carry every product/family/vendor/port the service supports (including the sidefx product-karma :1716 and product-mantra :1717 families) in the service's canonical order, and the handler must page over the complete table.

Cause 2 of 2: ListQueueLimitAssociations ignores a limitId that does not exist and answers 200 instead of ResourceNotFoundException 404 (fixture deadline-queue-limit-association-list-filters, step task#9).
AWS: Smithy ListQueueLimitAssociations -> GET /2023-10-12/farms/{farmId}/queue-limit-associations with optional httpQuery filters queueId (^queue-[0-9a-f]{32}$) and limitId (^limit-[0-9a-f]{32}$); modeled errors include ResourceNotFoundException (errorKind client, httpError 404) whose required members are message, resourceId and resourceType ("The requested resource can't be found."). When the filter names a limit that is not in the farm, AWS resolves the filter before listing and fails the request: HTTP 404, header x-amzn-errortype: ResourceNotFoundException, resourceType "limit", resourceId the limitId from the request, and message of the form "Resource of type <resourceType> with id <resourceId> does not exist." -- the fixed text is "Resource of type ", " with id " and " does not exist.", while <resourceType> is the filtered resource's type token ("limit" here) and <resourceId> is the limit id taken verbatim from the request's limitId query parameter (the recorded run's limit-f8358963f341512009f438daa477c839 is one such value, not part of the template).
Emulator: answers 200 with a body that has no $.message, no $.resourceType, no $.resourceId and no x-amzn-errortype header -- it treats an unresolvable limitId filter as a filter that simply matches nothing instead of as a missing resource.
Why: a client cannot distinguish "this limit exists and has no queue associations" from "this limit does not exist". Tooling that reconciles limits against their queue associations, or that deletes a limit only after confirming it has no associations, silently accepts a typo'd or already-deleted limit id as an empty, successful result instead of getting the 404 it must handle.
Fix: the ListQueueLimitAssociations handler's request validation in the deadline service -- resolve the queueId/limitId filters against farm state before building the response and raise ResourceNotFoundException (404) with resourceType/resourceId/message populated when a named limit (or queue) is absent.

Neither cause is covered by an open issue. The related open deadline issues (20261223T041312Z deadline DeleteQueue ... limit association, 20261218T051530Z deadline GetSessionAction timestamps) concern DeleteQueue conflict handling and timestamp serialization and do not touch either operation above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, 721 steps, 677 passed).

Cause 1 -- fixture deadline-catalog-list-available-metered-products step task#1, operation ListAvailableMeteredProducts, verdict mismatch, status expected 200 / actual 200:
  $.meteredProducts[19]: expected {'productId': 'karma-19.5', 'family': 'product-karma', 'vendor': 'sidefx', 'port': 1716}, got {'productId': '3dsmax-2024', 'family': 'product-3dsmax', 'vendor': 'autodesk', 'port': 2702}
  $.meteredProducts[20]: expected {'productId': 'karma-20.0', ... 'port': 1716}, got {'productId': '3dsmax-2025', ...}
  $.meteredProducts[21]: expected {'productId': 'karma-20.5', ...}, got {'productId': 'cinema4d-2024', ...}
  $.meteredProducts[22]: expected {'productId': 'karma-21.0', ...}, got {'productId': 'cinema4d-2025', ...}
  $.meteredProducts[23]: expected {'productId': 'karma-22.0', ...}, got {'productId': 'katana-7', ...}
  $.meteredProducts[24]: expected {'productId': 'mantra-19.5', 'vendor': 'sidefx', 'port': 1717}, got {'productId': 'redshift-3.5', ...}
  $.meteredProducts[25]: expected {'productId': 'mantra-20.0', ...}, got {'productId': 'vray-6', ...}
  $.meteredProducts[26] .. $.meteredProducts[38]: expected the remaining product-mantra/product-karma summaries, got None (list ends early)
  divergence_key: service=deadline|ListAvailableMeteredProducts|status=200->200|keys=$.meteredProducts[19]..$.meteredProducts[38]

Cause 2 -- fixture deadline-queue-limit-association-list-filters step task#9, operation ListQueueLimitAssociations, verdict mismatch:
  status: expected 404, got 200
  $.message: expected 'Resource of type limit with id limit-f8358963f341512009f438daa477c839 does not exist.', got None
  $.resourceType: expected 'limit', got None
  $.resourceId: expected 'limit-f8358963f341512009f438daa477c839', got None
  $headers.x-amzn-errortype: expected a shaped ResourceNotFoundException error type, got None
  divergence_key: service=deadline|ListQueueLimitAssociations|status=404->200|keys=$.message,$.resourceId,$.resourceType,$headers.x-amzn-errortype,status

Model references: ListAvailableMeteredProducts output meteredProducts required / MeteredProductSummary{productId,family,vendor,port} all required; ListQueueLimitAssociations errors include ResourceNotFoundException httpError 404 with required message/resourceId/resourceType.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).

Cause 1: replay fixture deadline-catalog-list-available-metered-products, step task#1 -- GET /2023-10-12/metered-products (ListAvailableMeteredProducts) with the default maxResults. Compare the returned meteredProducts list element by element with the recorded one: elements from index 19 on diverge and the emulator's list ends at index 25, omitting every sidefx product-karma (port 1716) and product-mantra (port 1717) summary.

Cause 2: replay fixture deadline-queue-limit-association-list-filters, step task#9 -- create a farm, then GET /2023-10-12/farms/{farmId}/queue-limit-associations?limitId=limit-<32 hex> naming a limit that was never created in that farm. The emulator answers 200 with an empty association list; AWS answers 404 with x-amzn-errortype: ResourceNotFoundException and a body carrying resourceType 'limit', resourceId equal to the requested limitId, and message "Resource of type limit with id <that limitId> does not exist.".
