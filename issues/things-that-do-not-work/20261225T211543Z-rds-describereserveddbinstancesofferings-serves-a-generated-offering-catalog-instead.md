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
Issue-Commit: 40f80425696b381936555e2ef508c47f971e3070

# rds DescribeReservedDBInstancesOfferings serves a generated offering catalog instead of AWS's published reserved-instance offerings

> _Note: this issue was identified against the code base at commit `40f80425696b381936555e2ef508c47f971e3070`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedDBInstancesOfferings

## Description
The emulator answers DescribeReservedDBInstancesOfferings with rows it synthesizes at request time rather than with AWS's reserved-DB-instance offering catalog. Both status codes are 200 and the envelope/XML shape is correct, so the defect is entirely in the catalog content the read path publishes. This issue bundles 2 net-new causes, both on service `rds`, both on DescribeReservedDBInstancesOfferings.

Cause 1 of 2 — the offering rows are generated, not catalog rows (fixture `rds-catalog-describe-reserved-db-instances-offerings`, step `task#1`; the same cluster also covers steps task#2, task#6 and task#7).
AWS: DescribeReservedDBInstancesOfferings is a pure reference read. It returns the published, account-independent offering catalog for the requested DBInstanceClass / ProductDescription / OfferingType / Duration / MultiAZ selection; for one (class, engine, duration, offering-type, MultiAZ) tuple there is exactly one offering, with the published FixedPrice, UsagePrice, CurrencyCode and RecurringCharges for that tuple. Smithy: DescribeReservedDBInstancesOfferings input {ReservedDBInstancesOfferingId, DBInstanceClass, Duration, ProductDescription, OfferingType, MultiAZ, Filters, MaxRecords, Marker} -> output ReservedDBInstancesOfferingMessage{Marker, ReservedDBInstancesOfferings}; ReservedDBInstancesOffering{ReservedDBInstancesOfferingId:String, DBInstanceClass:String, Duration:Integer ("duration of the offering in seconds"), FixedPrice:Double ("the fixed price charged for this offering"), UsagePrice:Double, CurrencyCode:String, ProductDescription:String ("the database engine used by the offering"), OfferingType:String, MultiAZ:Boolean, RecurringCharges:RecurringChargeList}; error ReservedDBInstancesOfferingNotFoundFault (awsQueryError ReservedDBInstancesOfferingNotFound, HTTP 404). The model does not enumerate the catalog values themselves, so for the specific prices this is recorded behavior only: the recording shows that for db.r5.large / aurora-mysql / 1-year (Duration 31536000) / Partial Upfront / MultiAZ false, AWS publishes FixedPrice 707.0 with a RecurringCharge of 0.081 USD Hourly, and for the All Upfront variant of the same tuple FixedPrice 1385.0 with RecurringChargeAmount 0.0.
Emulator: for that same tuple it emitted FixedPrice 423.84 and RecurringChargeAmount 0.04838, and for the All Upfront variant FixedPrice 812.37 — i.e. every money field is computed from the instance class rather than read from a catalog, and every ReservedDBInstancesOfferingId is a synthesized token (the replay shows ids such as 4a9ff21e-6a6d-5554-40ad-0d675d13bcba and ecca10e5-d7ba-5d39-f6c7-e19a00be96b9 where AWS returns its own catalog ids). The ids themselves are per-deployment values and are not the requirement here; the requirement is that the row set, its offering types and its prices come from a fixed catalog instead of being derived per request, so that the row at a given position matches AWS for the same selection.
Why: the whole point of this API is cost planning. A client that prices a reservation (or that resolves a ReservedDBInstancesOfferingId here and passes it to PurchaseReservedDBInstancesOffering) against the emulator gets numbers that exist nowhere in AWS's pricing, so any cost calculation, budgeting test or golden-file assertion built on it is wrong while reporting success.
Fix: the reserved-offering catalog backing the rds DescribeReservedDBInstancesOfferings handler — replace the per-request price/id derivation with a fixed catalog table keyed by (DBInstanceClass, ProductDescription, Duration, OfferingType, MultiAZ) that the handler filters, rather than generates.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (representative; cluster also covers #task#2, #task#6, #task#7).

Cause 2 of 2 — only 1-year offerings are ever emitted; the 3-year duration is missing from the catalog (fixture `rds-catalog-describe-reserved-db-instances-offerings`, step `task#3`; the same cluster also covers steps task#4 and task#5).
AWS: the catalog carries both reservation terms for a class/engine: 1-year (Duration 31536000 seconds) and 3-year (Duration 94608000 seconds), each with its own offering types and prices. Smithy: ReservedDBInstancesOffering.Duration is an Integer documented as "the duration of the offering in seconds", and DescribeReservedDBInstancesOfferingsMessage.Duration selects on it. Recorded behavior: for db.r5.large / mariadb the recording contains a 3-year All Upfront row with Duration 94608000 and FixedPrice 2287.0 alongside the 1-year Partial Upfront row (Duration 31536000, FixedPrice 578.0, RecurringChargeAmount 0.066).
Emulator: at the position where the 3-year row belongs it returned Duration 31536000 (FixedPrice 676.97, OfferingType All Upfront) — the generator only ever produces the 1-year term, so no 3-year offering exists at all and a Duration=94608000 selection can never be satisfied.
Why: a client that enumerates terms to compare 1-year against 3-year pricing, or that explicitly requests the 3-year offering, silently receives 1-year rows labelled with the 1-year duration. It never sees an empty result or ReservedDBInstancesOfferingNotFoundFault, so the missing term looks like a priced answer and a 3-year reservation flow cannot be exercised.
Fix: same component — the reserved-offering catalog and the Duration selection in the rds DescribeReservedDBInstancesOfferings handler must carry and honour both the 31536000 and 94608000 terms.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (representative; cluster also covers #task#4, #task#5).

Related but NOT covering: open issues 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md (redshift reserved-node offerings), 20261223T104954Z-elasticache-reference-catalogs-serve-invented-content-for-engine.md, 20261224T013056Z-opensearch-catalog-reads-serve-generated-rows-listinstancetypedetails-and.md and 20261225T060506Z-medialive-read-only-catalogs-answer-with-generated-rows.md report the same class of defect in other services; none of them carries the rds replay key, so this one is net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Two divergence clusters, both verdict=mismatch, both expected_status 200 / actual_status 200, both service=rds, operation=DescribeReservedDBInstancesOfferings, no stub_path, no owned_by.

Cluster 1 — fixture rds-catalog-describe-reserved-db-instances-offerings, step task#1 (affected_count 4: task#1, task#2, task#6, task#7):
  $...ReservedDBInstancesOfferings.ReservedDBInstancesOffering[0]: missing
    expected {'Duration': '31536000', 'UsagePrice': '0.0', 'MultiAZ': 'false', 'OfferingType': 'Partial Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.081'}}, 'DBInstanceClass': 'db.r5.large', 'ReservedDBInstancesOfferingId': '059c43ef-0c5d-4d1c-b35b-818cc1639929', 'CurrencyCode': 'USD', 'FixedPrice': '707.0', 'ProductDescription': 'aurora-mysql'}
    got      {'ReservedDBInstancesOfferingId': '4a9ff21e-6a6d-5554-40ad-0d675d13bcba', 'DBInstanceClass': 'db.r5.large', 'Duration': '31536000', 'FixedPrice': '423.84', 'UsagePrice': '0.0', 'CurrencyCode': 'USD', 'ProductDescription': 'aurora-mysql', 'OfferingType': 'Partial Upfront', 'MultiAZ': 'false', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.04838', 'RecurringChargeFrequency': 'Hourly'}}}
  $...ReservedDBInstancesOffering[1]: missing
    expected FixedPrice '1385.0', OfferingType 'All Upfront', RecurringChargeAmount '0.0'
    got      FixedPrice '812.37', OfferingType 'All Upfront', RecurringChargeAmount '0.0'
  The cluster's divergence_key lists every index [0]..[23] as diverging, i.e. the entire 24-row page is generated.

Cluster 2 — fixture rds-catalog-describe-reserved-db-instances-offerings, step task#3 (affected_count 3: task#3, task#4, task#5):
  $...ReservedDBInstancesOffering[0]: missing
    expected {'Duration': '31536000', 'OfferingType': 'Partial Upfront', 'RecurringChargeAmount': '0.066', 'DBInstanceClass': 'db.r5.large', 'CurrencyCode': 'USD', 'FixedPrice': '578.0', 'ProductDescription': 'mariadb'}
    got      FixedPrice '353.2', RecurringChargeAmount '0.04032'
  $...ReservedDBInstancesOffering[1]: missing
    expected {'Duration': '94608000', 'OfferingType': 'All Upfront', 'FixedPrice': '2287.0', 'ProductDescription': 'mariadb', 'RecurringChargeAmount': '0.0'}
    got      {'Duration': '31536000', 'OfferingType': 'All Upfront', 'FixedPrice': '676.97', ...}
    -> the 3-year term (Duration 94608000) never appears in any emulator response; every row carries 31536000.
  divergence_key lists indices [0]..[11] as diverging.

Fixed vs variable parts: Duration (31536000 / 94608000), CurrencyCode ('USD'), OfferingType ('Partial Upfront' / 'All Upfront' / 'No Upfront'), RecurringChargeFrequency ('Hourly') and the member names are fixed catalog text and must match exactly. DBInstanceClass and ProductDescription are echoed from the request selection. FixedPrice, UsagePrice and RecurringChargeAmount are catalog values for the selected tuple and are not per-run. ReservedDBInstancesOfferingId is a per-deployment identifier and the literal recorded UUIDs are NOT asserted as a requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an RDS client at its data listener.
2. Replay fixture `rds-catalog-describe-reserved-db-instances-offerings`, step `task#1`: call DescribeReservedDBInstancesOfferings with DBInstanceClass=db.r5.large, ProductDescription=aurora-mysql. Observe HTTP 200 whose ReservedDBInstancesOffering rows carry FixedPrice 423.84 / RecurringChargeAmount 0.04838 for the 1-year Partial Upfront tuple, where AWS publishes 707.0 / 0.081 — every row in the page is generated from the instance class rather than read from the offering catalog.
3. Replay the same fixture, step `task#3`: call DescribeReservedDBInstancesOfferings for DBInstanceClass=db.r5.large, ProductDescription=mariadb and inspect the Duration of every returned offering. Every row carries Duration 31536000; the 3-year row (Duration 94608000, All Upfront, FixedPrice 2287.0) that AWS returns is absent, and requesting Duration=94608000 explicitly yields no matching offering.
4. Re-replay steps task#1-task#7 of that fixture to confirm the whole catalog page matches AWS after the fix.
