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
Issue-Commit: 94a7e18bff1b63d47cb8bfff88f3699100322621

# GetProducts serves the wrong first offer document for a filtered price lookup

> _Note: this issue was identified against the code base at commit `94a7e18bff1b63d47cb8bfff88f3699100322621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProducts

## Description
GetProducts answers 200 for the recorded price lookups, but the product-offer document it publishes at PriceList[0] is not the one the recording publishes there, and on one cluster the continuation token it mints beside it is wrong too. Two causes, both on `pricing` / GetProducts.

Cause 1 of 2: the first page of a filtered EC2 price lookup publishes a different offer document AND a different NextToken.

* AWS: recorded behavior only. The model types a PriceList element only as text of media type application/json (Smithy: GetProducts output PriceList -> PriceListJsonItems; smithy_query query="operation", operation="GetProducts" states nothing about which product a page opens at), and GetProducts is documented as "Returns a list of all products that match the filter criteria", paginated with inputToken/outputToken NextToken, items PriceList, pageSize MaxResults. The recording shows the status 200 answer to these filter sets opening at the Compute Instance offer for the SMALLEST size of the selected instance family in the selected Region/platform/tenancy/capacity combination — in these fixtures the t3.nano, us-east-1, Linux, Shared, Used product (recorded sku K7ERD2Q28HHU97DT, productFamily "Compute Instance", terms.OnDemand keyed <sku>.JRTCKXETXF with a single Hrs dimension <sku>.JRTCKXETXF.6YS6EN2CT7 at beginRange "0" / endRange "Inf", terms.Reserved keyed <sku>.<offerTermCode>, publication-dated effectiveDate 2026-10-01T00:00:00Z) — and a NextToken that names the boundary of exactly that selection. The sku, rate codes, offer term codes and instance values above are the VARIABLE parts, derived from the request's filters and the catalog's seeded publication; the fixed part of the requirement is that the page opens at the first product of the selection the filters make and that the NextToken names that selection's boundary.
* Emulator: the replay reports verdict=mismatch, expected_status 200 / actual_status 200, with divergence key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]` and detail `$.PriceList[0]: value_mismatch`. So PriceList[0] is a different document from the recorded t3.nano offer, and $.NextToken is not the recorded token — the emulator resolves these filters to a different selection (a different first member, and a different number of members behind the page, since the token it mints or omits does not agree with the recorded one). No other PriceList index is reported as diverging, so the body is not merely shifted by one: the page the emulator opens is a different page of a different selection.
* Why: a client that reads the first offer of a filtered price lookup gets the price of the wrong product — the wrong instance size, platform or capacity status — and bills or right-sizes against it. Because the NextToken diverges too, a client that pages the lookup either cannot continue the recorded walk at all or walks a different selection, so the remainder of its price query silently covers different products.
* Fix: the GetProducts handler's filter-selection and pagination path — `filter_matches` / the matched-set construction and the `condition_set_fingerprint` + `paginate` call in the operation's handler, and the catalog order those run over. The seeded attribute values themselves agree with the recording (the derived shape attributes for t3.nano/t3.micro reproduce the recorded dedicatedEbsThroughputDescription "43 Mbps"/"87 Mbps", networkPerformance "Up to 5 Gigabit", normalizationSizeFactor 0.25/0.5 and the Skylake processorFeatures exactly), and the publication instant is a seeded constant rather than a clock read, so this is a selection/ordering defect and not a per-run value difference.
* Traces: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4 (representative), pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cause 2 of 2: a CONTINUED page of the same walk publishes a different offer document while its own NextToken agrees.

