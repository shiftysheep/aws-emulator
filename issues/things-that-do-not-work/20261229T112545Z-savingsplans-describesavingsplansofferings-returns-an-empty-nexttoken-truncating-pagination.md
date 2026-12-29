Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-offerings-currency-enum-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-offerings-currency-enum-validation savingsplans-offerings-payment-option-enum-validation
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|DescribeSavingsPlansOfferings|2xx->2xx|$.nextToken
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: f60e2fcc266a10a5e790298b7bc604ba2cf53acd

# savingsplans DescribeSavingsPlansOfferings returns an empty nextToken, truncating pagination

> _Note: this issue was identified against the code base at commit `f60e2fcc266a10a5e790298b7bc604ba2cf53acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlansOfferings

## Description
Cause 1 of 1: DescribeSavingsPlansOfferings does not mint a pagination token when the result set is truncated.
AWS: Smithy: DescribeSavingsPlansOfferings output member `nextToken` targets PaginationToken, @length min 0 max 1024, @pattern ^[A-Za-z0-9/=\\+]+$; input `maxResults` targets PageSize (range 0..1000). When a page does not exhaust the offerings matching the request, AWS returns an opaque, non-empty `nextToken` in the 200 response that the caller passes back as input to fetch the next page; the recorded response carries such a token (its literal value is per-run and is not a requirement - only that a token is present and matches the modelled pattern, which an empty string cannot, since the pattern requires one or more characters).
Emulator: the 200 response carries `nextToken` as the empty string.
Why: an empty (falsy) nextToken is how every AWS SDK paginator signals "last page", so a client that pages DescribeSavingsPlansOfferings stops after the first page and silently sees only part of the offerings, with no error to indicate truncation. An empty string also violates the member's own @pattern, so a strict client deserializer can reject the response outright.
Fix: the DescribeSavingsPlansOfferings handler's pagination in the savingsplans crate - when results remain beyond the returned page it must emit a non-empty, PaginationToken-shaped cursor (and omit/empty it only on the final page); the same cursor must be accepted back on input.
Traces: savingsplans-offerings-currency-enum-validation#task#3 (representative), savingsplans-offerings-payment-option-enum-validation#task#3.

## Evidence
Fixture savingsplans-offerings-currency-enum-validation, step task#3, operation DescribeSavingsPlansOfferings, status 200 -> 200:
  divergence detail: "$.nextToken: value_mismatch (expected '<shaped-not-asserted>', got '')"
  i.e. the recording has a shaped (non-empty, opaque) pagination token where the emulator returns an empty string. The token's literal characters are per-run and are deliberately not asserted; its presence and shape are.
Cluster also covers savingsplans-offerings-payment-option-enum-validation#task#3 (affected_count 2).
Model (services/service-com-amazonaws-savingsplans-awssavingsplan/smithy-model/com-amazonaws-savingsplans-awssavingsplan.json): DescribeSavingsPlansOfferingsResponse.nextToken -> PaginationToken, @length 0..1024, @pattern ^[A-Za-z0-9/=\\+]+$ - a one-or-more-character pattern that the empty string does not satisfy.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the savingsplans wire fixtures (replay_wire_corpus).
2. POST /DescribeSavingsPlansOfferings with a filter/maxResults combination that matches more offerings than one page can return (fixture savingsplans-offerings-currency-enum-validation, step task#3; also savingsplans-offerings-payment-option-enum-validation, step task#3).
3. Inspect $.nextToken in the 200 response: the emulator returns "" where AWS returns a non-empty PaginationToken.
4. Feed the returned value back as the request's nextToken: there is no cursor to continue with, so the remaining offerings are unreachable.
