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
Issue-Commit: 3afb168d6c0b738d646ede5c01d42ca374b8ecbf

# pricing GetProducts serves a page whose first offer document and continuation token diverge from the recorded response

> _Note: this issue was identified against the code base at commit `3afb168d6c0b738d646ede5c01d42ca374b8ecbf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts answers HTTP 200 for these requests, but the PAGE it serves is not the page the recorded Price List API served for the same request: the offer document at PriceList[0] differs, and where products remain behind the page the NextToken differs too. 2 causes are bundled here; both are the same fault family (the page this operation composes for a selection of the seeded AmazonEC2 catalog), both are on service `pricing`, and both must be closed before this issue is submitted.

Cause 1 of 2: the page's first offer document AND its continuation token both diverge (4 replayed steps across 3 fixtures; fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4).
  AWS: GetProducts is modelled `@paginated(inputToken: NextToken, outputToken: NextToken, items: PriceList, pageSize: MaxResults)` with `GetProductsMaxResults` range 1..100 (Smithy: services/service-com-amazonaws-pricing-awspricelistservice/smithy-model/com-amazonaws-pricing-awspricelistservice.json, GetProducts closure). `PriceList` is `PriceListJsonItems`, a list of `SynthesizedJsonPriceListJsonItem` (@mediaType application/json), so each element is a whole aws_v1 product-offer document. The model says nothing about WHICH product opens a page or what a token encodes, so for the page's identity this is recorded behavior only: the recording answers this request with a PriceList whose first element is the Compute Instance offer document for the catalog's SMALLEST selected instance type (the t3.nano/Linux/us-east-1/Shared/Used product), carrying `product.productFamily`, the full published `product.attributes` inventory, `product.sku`, `serviceCode`, and `terms` with both an `OnDemand` and a `Reserved` block keyed by `<sku>.<offerTermCode>` and `<sku>.<offerTermCode>.<rateCode>`; alongside it the recording returns a NextToken naming the boundary the remaining products continue at. Status 200, no error code, no message.
  Emulator: returns 200 with a PriceList whose element 0 is a DIFFERENT document from the recorded one, and a NextToken that is not the recorded one (replay verdict `mismatch`, divergence key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`, detail `$.PriceList[0]: value_mismatch`). Every other element of the page matches, so the divergence is confined to the product the page OPENS at and to the boundary its token names, not to the document template in general.
  Why: a client that reads a price for a filtered lookup reads the WRONG product's rate — silently, because the answer is a successful 200 whose shape is right — and a client that pages with the returned token resumes at a boundary other than the one the page ended at, so it re-reads or skips products while believing it walked the selection once.
  Fix: the GetProducts handler's selection-to-page composition and its token minting — the published order the selection is read in and the offer document composed for the product that order puts first, plus the continuation token derived from the page boundary.
  Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative), pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 of 2: on a page that ends the walk (no continuation token on either side), the first offer document still diverges (1 replayed step; fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3).
  AWS: same modelled contract as above; for the page's identity, recorded behavior only. The recording answers this continued lookup with a PriceList whose first element is the offer document of the next instance type in the selection's published order (the t3.micro/Linux/us-east-1 Compute Instance product), with the same member layout (`product`/`serviceCode`/`terms`, OnDemand plus Reserved terms including the one-off Upfront Fee dimension stated as a `Quantity`), and with NO NextToken, because nothing remains behind the page. Status 200, no error code, no message.
  Emulator: returns 200 and the correct token state (NextToken does not diverge here), but PriceList[0] is again a different document from the recorded one (divergence key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`, detail `$.PriceList[0]: value_mismatch`). That this cause diverges WITHOUT the token diverging shows the page-content fault is independent of the token fault in cause 1 and has to be closed on its own.
  Why: the product a continued page resumes at is the one a paging client attributes the next prices to; serving a different document there means a walk of the catalog reports prices against the wrong products even when the pagination itself terminates correctly.
  Fix: the same GetProducts page composition — specifically the offer document built for a product reached mid-walk (the product block's attributes and sku, and the OnDemand/Reserved term and rate-code keys derived from it).
  Traces: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

No open issue covers Price List GetProducts: the open `pricing`-matching issues are for bcm-pricing-calculator, pricing-plan-manager and billingconductor, which are different services. Neither cluster was reported with a stub_path or an owned_by.

## Evidence
Replay of trace set simparity-wire-aws-v1: 40 steps, 34 passed, 5 mismatched, score 85.0%, emulator_up=true (health 200, data listener accepts). Both divergences are service=pricing, operation=GetProducts, verdict=mismatch, expected_status=200, actual_status=200.

Cause 1 — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`, detail `$.PriceList[0]: value_mismatch`.
Expected PriceList[0] (recorded, abridged): {"product":{"productFamily":"Compute Instance","attributes":{"instanceType":"t3.nano","memory":"0.5 GiB","vcpu":"2","operatingSystem":"Linux","regionCode":"us-east-1","location":"US East (N. Virginia)","tenancy":"Shared","capacitystatus":"Used","usagetype":"BoxUsage:t3.nano","normalizationSizeFactor":"0.25","dedicatedEbsThroughput":"Up to 2085 Mbps","dedicatedEbsThroughputDescription":"43 Mbps","networkPerformance":"Up to 5 Gigabit","physicalProcessor":"Intel Skylake E5 2686 v5","clockSpeed":"3.1 GHz",...},"sku":"K7ERD2Q28HHU97DT"},"serviceCode":"AmazonEC2","terms":{"OnDemand":{"K7ERD2Q28HHU97DT.JRTCKXETXF":{"priceDimensions":{"K7ERD2Q28HHU97DT.JRTCKXETXF.6YS6EN2CT7":{"unit":"Hrs","endRange":"Inf","beginRange":"0","description":"$0.0052 per On Demand Linux t3.nano Instance Hour","pricePerUnit":{"USD":"0.0052000000"}}},"effectiveDate":"2026-10-01T00:00:00Z","offerTermCode":"JRTCKXETXF","termAttributes":{}}},"Reserved":{...}}}
Actual: a 200 whose PriceList[0] is a different document, and a NextToken different from the recorded one. All other PriceList elements of the page matched (only $.NextToken and $.PriceList[0] are listed as differing keys).
Affected steps (4): pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`, detail `$.PriceList[0]: value_mismatch`.
Expected PriceList[0] (recorded, abridged): the t3.micro/Linux/us-east-1 Compute Instance document, sku CRAJUW7BTXFMT2UJ, memory "1 GiB", usagetype "BoxUsage:t3.micro", normalizationSizeFactor "0.5", dedicatedEbsThroughputDescription "87 Mbps", OnDemand dimension "$0.0104 per On Demand Linux t3.micro Instance Hour" with pricePerUnit USD "0.0104000000", effectiveDate "2026-10-01T00:00:00Z", plus a Reserved block whose term CRAJUW7BTXFMT2UJ.MZU6U2429S carries an "Upfront Fee" dimension of unit Quantity. No NextToken on either side.
Actual: 200 with a different PriceList[0]; NextToken agreed.
Affected steps (1): pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

Corroborating checkout reading (component pointers, not requirements): the offer-document layout is composed in services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs offer_document() (lines ~1531-1550, members product/serviceCode/terms/version/publicationDate), the OnDemand/Reserved terms in on_demand_term()/reserved_terms() (~1554-1616), the SKU in sku() (~1418), the published order in published_instance_order() (~3052-3062), and the page/token in paginate() (~1128) as called from src/ops/get_products.rs (~lines 263-283).

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4 — a GetProducts lookup over ServiceCode=AmazonEC2 with EC2-vocabulary Filters. Compare the response's PriceList[0] and NextToken with the recorded response: the first offer document and the continuation token both differ while the status stays 200. The same divergence reproduces at pricing-ecc-traj-get-products-request-mistakes#task#7 and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4.
4. Cause 2: fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3 — a continued GetProducts page that ends the walk. NextToken agrees (absent on both sides) but PriceList[0] still differs from the recorded offer document.
5. Both steps report verdict=mismatch with expected_status=200 and actual_status=200.
