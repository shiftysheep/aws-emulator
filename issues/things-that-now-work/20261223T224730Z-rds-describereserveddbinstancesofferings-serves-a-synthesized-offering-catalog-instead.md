Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-reserved-db-instances-offerings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-reserved-db-instances-offerings
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 09f9f1e4b7f1904aef7de3031aa8fad959a62fbe

# rds DescribeReservedDBInstancesOfferings serves a synthesized offering catalog instead of AWS's published reserved-instance offerings

## Resolution

Cause 2 is NOT A DEFECT against the current code base: the catalogue publishes BOTH terms
(`31536000` and `94608000`) for every DB instance class, product description, payment option and
deployment shape it publishes, and the `Duration` filter selects on the row's own term in both the
years and the seconds spelling. The report's "the 3-year term is absent" reading is a positional
artifact of comparing the recorded order position by position. A new suite
(`tests/all/reserved_offering_catalog_reference_data.rs`) pins it over a table of ten
class/description cells — eight the issue did not cite — each asserted to publish the whole cross
product of both terms, all three payment options and both deployment shapes, with every row
resolving back through the `ReservedDBInstancesOfferingId` it carries, and the whole catalogue
identical row for row between two independently standing emulators.

Cause 1 is DECLINED, on the grounds the same replay key was declined on before
(20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md,
20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md,
20261205T211429Z-rds-3-net-new-catalog-and-parameter-read.md): the model fixes the SHAPE of
`ReservedDBInstancesOffering` and states no values, AWS's reserved-instance price list is published
outside this API and moves by Region and by date, and each recorded `ReservedDBInstancesOfferingId`
is a service-minted opaque UUID no rule reproduces — so the only way to carry the recorded ids and
dollar amounts is to write one run's values into the handler. The catalogue is instead held to being
reference data: derived once from the dimensions a reservation is bought along, complete over them,
the same on every call and in every run, with ids that resolve back to their own row and prices
whose published RELATIONS (term, payment option, deployment shape, class and engine) the suites pin.

