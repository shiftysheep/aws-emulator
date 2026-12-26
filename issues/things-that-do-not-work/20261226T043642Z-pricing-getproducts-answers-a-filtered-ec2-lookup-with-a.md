Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-ecc-traj-ec2-vocabulary-in-price-filters
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-ecc-traj-ec2-vocabulary-in-price-filters pricing-ecc-traj-get-products-request-mistakes pricing-ecc-traj-upstream-lookup-page-token-and-os-split
Issue-Shape-Id: com.amazonaws.pricing#AWSPriceListService
Issue-Key: pricing|GetProducts|2xx->2xx|$.NextToken
Issue-Key: pricing|GetProducts|2xx->2xx|$.PriceList[*]
Issue-Finder-Service: com.amazonaws.pricing#AWSPriceListService
Issue-Trace-Services: com.amazonaws.pricing#AWSPriceListService
Issue-Commit: c02e0da538371f393d75cbcc9a893439049eaa60

# GetProducts answers a filtered EC2 lookup with a different page than the recorded price list publishes

> _Note: this issue was identified against the code base at commit `c02e0da538371f393d75cbcc9a893439049eaa60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts answers HTTP 200 for these lookups, but the offer document it publishes at the head of the page is not the one the recorded Price List answers the same selection with, and in one cluster the page's continuation token diverges with it. Both causes below are the same surface — the page a filtered `AmazonEC2` lookup is answered with — but they are distinct replay clusters and BOTH must be closed before submitting.

Cause 1 of 2: the head of a bounded, filtered Compute Instance page, together with the page's NextToken (fixture `pricing-ecc-traj-ec2-vocabulary-in-price-filters`, step `task#4`; same cluster: `pricing-ecc-traj-get-products-request-mistakes#task#7`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4`).
  AWS: recorded behavior only for the document's contents — the Smithy model types a `PriceList` element only as text (`GetProducts.PriceList` -> `PriceListJsonItems`, media type `application/json`) and says nothing about which product a page opens at, so the recorded price list is the requirement. What the model does state is the pagination contract: `GetProducts` is `paginated {inputToken: NextToken, outputToken: NextToken, items: PriceList, pageSize: MaxResults}`, success status 200. For this selection the recording answers 200 with `PriceList[0]` holding the `Compute Instance` offer for the Linux, `Shared`/`Used`, `us-east-1` product of the smallest selected instance type — identified in the document by `product.attributes.instanceType` = `t3.nano`, `operatingSystem` = `Linux`, `tenancy` = `Shared`, `capacitystatus` = `Used`, `regionCode` = `us-east-1`, `usagetype` = `BoxUsage:t3.nano`, `product.sku` (a 16-character uppercase SKU), `serviceCode` = `AmazonEC2`, `terms.OnDemand.<sku>.<offerTermCode>` priced at the on-demand rate for that type with `offerTermCode` `JRTCKXETXF` and `effectiveDate` the catalog's publication instant, plus a `terms.Reserved` block — and with a `NextToken` that names the remainder of that selection. The instance type, SKU, rate and dates in the recording are that selection's values, not fixed text: the requirement is that the page opens at the document the catalog publishes for the smallest product the filters select and that the token reports what is left behind it.
  Emulator: answers 200, but replay reports `$.PriceList[0]: value_mismatch` together with a divergent `$.NextToken` (divergence key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`). The page therefore both opens at a different offer document and reports a different remainder, in four steps across three fixtures.
  Why: a client that prices an instance reads `PriceList[0]` as the offer for the product it filtered for and then continues on `NextToken`. Getting a different document at the head means the rate, SKU and attributes it quotes belong to another product, and a divergent token means the continued walk covers a different remainder — so a cost estimate or a right-sizing pass built on the emulator is wrong without ever seeing an error.
  Fix: `GetProducts`' selection and paging — the filter match and the page it hands to the paginator in the operation's handler, the catalog's published product order, and the continuation token minted from the selection; it is not a serializer fault, since the response envelope itself is well formed and the status is 200.
  Traces: `pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4` (representative), `pricing-ecc-traj-get-products-request-mistakes#task#7`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4`.

Cause 2 of 2: the head of an operating-system-split page, with the page's token agreeing (fixture `pricing-ecc-traj-upstream-lookup-page-token-and-os-split`, step `task#3`).
  AWS: recorded behavior only, same modelled contract as above. Here the recording answers 200 with `PriceList[0]` holding the `Compute Instance` offer of the next instance type of the same selection — `instanceType` = `t3.micro`, `operatingSystem` = `Linux`, `tenancy` = `Shared`, `capacitystatus` = `Used`, `regionCode` = `us-east-1`, `usagetype` = `BoxUsage:t3.micro`, its own SKU, an `OnDemand` term at that type's rate and a `Reserved` term whose up-front purchase options carry a `Quantity` `Upfront Fee` dimension. Again the type, SKU, rate and fee are the selection's values; the requirement is the document the catalog publishes for the product that selection's order puts at that position.
  Emulator: answers 200 with a page whose `NextToken` agrees but whose first element does not — replay reports `$.PriceList[0]: value_mismatch` (divergence key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`). So the divergence survives even where the page boundary itself matches: the document published at that position is not the recorded one.
  Why: the same wrong-data-at-200 consequence as cause 1, and because the token agrees here a client has no signal at all that it read a product other than the one it asked for.
  Fix: the same component — the operation's filter match and published order, and the offer document the catalog renders for the selected product; this cause is NOT closed by fixing the token alone, since no token diverges in it.
  Traces: `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3`.

No open issue covers either cause: the open pricing-named issues in `issues/things-that-do-not-work/` belong to other services (bcm-pricing-calculator TagResource, pricing-plan-manager ListSubscriptions/UpdateSubscription/ApprovePaidSubscription/CancelSubscription), and none carries a `GetProducts` replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200): 40 steps, 34 passed, 5 mismatched, 2 divergence clusters, score 85%.

Cluster 1 — expected_status 200, actual_status 200, verdict mismatch, divergence_key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`, affected_count 4.
  Expected `$.PriceList[0]` (recorded): `{"product":{"productFamily":"Compute Instance","attributes":{... "capacitystatus":"Used" ... "operatingSystem":"Linux" ... "regionCode":"us-east-1" ... "instanceType":"t3.nano","tenancy":"Shared","usagetype":"BoxUsage:t3.nano" ...},"sku":"K7ERD2Q28HHU97DT"},"serviceCode":"AmazonEC2","terms":{"OnDemand":{"K7ERD2Q28HHU97DT.JRTCKXETXF":{"priceDimensions":{"K7ERD2Q28HHU97DT.JRTCKXETXF.6YS6EN2CT7":{"unit":"Hrs","endRange":"Inf","description":"$0.0052 per On Demand Linux t3.nano Instance Hour","appliesTo":[],"rateCode":"K7ERD2Q28HHU97DT.JRTCKXETXF.6YS6EN2CT7","beginRange":"0","pricePerUnit":{"USD":"0.0052000000"}}},"sku":"K7ERD2Q28HHU97DT","effectiveDate":"2026-10-01T00:00:00Z","offerTermCode":"JRTCKXETXF","termAttributes":{}}},"Reserved":{...}}}`
  Actual: a 200 whose `$.PriceList[0]` is a different document and whose `$.NextToken` differs from the recorded one (the replay detail reports `$.PriceList[0]: value_mismatch` and lists `$.NextToken` in the cluster's key set). The SKU, rate and dates quoted above are this selection's values, not fixed text.

Cluster 2 — expected_status 200, actual_status 200, verdict mismatch, divergence_key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`, affected_count 1.
  Expected `$.PriceList[0]` (recorded): the same shape for `"instanceType":"t3.micro"`, `"memory":"1 GiB"`, `"usagetype":"BoxUsage:t3.micro"`, `"sku":"CRAJUW7BTXFMT2UJ"`, `OnDemand` dimension `"description":"$0.0104 per On Demand Linux t3.micro Instance Hour"` / `"pricePerUnit":{"USD":"0.0104000000"}`, plus a `Reserved` term with a `{"unit":"Quantity","description":"Upfront Fee", ... }` dimension.
  Actual: 200 with a matching `NextToken` but a different `$.PriceList[0]` document.

Neither cluster carries a `stub_path` (no unimplemented operation blocks it) or an `owned_by` entry, so neither is already filed.

## Steps to Reproduce
1. Boot the emulator from this checkout (`cargo run -p aws-emulator-router`) so the pricing service is serving.
2. Replay the wire fixture corpus for trace set `simparity-wire-aws-v1`.
3. Cause 1: replay fixture `pricing-ecc-traj-ec2-vocabulary-in-price-filters` step `task#4` — a `GetProducts` call on `ServiceCode=AmazonEC2` with the recorded EC2 price filters and a bounded page. Compare the response's `PriceList[0]` and `NextToken` against the recorded ones: the element at position 0 is a different offer document and the token names a different remainder. The same cluster reproduces at `pricing-ecc-traj-get-products-request-mistakes#task#7`, `pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1` and `...#task#4`.
4. Cause 2: replay fixture `pricing-ecc-traj-upstream-lookup-page-token-and-os-split` step `task#3` — the operating-system-split lookup. The response's `NextToken` matches the recording but `PriceList[0]` is a different offer document.
5. After the fix, re-replay all five steps (both clusters) and require every one to pass; a pass on cluster 1 alone does not close cause 2, which has no diverging token.
