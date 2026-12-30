Issue-Source: trace-sweep-divergence
Issue-Trace: pricing-get-attribute-values-max-results-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pricing-get-attribute-values-max-results-bounds pricing-get-price-list-file-url-arn-length-bound pricing-get-price-list-file-url-file-format-length-bounds pricing-get-products-filter-count-bounds pricing-get-products-filter-field-length-bounds pricing-get-products-filter-value-length-bounds pricing-list-price-lists-max-results-bounds pricing-list-price-lists-service-code-length-bounds
Issue-Shape-Id: com.amazonaws.pricing#AWSPriceListService
Issue-Key: pricing|GetAttributeValues|2xx->2xx|$.AttributeValues[*]
Issue-Key: pricing|GetPriceListFileUrl|4xx->4xx|$.Message
Issue-Key: pricing|GetPriceListFileUrl|4xx->4xx|$.__type
Issue-Key: pricing|GetProducts|4xx->4xx|$.Message
Issue-Key: pricing|ListPriceLists|2xx->2xx|$.NextToken
Issue-Key: pricing|ListPriceLists|2xx->2xx|$.PriceLists[*]
Issue-Key: pricing|ListPriceLists|4xx->2xx|$.Message
Issue-Key: pricing|ListPriceLists|4xx->2xx|$.__type
Issue-Key: pricing|ListPriceLists|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.pricing#AWSPriceListService
Issue-Trace-Services: com.amazonaws.pricing#AWSPriceListService
Issue-Commit: 11eb4330505ddafaeacd628ac7e03e71e076e4e6

# pricing: 6 net-new causes — refusal class, refusal wording and catalog breadth diverge from the recorded Price List API