> _Note: this issue was identified against the code base at commit `09f9f1e4b7f1904aef7de3031aa8fad959a62fbe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedDBInstancesOfferings

## Description
DescribeReservedDBInstancesOfferings is a pure reference/catalog read: for a given region it returns AWS's published set of reserved DB instance offerings, each identified by a stable ReservedDBInstancesOfferingId, with the published Duration / FixedPrice / UsagePrice / RecurringCharges for that (DBInstanceClass, ProductDescription, OfferingType, MultiAZ, Duration) combination. The emulator instead manufactures offering rows at request time: it invents an offering id per call-shape, computes its own prices, and only ever emits the 1-year term, so every row of the catalog diverges from what AWS serves. This is the same class of defect already filed for other services' catalog reads (see open issues "opensearch ListInstanceTypeDetails and DescribeReservedInstanceOfferings serve synthesized catalog rows instead of AWS's published ones", "elasticache reference catalogs serve invented content..." and "redshift read paths publish emulator-synthesized values..."); neither of those covers rds, so this is net-new.

Cause 1 of 2: DescribeReservedDBInstancesOfferings returns invented offering ids and invented prices (fixture rds-catalog-describe-reserved-db-instances-offerings, step task#1; same cluster also task#2, task#6, task#7).
AWS: Smithy: DescribeReservedDBInstancesOfferings -> ReservedDBInstancesOfferingMessage.ReservedDBInstancesOfferings (ReservedDBInstancesOfferingList), paginated by Marker/MaxRecords, sole modeled error ReservedDBInstancesOfferingNotFoundFault (awsQueryError ReservedDBInstancesOfferingNotFound, HTTP 404). The model does not enumerate catalog content, so: recorded behavior only — the recording shows a 200 whose offerings carry AWS's published values, e.g. a db.r5.large / aurora-mysql / Partial Upfront / 1-year row with a fixed, region-stable ReservedDBInstancesOfferingId, FixedPrice 707.0 and RecurringCharges.RecurringCharge.RecurringChargeAmount 0.081, and an All Upfront row with FixedPrice 1385.0 and RecurringChargeAmount 0.0. The requirement is the catalog itself (the id and the price triple per offering combination), not the particular numbers of one recording.
Emulator: answers 200 with the right envelope and the right member names, but every offering row is generated: for the same aurora-mysql db.r5.large Partial Upfront 1-year combination it returns a different ReservedDBInstancesOfferingId and FixedPrice 423.84 / RecurringChargeAmount 0.04838 in place of 707.0 / 0.081, and for All Upfront FixedPrice 812.37 in place of 1385.0. Replay reports each expected offering as missing, i.e. no row in the response matches any published offering.
Why: a client that reads this catalog to price or to purchase a reservation gets prices that exist nowhere in AWS, and the ReservedDBInstancesOfferingId it carries forward into PurchaseReservedDBInstancesOffering/DescribeReservedDBInstancesOfferings(ReservedDBInstancesOfferingId=...) is not an id AWS would ever issue, so cost estimates and reservation workflows written against AWS are wrong against the emulator and are not reproducible between runs.
Fix: the DescribeReservedDBInstancesOfferings handler's offering source — replace the per-request synthesis with a fixed reference catalog keyed by (DBInstanceClass, ProductDescription, OfferingType, MultiAZ, Duration) carrying the published id and price fields, and have the handler filter that catalog by the request's ReservedDBInstancesOfferingId/DBInstanceClass/Duration/ProductDescription/OfferingType/MultiAZ/Filters rather than fabricate rows to match the query.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (also #task#2, #task#6, #task#7).

Cause 2 of 2: the synthesized catalog omits the 3-year term entirely, so Duration-bearing queries come back with 1-year rows (fixture rds-catalog-describe-reserved-db-instances-offerings, step task#3; same cluster also task#4, task#5).
AWS: recorded behavior only (the model types Duration as a String input filter and a member of ReservedDBInstancesOffering, and states nothing about which terms exist). The recording shows the mariadb db.r5.large catalog containing both the 1-year term (Duration 31536000) and the 3-year term (Duration 94608000) — e.g. an All Upfront 3-year row with Duration 94608000 and FixedPrice 2287.0 — and each with its own published offering id.
Emulator: for the same query it emits only Duration 31536000 rows: where the recording's second offering is the 94608000 term, the emulator returns a 31536000 row (with an invented id and FixedPrice 676.97), and likewise every mariadb row's id and price diverge (Partial Upfront 1-year: FixedPrice 353.2 / RecurringChargeAmount 0.04032 instead of 578.0 / 0.066).
Why: a client enumerating terms sees no 3-year reservation at all, and a client filtering on Duration=94608000 either gets nothing or gets 1-year rows mislabelled by the generator; both make the emulator's reservation surface structurally different from AWS's.
Fix: same component as cause 1 — the reference catalog must include every published term (1-year and 3-year) per instance class/product/offering type, and Duration filtering must select from it instead of driving generation.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (also #task#4, #task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Two divergence clusters, both service=rds, operation=DescribeReservedDBInstancesOfferings, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty and owned_by empty (net-new, not owned by any open issue).

Cluster 1 — fixture rds-catalog-describe-reserved-db-instances-offerings, step task#1 (affected_count 4: task#1, task#2, task#6, task#7):
  $...ReservedDBInstancesOfferings.ReservedDBInstancesOffering[0]: missing
    expected {'Duration': '31536000', 'UsagePrice': '0.0', 'MultiAZ': 'false', 'OfferingType': 'Partial Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.081'}}, 'DBInstanceClass': 'db.r5.large', 'ReservedDBInstancesOfferingId': '059c43ef-0c5d-4d1c-b35b-818cc1639929', 'CurrencyCode': 'USD', 'FixedPrice': '707.0', 'ProductDescription': 'aurora-mysql'}
    got      {'ReservedDBInstancesOfferingId': '4a9ff21e-6a6d-5554-40ad-0d675d13bcba', 'DBInstanceClass': 'db.r5.large', 'Duration': '31536000', 'FixedPrice': '423.84', 'UsagePrice': '0.0', 'CurrencyCode': 'USD', 'ProductDescription': 'aurora-mysql', 'OfferingType': 'Partial Upfront', 'MultiAZ': 'false', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.04838', 'RecurringChargeFrequency': 'Hourly'}}}
  $...ReservedDBInstancesOffering[1]: missing — expected All Upfront FixedPrice '1385.0' (id 2f2dc729-cdb0-4071-9edf-f9931fbc4803), got FixedPrice '812.37' (id ecca10e5-d7ba-5d39-f6c7-e19a00be96b9). All 24 offering indices [0]..[23] are reported missing.

Cluster 2 — fixture rds-catalog-describe-reserved-db-instances-offerings, step task#3 (affected_count 3: task#3, task#4, task#5):
  $...ReservedDBInstancesOffering[0]: missing — expected mariadb Partial Upfront, Duration '31536000', FixedPrice '578.0', RecurringChargeAmount '0.066' (id 217f6eda-ba90-4826-85bd-ac31c5453a4f); got FixedPrice '353.2', RecurringChargeAmount '0.04032' (id 60b385a5-c42e-e4e0-650d-03fac63ee1b9).
  $...ReservedDBInstancesOffering[1]: missing — expected Duration '94608000' (3-year) All Upfront FixedPrice '2287.0' (id 28114f05-75f4-474d-8ee6-909196e456e2); got Duration '31536000', FixedPrice '676.97' (id 8650c285-8e58-fc13-a458-472ebdecd010). All 12 offering indices [0]..[11] are reported missing.

The ids, prices and dollar amounts above are the recorded instance of the catalog, used here as evidence that no returned row corresponds to a published offering; the requirement is that the served catalog is AWS's published one (stable ids, published Duration/FixedPrice/UsagePrice/RecurringCharges, both 1-year and 3-year terms), not these literal values.

Smithy (services/service-com-amazonaws-rds-amazonrdsv19): DescribeReservedDBInstancesOfferings input ReservedDBInstancesOfferingId/DBInstanceClass/Duration/ProductDescription/OfferingType/MultiAZ/Filters/MaxRecords/Marker; output ReservedDBInstancesOfferingMessage{Marker, ReservedDBInstancesOfferings}; paginated(inputToken=Marker, outputToken=Marker, items=ReservedDBInstancesOfferings, pageSize=MaxRecords); error ReservedDBInstancesOfferingNotFoundFault (awsQueryError ReservedDBInstancesOfferingNotFound, HTTP 404).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture rds-catalog-describe-reserved-db-instances-offerings step task#1 — a query:DescribeReservedDBInstancesOfferings POST (Query protocol, API version 2014-10-31) for the recorded DBInstanceClass/ProductDescription selection. Observe HTTP 200 whose ReservedDBInstancesOffering rows carry generated ReservedDBInstancesOfferingId values and generated FixedPrice/RecurringChargeAmount, so none of the published offerings is present. Same for task#2, task#6, task#7.
4. Cause 2: replay the same fixture step task#3 (mariadb selection). Observe that every returned row has Duration 31536000 — the published 3-year rows (Duration 94608000) are absent — and the prices/ids again do not match the published catalog. Same for task#4, task#5.
5. Expected in both cases: the response's offerings are the region's published reserved-DB-instance offerings, with stable offering ids, both the 1-year and 3-year terms, and the published FixedPrice/UsagePrice/RecurringCharges per offering, filtered by the request's ReservedDBInstancesOfferingId/DBInstanceClass/Duration/ProductDescription/OfferingType/MultiAZ/Filters.
