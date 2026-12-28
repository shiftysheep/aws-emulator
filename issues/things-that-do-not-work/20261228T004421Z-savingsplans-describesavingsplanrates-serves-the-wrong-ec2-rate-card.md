Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-queued-plan-delete-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-queued-plan-delete-lifecycle
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|DescribeSavingsPlanRates|2xx->2xx|$.searchResults[*]
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: 8fd93a0940558574b5e745ba7be5a8412c35d800

# savingsplans DescribeSavingsPlanRates serves the wrong EC2 rate-card rows

> _Note: this issue was identified against the code base at commit `8fd93a0940558574b5e745ba7be5a8412c35d800`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlanRates

## Description
Cause 1 of 1: the EC2 rate card DescribeSavingsPlanRates returns does not agree with the recorded card from row 3 onward — the platform rows are ordered differently, each row's `operation` usage-operation code is paired with a different `productDescription`, and the per-row `rate` differs. 26 of the 32 returned rows diverge (searchResults 3,4,5,7,8,9,10-18,20,21,23-31); only rows 0,1,2,6,19,22 agree.
  AWS: DescribeSavingsPlanRates answers 200 with `savingsPlanId` and `searchResults`, one SavingsPlanRate per priced line item, each carrying rate/currency/unit/productType/serviceCode/usageType/operation and the `properties` it is dimensioned by (tenancy, instanceType, region, productDescription). Smithy: DescribeSavingsPlanRates.input savingsPlanId (required), filters, nextToken (length 0..1024, pattern ^[A-Za-z0-9/=\+]+$), maxResults (1..1000); output savingsPlanId/searchResults -> SavingsPlanRateList/nextToken; errors InternalServerException(500)/ResourceNotFoundException(404)/ValidationException(400). The model does not state the card's contents or order — recorded behavior only: the recording fixes, for a given plan and filter, which line item sits at each position and what it costs, and a client pages that list positionally. In the recording, searchResults[3] is the UnusedBox:<instanceType> row for productDescription "Red Hat Enterprise Linux with HA and SQL Server Standard" with operation "RunInstances:1014" and rate "0.61", and searchResults[4] is the BoxUsage:<instanceType> row for "Windows with SQL Server Enterprise" with operation "RunInstances:0102:box" and rate "0.066" (instance type m5.large / region us-east-1 / tenancy shared are request-and-catalog dimensions filling the template, not literals of the requirement; the requirement is the description-to-operation pairing, the row order and each row's rate).
  Emulator: 200 with the right count of rows and right member shape, but different content at those positions: at searchResults[3] it serves productDescription "Red Hat BYOL Linux" / operation "RunInstances:00g0" / rate "0.066", and at searchResults[4] "Red Hat Enterprise Linux" / "RunInstances:0010" / rate "0.087". Its card is generated from the hard-coded EC2_PLATFORMS table in catalog order (unlicensed Linux, then Red Hat BYOL, then RHEL, ...) crossed with EC2_USAGE_TYPES, and it never emits the ":box"-suffixed operation form the recording contains.
  Why: a pricing or cost-modelling client joins a usage line item to the rate that prices it by (usageType, operation, productDescription) and reads `rate` off the matched row; against this emulator the join either misses (the operation code for a platform is not the one AWS publishes, and the ":box" variant is absent entirely) or matches a row priced for a different platform, so the client computes a materially wrong covered cost. A client that pages the card and joins row N positionally lands on the wrong line item from row 3 on.
  Fix: the rate catalog in the savingsplans state — services/service-com-amazonaws-savingsplans-awssavingsplan/src/state.rs, the EC2_PLATFORMS productDescription/operation/licence table (around lines 1399-1489), the EC2_USAGE_TYPES cross product and the row-emitting loop (around lines 1905-1937) that DescribeSavingsPlanRates pages, so the stored order, the description-to-usage-operation pairing and each row's computed rate match the recorded card.
  Traces: savingsplans-queued-plan-delete-lifecycle#task#8.

No open issue covers savingsplans (list_existing_issues 'savingsplans' returned none).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up):
- savingsplans-queued-plan-delete-lifecycle#task#8, DescribeSavingsPlanRates, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1.
- divergence_key: service=savingsplans|DescribeSavingsPlanRates|status=200->200|keys=$.searchResults[10],[11],[12],[13],[14],[15],[16],[17],[18],[20],[21],[23],[24],[25],[26],[27],[28],[29],[30],[31],[3],[4],[5],[7],[8],[9]
- detail, row 3: expected {'rate': '0.61', 'operation': 'RunInstances:1014', 'usageType': 'UnusedBox:m5.large', properties include productDescription 'Red Hat Enterprise Linux with HA and SQL Server Standard'} ; got {'rate': '0.066', 'operation': 'RunInstances:00g0', 'usageType': 'UnusedBox:m5.large', productDescription 'Red Hat BYOL Linux'}.
- detail, row 4: expected {'rate': '0.066', 'operation': 'RunInstances:0102:box', 'usageType': 'BoxUsage:m5.large', productDescription 'Windows with SQL Server Enterprise'} ; got {'rate': '0.087', 'operation': 'RunInstances:0010', 'usageType': 'BoxUsage:m5.large', productDescription 'Red Hat Enterprise Linux'}.
- detail, row 5: expected {'operation': 'RunInstances:0010', productDescription 'Red Hat Enterprise Linux', ...} — i.e. the row the emulator placed at position 4.
Currency 'USD', unit 'Hrs', productType 'EC2' and serviceCode 'AmazonEC2' agree on every row; the divergence is row order, the productDescription/operation pairing and the rate.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture savingsplans-queued-plan-delete-lifecycle from trace set simparity-wire-aws-v1; step task#8 mismatches.
2. Independently: purchase a Compute Savings Plan (POST /CreateSavingsPlan), then POST /DescribeSavingsPlanRates with that savingsPlanId and the fixture's filters (EC2, region us-east-1, instanceType m5.large).
3. Compare searchResults positionally with the recording: from index 3 on, the emulator's productDescription/operation/rate triples do not match, and no row carries a ':box'-suffixed operation.