> _Note: this issue was identified against the code base at commit `11eb4330505ddafaeacd628ac7e03e71e076e4e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAttributeValues

## Description
Replaying the wire corpus against the Price List API emulator (service `pricing`, sdkId Pricing, awsJson1_1) leaves 6 net-new divergence clusters beyond the one the open issue 20261228T233248Z-pricing-getproducts-serves-a-page-whose-first-offer.md already owns. They are one fault family: the service answers a bounds/refusal probe from what its SEEDED catalog happens to contain and words or classifies the refusal its own way, instead of answering as the recorded Price List API does. All 6 are on service `pricing`; ALL SIX must be closed before this issue is submitted.

Cause 1 of 6: GetAttributeValues reports only the attribute values the seeded products carry, not the vocabulary the service publishes for the attribute (fixture pricing-get-attribute-values-max-results-bounds, step task#2).
  AWS: GetAttributeValues "Returns a list of attribute values" for a (ServiceCode, AttributeName) pair, @paginated(items: AttributeValues, pageSize: MaxResults) with GetAttributeValuesMaxResults range 1..10000 (Smithy: services/service-com-amazonaws-pricing-awspricelistservice/smithy-model/com-amazonaws-pricing-awspricelistservice.json, GetAttributeValues). WHICH values the pair yields is recorded behavior only: the recording answers this request with a longer AttributeValues list whose entries are the service's published values for the attribute in published order — the recorded list carries `Host`, `NA` and `Reserved` at positions 1..3, i.e. values the emulator never reports at all. Status 200, no error code, no message.
  Emulator: 200 with a SHORTER list — the recorded position 1 (`Host`) is answered with `Shared`, and the recorded positions 2 and 3 (`NA`, `Reserved`) are absent entirely (replay verdict `mismatch`, key `service=pricing|GetAttributeValues|status=200->200|keys=$.AttributeValues[1],$.AttributeValues[2],$.AttributeValues[3]`). The values are derived on read from the products the catalog happens to hold, so an attribute value the API publishes but no seeded product carries can never be reported.
  Why: GetAttributeValues is the documented way a client discovers the legal values to build a GetProducts filter from (the model points RegionCode discovery at it). A client that enumerates the vocabulary here gets a strict subset, so it never issues the filters for the values the service actually publishes and concludes those values do not exist.
  Fix: the GetAttributeValues handler's value source — the per-attribute PUBLISHED value set of the service, rather than the distinct values present in the seeded product set (the same place the crate already keeps a published attribute-NAME list for DescribeServices).
  Traces: pricing-get-attribute-values-max-results-bounds#task#2.

Cause 2 of 6: GetPriceListFileUrl's input-constraint refusal carries a different sentence from AWS's for an out-of-bound PriceListArn (fixture pricing-get-price-list-file-url-arn-length-bound, step task#1; also task#2 and task#4 of the same fixture).
  AWS: PriceListArn is @required with @length 18..2048 and pattern ^arn:[A-Za-z0-9][-.A-Za-z0-9]{0,62}:pricing:::price-list/[A-Za-z0-9+_/.-]{1,1023}$ (Smithy: GetPriceListFileUrl input). The recorded refusal is HTTP 400 with the API's constraint envelope, and its message is the AWS validation sentence: fixed text `<N> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: <requirement>`, where N is the NUMBER of clauses AWS reports, `<value>` is the rejected value copied from the request, `<member>` is the lowerCamel wire spelling of the member (`priceListArn`) and `<requirement>` is the bound that was broken. The recorded response opens with `1 validation error detected: Value 'arn:aws:pricing:::price-list/aaaa…'` — exactly ONE clause for an ARN that is over-long, with the value quoted in full. The error code and 400 status agree with the emulator's; only the message differs.
  Emulator: answers 400 with the same error code but a different message (`$.Message: value_mismatch`, key `service=pricing|GetPriceListFileUrl|status=400->400|keys=$.Message`). Hypothesis: an over-long ARN also breaks the pattern's {1,1023} tail, so the emulator's restatement reports a second clause (and a different leading count) where AWS reports only the length one; the same three steps also cover a too-short and a non-matching ARN, so the clause set this member's refusal reports is what has to be brought onto AWS's.
  Why: the message is the only thing a client or an operator has to tell WHICH parameter it got wrong and HOW; a refusal naming extra or differently-worded clauses makes bound-checking clients and golden-output tests disagree with AWS on a plainly invalid request.
  Fix: this service's refusal restatement — services/service-com-amazonaws-pricing-awspricelistservice/src/service.rs `override_refusal` (lines ~121-166) and the shared validation-message rendering it delegates to: which violations of ONE member are reported, in what order, and with what count in the envelope.
  Traces: pricing-get-price-list-file-url-arn-length-bound#task#1 (representative), #task#2, #task#4.

Cause 3 of 6: a FileFormat the named price list is not published in is answered as not-found instead of as an eligibility refusal (fixture pricing-get-price-list-file-url-file-format-length-bounds, step task#3).
  AWS: FileFormat is @required with @length 1..255 and is documented as a format "obtained from the ListPriceLists response"; the operation models NotFoundException (400), ResourceNotFoundException (404) and AccessDeniedException. For an in-bounds format the price list is NOT published in, the recording answers HTTP 400 with `__type` `AccessDeniedException` and the message `Caller is not eligible to retrieve the provided price list` — fixed text, carrying NO request data (same family as the API's `Caller is not authorized to access requested price lists`, which this crate already states for ListPriceLists).
  Emulator: 400 with `__type` `NotFoundException` and the message `Price list file with arn <arn> and file format <format> is not found.`, which echoes the ARN and the requested format back (key `service=pricing|GetPriceListFileUrl|status=400->400|keys=$.Message,$.__type`; the handler's branch is services/service-com-amazonaws-pricing-awspricelistservice/src/ops/get_price_list_file_url.rs lines 181-191).
  Why: the error CLASS is what a client dispatches on. A caller catching AccessDeniedException to report "you are not entitled to this price list" instead sees a NotFoundException it does not handle, and the emulator additionally reflects the caller's own input back in a message AWS keeps data-free.
  Fix: the GetPriceListFileUrl handler's unresolved-(ARN, format) branch — answer the eligibility refusal (AccessDeniedException with the fixed sentence) for a format the resolved price list does not publish, keeping the message free of request data; state the sentence once in state.rs beside CURRENCY_NOT_AUTHORIZED_MESSAGE.
  Traces: pricing-get-price-list-file-url-file-format-length-bounds#task#3.

Cause 4 of 6: GetProducts' Filters constraint refusal omits the value AWS quotes (fixture pricing-get-products-filter-count-bounds, step task#3; also the field- and value-length bound fixtures).
  AWS: GetProducts' Filters is a list with @length 0..50, whose Filter carries Field and Value each @length 1..1024 (Smithy: GetProducts input, shape Filter). The recorded refusal is HTTP 400 with the same validation envelope as cause 2, and for a filter LIST that broke its length AWS QUOTES the collection's value: the recording's message opens `1 validation error detected: Value '[Filter(type=ANY_OF, field=instanceType, value=…), Filter(type=TERM_MATCH, field=location, value=…), …]' at '<member>' failed to satisfy constraint: <requirement>` — i.e. the fixed envelope plus the rejected collection rendered element by element as `Filter(type=…, field=…, value=…)`, the type/field/value of each element taken verbatim from the request.
  Emulator: 400 with the same error code but a different message (`$.Message: value_mismatch`, key `service=pricing|GetProducts|status=400->400|keys=$.Message`). The crate states this deliberately: src/service.rs lines ~135-145 says a collection that broke its @length is stated "with no value", so the clause the emulator sends has no `Value '…'` part at all, and the same cluster's field-length and value-length steps diverge on the message too.
  Why: a client (or a regression test) that reads which filter set was rejected gets a clause that names no value, so it cannot tell WHICH filters AWS refused; the one message that is supposed to be AWS's is the one the emulator abbreviates.
  Fix: the shared validation-message rendering reached from src/service.rs `override_refusal` — render a collection that broke its @length with its value, elements spelled the way this API spells a Filter, rather than suppressing it.
  Traces: pricing-get-products-filter-count-bounds#task#3 (representative), pricing-get-products-filter-field-length-bounds#task#2, pricing-get-products-filter-value-length-bounds#task#2.

Cause 5 of 6: ListPriceLists' first page is short and ends the walk where AWS serves a full page and a continuation token (fixture pricing-list-price-lists-max-results-bounds, step task#2).
  AWS: ListPriceLists is @paginated(items: PriceLists, pageSize: MaxResults) with MaxResults range 1..100 (Smithy: ListPriceLists input). HOW MANY price lists a (ServiceCode, CurrencyCode, EffectiveDate) selection has is recorded behavior only: the recording answers this request with a FULL page — 100 PriceList entries, each carrying CurrencyCode `USD` and FileFormats `[json, csv]` plus a PriceListArn and a RegionCode — and a NextToken, because price lists remain behind the page. Status 200.
  Emulator: 200 with 27 entries and NO NextToken (key `service=pricing|ListPriceLists|status=200->200|keys=$.NextToken,$.PriceLists[27]…$.PriceLists[99]`; the recorded entries 27..99 and the token are all absent). The records exist only for the Regions the seeded product catalog happens to mention, one version per Region (state.rs seeded_price_lists, lines ~1776-1800, over the REGIONS table at ~2005-2035).
  Why: a client paging this operation sees the walk TERMINATE at the first page, so it concludes the service publishes 27 price lists and never requests the rest; the absent NextToken also means the paging path of the API is never exercised at the page size the model allows.
  Fix: the ListPriceLists page source — the breadth of the seeded price-list catalog (the Regions and versions price-list records are published for) so that a full-service listing fills a 100-entry page and continues, rather than being bounded by the product catalog's Region table.
  Traces: pricing-list-price-lists-max-results-bounds#task#2.

Cause 6 of 6: ListPriceLists answers 200 with an empty page for a ServiceCode AWS does not publish, instead of refusing it (fixture pricing-list-price-lists-service-code-length-bounds, step task#1; also task#3).
  AWS: ServiceCode is @required with @length 1..32 and the operation models ResourceNotFoundException (Smithy: ListPriceLists). The recording answers an in-bounds ServiceCode the API publishes no price lists for with HTTP 400, `__type` `ResourceNotFoundException` and the message `The specified service does not exist.` — fixed text, carrying no request data.
  Emulator: HTTP 200 with a PriceLists page and no error at all (`status: expected 400, got 200`; `$.__type` and `$.Message` both absent; key `service=pricing|ListPriceLists|status=400->200|keys=$.Message,$.__type,status`). src/ops/list_price_lists.rs lines 204-220 states this as a deliberate choice — ServiceCode is treated as a pure SELECTOR, so an unknown one "selects no record" and is a successful empty page — which is precisely what the recording contradicts.
  Why: this is the only cause here that turns an ERROR into a SUCCESS: a client that misspells a service code is told the service exists and simply has no price lists, so it reports "no pricing published" instead of surfacing the bad identifier, and error-path tests for ResourceNotFoundException never fire.
  Fix: the ListPriceLists handler's ServiceCode handling — resolve the service code against the services the catalog publishes and refuse an unknown one with ResourceNotFoundException and that fixed sentence, before the selection and pagination run.
  Traces: pricing-list-price-lists-service-code-length-bounds#task#1 (representative), #task#3.

Already-filed failures are excluded: the two GetProducts page-content clusters are reported with owned_by 20261228T233248Z-pricing-getproducts-serves-a-page-whose-first-offer.md and are NOT re-filed here. No cluster in this bundle was reported with a stub_path or an owned_by. The other open issues matching the word "pricing" belong to bcm-pricing-calculator, pricing-plan-manager and billingconductor — different services — so none of them covers these.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (`/__admin/health` answered 200 and the data listener accepts), 22 fixtures replayed, 84 steps, 66 passed, 17 mismatched, 1 blocked, score 78.6%, 9 divergence clusters. Every cluster below is service=pricing, verdict=mismatch.

Cause 1 — GetAttributeValues, expected_status 200, actual_status 200, key `service=pricing|GetAttributeValues|status=200->200|keys=$.AttributeValues[1],$.AttributeValues[2],$.AttributeValues[3]`.
  detail: `$.AttributeValues[1]: missing (expected {'Value': 'Host'}, got {'Value': 'Shared'})` / `$.AttributeValues[2]: missing (expected {'Value': 'NA'}, got None)` / `$.AttributeValues[3]: missing (expected {'Value': 'Reserved'}, got None)`.
  Affected (1): pricing-get-attribute-values-max-results-bounds#task#2.

Cause 2 — GetPriceListFileUrl, expected_status 400, actual_status 400, key `service=pricing|GetPriceListFileUrl|status=400->400|keys=$.Message`.
  detail: `$.Message: value_mismatch (expected "1 validation error detected: Value 'arn:aws:pricing:::price-list/aaaaaaaa…(over-long tail)…' …")`. `__type` and status agree; only Message differs. The fixed text of the expected message is the `<N> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: <requirement>` envelope; the variable parts are the count, the rejected ARN from the request, the lowerCamel member name and the broken bound. The one recorded ARN of 'a's is a filler value for the template, not a requirement.
  Affected (3): pricing-get-price-list-file-url-arn-length-bound#task#1, #task#2, #task#4.

Cause 3 — GetPriceListFileUrl, expected_status 400, actual_status 400, key `service=pricing|GetPriceListFileUrl|status=400->400|keys=$.Message,$.__type`.
  detail: `$.__type: value_mismatch (expected 'AccessDeniedException', got 'NotFoundException')` and `$.Message: value_mismatch (expected 'Caller is not eligible to retrieve the provided price list', got 'Price list file with arn arn:aws:pricing:::price-list/aws/AmazonEC2/USD/20240523210716/af-south-1 and file format ffffff…(255 chars) is not found.')`. The expected message is entirely fixed text; the actual one interpolates the request's ARN and format.
  Affected (1): pricing-get-price-list-file-url-file-format-length-bounds#task#3.

Cause 4 — GetProducts, expected_status 400, actual_status 400, key `service=pricing|GetProducts|status=400->400|keys=$.Message`.
  detail: `$.Message: value_mismatch (expected "1 validation error detected: Value '[Filter(type=ANY_OF, field=instanceType, value=t3.nano,t3.micro,…), Filter(type=TERM_MATCH, field=location, value=US East (N. Virginia)), Filter(type=TERM_MATCH, field=operatingSystem, value=Linux), …, Filter(type=NONE_OF, field=instanceType, value=t3.micro), …]' …")`. The element rendering `Filter(type=…, field=…, value=…)` and the envelope are the fixed template; the individual filters shown are this request's.
  Affected (3): pricing-get-products-filter-count-bounds#task#3, pricing-get-products-filter-field-length-bounds#task#2, pricing-get-products-filter-value-length-bounds#task#2.

Cause 5 — ListPriceLists, expected_status 200, actual_status 200, key `service=pricing|ListPriceLists|status=200->200|keys=$.NextToken,$.PriceLists[27],…,$.PriceLists[99]`.
  detail: `$.NextToken: missing (expected '<shaped-not-asserted>', got None)` plus `$.PriceLists[27]` … `$.PriceLists[99]`: `missing (expected {'CurrencyCode': 'USD', 'FileFormats': ['json', 'csv'], 'PriceListArn': '<shaped-not-asserted>', 'RegionCode': '<shaped-not-asserted>'}, got None)`. Entries 0..26 matched; the recorded page holds 100 entries and a continuation token.
  Affected (1): pricing-list-price-lists-max-results-bounds#task#2.

Cause 6 — ListPriceLists, expected_status 400, actual_status 200, key `service=pricing|ListPriceLists|status=400->200|keys=$.Message,$.__type,status`.
  detail: `status: expected 400, got 200` / `$.__type: missing (expected 'ResourceNotFoundException', got None)` / `$.Message: missing (expected 'The specified service does not exist.', got None)`.
  Affected (2): pricing-list-price-lists-service-code-length-bounds#task#1, #task#3.

Corroborating checkout reading (component pointers, not requirements): src/ops/get_attribute_values.rs lines 170-180 (values derived from the seeded products); src/service.rs lines 121-166 (the refusal restatement and the stated "collection stated with no value" rule); src/ops/get_price_list_file_url.rs lines 164-191 (the not-found branch and its interpolated message); src/ops/list_price_lists.rs lines 204-239 (ServiceCode treated as a selector, never resolved); src/state.rs lines 1776-1800 and 2005-2035 (price-list records seeded per Region of the product catalog, one version in effect).

## Steps to Reproduce
1. git_clone the project and boot the emulator built from the checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus). Summary: 84 steps, 66 passed, 17 mismatched, score 78.6%, bootstrap_signal=false.
3. Cause 1: fixture pricing-get-attribute-values-max-results-bounds, step task#2 — a GetAttributeValues over an AmazonEC2 attribute at a MaxResults bound. The response's AttributeValues is shorter than the recorded one and never reports the recorded values Host / NA / Reserved.
4. Cause 2: fixture pricing-get-price-list-file-url-arn-length-bound, steps task#1, task#2, task#4 — GetPriceListFileUrl with a PriceListArn outside the modelled 18..2048 bound. Status 400 and the error code agree; Message does not.
5. Cause 3: fixture pricing-get-price-list-file-url-file-format-length-bounds, step task#3 — GetPriceListFileUrl with an in-bounds FileFormat the price list is not published in. Recorded: 400 AccessDeniedException "Caller is not eligible to retrieve the provided price list". Emulator: 400 NotFoundException naming the ARN and the format.
6. Cause 4: fixture pricing-get-products-filter-count-bounds, step task#3 (and pricing-get-products-filter-field-length-bounds#task#2, pricing-get-products-filter-value-length-bounds#task#2) — GetProducts with a Filters list past its @length bound. Status 400 agrees; the Message omits the `Value '[Filter(...)…]'` clause the recording carries.
7. Cause 5: fixture pricing-list-price-lists-max-results-bounds, step task#2 — ListPriceLists at the 100 page-size bound. Recorded: 100 PriceLists plus a NextToken. Emulator: 27 PriceLists, no NextToken.
8. Cause 6: fixture pricing-list-price-lists-service-code-length-bounds, steps task#1 and task#3 — ListPriceLists with an in-bounds ServiceCode the API publishes nothing for. Recorded: 400 ResourceNotFoundException "The specified service does not exist.". Emulator: 200 with a page and no error.