* AWS: recorded behavior only, same modelled contract as above. The recording's continued page — the request that carries the NextToken the previous step answered with — publishes the NEXT product of the same selection, in these fixtures the t3.micro, us-east-1, Linux, Shared, Used Compute Instance offer (recorded sku CRAJUW7BTXFMT2UJ, memory "1 GiB", OnDemand rate description "$0.0104 per On Demand Linux t3.micro Instance Hour", a terms.Reserved term keyed <sku>.MZU6U2429S whose dimensions include a "Quantity"-unit "Upfront Fee"). The requirement is that a page continued at a boundary holds exactly the products behind that boundary, in the selection's one published order; the sku, instance type and amounts are values from the request and the seeded catalog, not part of the requirement.
* Emulator: verdict=mismatch, expected_status 200 / actual_status 200, divergence key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`, detail `$.PriceList[0]: value_mismatch`. Here the answer's own NextToken is NOT reported as diverging — the emulator accepts the boundary and reports the same continuation — yet the single offer document it publishes at that boundary is not the recorded one. So the boundary arithmetic agrees while the member the selection holds at that boundary does not.
* Why: a client that walks a price list page by page reads a consistent-looking pagination sequence whose contents are wrong, which is worse than a refused token: it cannot detect that it has read the wrong offer, and a price comparison across sizes or operating systems built from the walk is wrong in every page.
* Fix: the same GetProducts selection/order path as Cause 1 — the order the matched set is published in, as read by `paginate` from the catalog's product order, rather than the token codec (which this cause shows agreeing).
* Traces: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

No open issue covers either cause: the open `pricing`-named issues are for bcm-pricing-calculator, pricing-plan-manager and billingconductor, not for the Price List API (sdkId Pricing), and neither cluster carries a stub_path or an owned_by.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, bootstrap_signal=false, 40 steps, 34 passed, 5 mismatched, 1 blocked, score 85.0%) reported exactly two divergence clusters, both service=pricing, operation=GetProducts, verdict=mismatch:

Cluster 1 (4 affected steps) — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.NextToken,$.PriceList[0]`; expected_status 200, actual_status 200.
  Expected PriceList[0]: the Compute Instance offer document for sku K7ERD2Q28HHU97DT — product.attributes instanceType "t3.nano", regionCode "us-east-1", location "US East (N. Virginia)", operatingSystem "Linux", tenancy "Shared", capacitystatus "Used", operation "RunInstances", preInstalledSw "NA", licenseModel "No License required", memory "0.5 GiB", vcpu "2", normalizationSizeFactor "0.25", dedicatedEbsThroughput "Up to 2085 Mbps", dedicatedEbsThroughputDescription "43 Mbps", networkPerformance "Up to 5 Gigabit"; serviceCode "AmazonEC2"; terms.OnDemand["K7ERD2Q28HHU97DT.JRTCKXETXF"] with priceDimension "K7ERD2Q28HHU97DT.JRTCKXETXF.6YS6EN2CT7", unit "Hrs", beginRange "0", endRange "Inf", pricePerUnit.USD "0.0052000000", effectiveDate "2026-10-01T00:00:00Z"; terms.Reserved["K7ERD2Q28HHU97DT.4NA7Y494T4"] with description "Linux/UNIX (Amazon VPC), t3.nano reserved instance applied".
  Actual: a different document at PriceList[0] (value_mismatch) AND a NextToken that differs from the recorded one.
  affected: pricing-ecc-traj-ec2-vocabulary-in-price-filters#task#4, pricing-ecc-traj-get-products-request-mistakes#task#7, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1, pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#4.

Cluster 2 (1 affected step) — divergence_key `service=pricing|GetProducts|status=200->200|keys=$.PriceList[0]`; expected_status 200, actual_status 200.
  Expected PriceList[0]: the Compute Instance offer document for sku CRAJUW7BTXFMT2UJ — instanceType "t3.micro", memory "1 GiB", normalizationSizeFactor "0.5", dedicatedEbsThroughputDescription "87 Mbps", same Region/platform/tenancy/capacity as above; terms.OnDemand["CRAJUW7BTXFMT2UJ.JRTCKXETXF"] description "$0.0104 per On Demand Linux t3.micro Instance Hour", pricePerUnit.USD "0.0104000000"; terms.Reserved["CRAJUW7BTXFMT2UJ.MZU6U2429S"] with a "Quantity"-unit "Upfront Fee" dimension "CRAJUW7BTXFMT2UJ.MZU6U2429S.2TG2D8R56U".
  Actual: a different document at PriceList[0] (value_mismatch); $.NextToken is NOT among the diverging keys for this cluster.
  affected: pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#3.

Supporting source evidence that this is a selection/order defect and not drift in the seeded data or a per-run value:
  services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs:1914 pins CATALOG_PUBLICATION_DATE = "2026-10-01T00:00:00Z" as a seeded constant (never read from the serving clock), which is exactly the effectiveDate/publicationDate the recordings expect.
  services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs:1091 encode_next_token is hex("<offset>:<digest over fingerprint+offset>") — purely deterministic, carrying no timestamp or request id, so a diverging NextToken is a diverging selection boundary and not a per-run value.
  services/service-com-amazonaws-pricing-awspricelistservice/src/state/instance_shapes.rs:212 dedicated_ebs_throughput and :178 network_performance reproduce the recorded "Up to 2085 Mbps"/"43 Mbps" (t3.nano) and "87 Mbps" (t3.micro) values exactly, and src/state.rs:2110-2111 seeds the recorded t3.nano/t3.micro rates (0.0052 / 0.0104 per hour), so the published attribute inventory and amounts agree with the recording.
  services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_products.rs:227-273 is the matched-set + fingerprint + paginate path that decides WHICH product a page opens at.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture pricing-ecc-traj-ec2-vocabulary-in-price-filters, step task#4 — a GetProducts call on ServiceCode=AmazonEC2 with the fixture's recorded Filters. Compare the response body's PriceList[0] and NextToken against the recorded ones: PriceList[0] is expected to be the sku K7ERD2Q28HHU97DT t3.nano/us-east-1/Linux/Shared/Used Compute Instance offer document and NextToken the token naming that selection's boundary; the emulator answers 200 with a different document and a different (or absent/extra) NextToken. The same divergence reproduces on pricing-ecc-traj-get-products-request-mistakes#task#7 and pricing-ecc-traj-upstream-lookup-page-token-and-os-split#task#1 and #task#4.
4. Cause 2: replay fixture pricing-ecc-traj-upstream-lookup-page-token-and-os-split, step task#3 — the continued page of that walk (the GetProducts call carrying the NextToken from the preceding step). The response's NextToken matches the recording, but PriceList[0] is a different offer document from the recorded sku CRAJUW7BTXFMT2UJ t3.micro offer.
5. Both steps come back verdict=mismatch with expected_status 200 and actual_status 200; re-replay both fixture#step pairs to confirm a fix.
