Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53domains.list-operations-marker-not-issued-by-a-response-rejected route53domains.list-prices-marker-pages-cover-every-tld-once
Issue-Shape-Id: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Key: route53domains.list-operations-marker-not-issued-by-a-response-rejected|run#9|AssertionError|assert got == ("InvalidInput", _INVALID_MARKER), f"a made-up Marker was answered {got!r}"
Issue-Key: route53domains.list-prices-marker-pages-cover-every-tld-once|run#4|AssertionError|assert len(small) > 1, (
Issue-Finder-Service: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Trace-Services: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# route53domains pagination: ListOperations rejects an unissued Marker with constraint-violation wording, and the ListPrices TLD catalogue is too small to ever page

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListOperations

## Description
Two net-new root causes in the route53domains paging surface. Both were found by replaying the behavioral suite against the emulator; each is numbered below with its own failing check ids. A fixer must close BOTH before submitting.

Neither cause is covered by the one open route53domains issue (20261229T130146Z-route53domains-extraparamname-enum-validation-message-omits-three-au.md, about ExtraParamName enum wording), and neither is a refusal of an operation a fixed issue claimed to fix: the two fixed ListPrices issues (…-route53domains-listprices-stub.md, …-listprices-returns-wrong-restorationprice-and-emits-unmodeled.md) concern implementing the op and its price fields, and ListPrices here answers 200 — Cause 2 is about how many TLDs it answers with, not a refusal.

=== Cause 1 of 2: ListOperations refuses a Marker no response issued with constraint-violation wording instead of the Invalid Marker refusal ===
Failing check: route53domains.list-operations-marker-not-issued-by-a-response-rejected

AWS:      Smithy: ListOperations input member Marker targets PageMarker (@length min 0, max 4096); the only modeled error is InvalidInput (client, httpError 400). The model states no message text, so the message is recorded behavior only: a Marker that no ListOperations response issued — a made-up token, an empty string, or a token another operation (ListPrices) issued — is refused 400 InvalidInput with the message "Invalid request. Problems: Invalid Marker." That whole string is FIXED text: AWS's Invalid Marker refusal has no variable parts and in particular does NOT echo the submitted marker value, the member name, or any constraint prose.
Emulator: the request is refused with the right code (InvalidInput) but the wrong message. The replay recorded, for a made-up marker, "Value 'sim2real-behav-r53d-marker-455e88001c9f' at 'marker' failed to satisfy constraint: Member must be the NextPageMarker of a previous ListOperations response" — i.e. the generic input-constraint template, interpolating the submitted marker value and the lower-cased member name, rather than AWS's fixed Invalid Marker text. (Note the marker literal in the recorded message is a per-run generated name, not part of any requirement.)
Why:      a client that matches on the refusal message — logging, retry classification, or a test asserting the documented Invalid Marker text — does not recognise the emulator's refusal, and a client is told the value and the member are at fault when AWS's contract is simply that the token was not one it issued. The marker value is also leaked back into the message where AWS emits none.
Fix:      the ListOperations handler's Marker validation/refusal path in the route53domains crate: the unissued/empty/foreign-token case must raise the service's Invalid Marker InvalidInput message rather than falling through to the shared input-constraint message builder.
Traces:   route53domains.list-operations-marker-not-issued-by-a-response-rejected (made-up Marker; the same check also exercises Marker="" and a Marker issued by ListPrices, which must get the identical refusal).

=== Cause 2 of 2: the ListPrices TLD catalogue holds too few TLDs for a Marker ever to be issued at MaxItems=100 ===
Failing check: route53domains.list-prices-marker-pages-cover-every-tld-once

AWS:      Smithy: ListPrices input Marker targets PageMarker, MaxItems targets ListPricesPageMaxItems (@range max 1000); output carries Prices plus NextPageMarker, and the operation is @paginated (inputToken Marker, outputToken NextPageMarker, items Prices, pageSize MaxItems). Recorded behavior: ListPrices with no Tld filter enumerates every TLD Route 53 Domains sells — a catalogue of several hundred entries — so a walk at MaxItems=100 returns several pages, every page before the last carries a NextPageMarker, and the full walk yields each TLD exactly once.
Emulator: the whole catalogue is 26 TLDs. A walk at MaxItems=100 therefore completes in a single page with no NextPageMarker at all, and the paging contract is never exercised; the replay asserted "26 TLDs fit on one page of 100; the walk exercised no Marker".
Why:      a client that pages ListPrices gets a catalogue two orders of magnitude smaller than AWS's, so any TLD outside the 26 appears unsold (ListPrices(Tld=…) and quoting for it diverge from AWS), and paging code is never driven against the emulator — a client whose Marker handling is broken passes here and fails against AWS.
Fix:      the route53domains price catalogue in the crate's state/seed data (the TLD price table ListPrices reads), not the paging code itself: it must be seeded with the full set of supported TLDs so a MaxItems=100 walk spans multiple pages, with ListPrices(Tld=<t>) returning the same entry as the paged one for every seeded TLD.
Traces:   route53domains.list-prices-marker-pages-cover-every-tld-once.

Not filed here: route53domains.domain-prices-for-unpriceable-names-rejected and its sibling, which the suite marks ALREADY FILED against the unimplemented GetDomainPrices scaffold stub.

## Evidence
Cause 1 — ListOperations(Marker=<token no ListOperations response issued>, MaxItems=10)
  Expected (AWS): HTTP 400, Error.Code "InvalidInput", Error.Message "Invalid request. Problems: Invalid Marker." (entire message is fixed text; no request values interpolated). Same for Marker="" and for a Marker issued by ListPrices.
  Actual (emulator): Error.Code "InvalidInput", Error.Message "Value '<submitted-marker>' at 'marker' failed to satisfy constraint: Member must be the NextPageMarker of a previous ListOperations response" — recorded verbatim as: ('InvalidInput', "Value 'sim2real-behav-r53d-marker-455e88001c9f' at 'marker' failed to satisfy constraint: Member must be the NextPageMarker of a previous ListOperations response"). Fixed text diverges; the marker value and member name are interpolated where AWS interpolates nothing.

Cause 2 — walking ListPrices from no Marker at MaxItems=100
  Expected (AWS): more than one page; every page before the last returns a non-empty NextPageMarker; the union is every supported TLD exactly once and includes com/net/org; the same TLD set and prices at MaxItems=1000.
  Actual (emulator): one page of 26 entries, no NextPageMarker. Replay assertion: "26 TLDs fit on one page of 100; the walk exercised no Marker".

## Steps to Reproduce
Against the emulator, region us-east-1 (Route 53 Domains is served only from us-east-1):

Cause 1:
1. r53d.list_operations(MaxItems=10)  -> succeeds, returns Operations (each with OperationId and Status).
2. r53d.list_operations(Marker="<any token no ListOperations response issued>", MaxItems=10)
   -> observe InvalidInput with the constraint-violation message instead of "Invalid request. Problems: Invalid Marker."
3. Repeat with Marker="" and with the NextPageMarker returned by r53d.list_prices(MaxItems=5) -> same wrong message.

Cause 2:
1. resp = r53d.list_prices(MaxItems=100); follow resp["NextPageMarker"] in a loop.
2. Observe the walk ends after ONE page of 26 entries with no NextPageMarker, so no Marker is ever exercised; AWS returns several pages of up to 100 for the full TLD catalogue.
3. Cross-check: for a TLD not among the 26, r53d.list_prices(Tld=<that tld>) does not return the entry AWS would.
