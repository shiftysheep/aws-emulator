Issue-Source: trace-sweep-divergence
Issue-Trace: marketplace-discovery-search-listings-and-drill-into-listing
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplace-discovery-search-listings-and-drill-into-listing
Issue-Shape-Id: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Key: marketplace-discovery|ListFulfillmentOptions|2xx->2xx|$.fulfillmentOptions[*]
Issue-Finder-Service: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Trace-Services: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Commit: 8e91add3e4e0199cb71321652d800a8e949438dc

# ListFulfillmentOptions answers a seeded stand-in SaaS option instead of the addressed product's fulfillment record

> _Note: this issue was identified against the code base at commit `8e91add3e4e0199cb71321652d800a8e949438dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFulfillmentOptions

## Description
Cause 1 of 1: ListFulfillmentOptions returns a SaaS fulfillment option whose identity and stored facts come from the emulator's own seeded stand-in row for the product rather than from the catalog record the request addressed, so the option a buyer would register through is a different record from the one the catalog publishes for that product everywhere else.

AWS: ListFulfillmentOptions (Smithy: ListFulfillmentOptions, POST /2026-02-05/listFulfillmentOptions, input productId required @pattern ^[\w\-]+$, output fulfillmentOptions required FulfillmentOptionsList, HTTP 200) returns the fulfillment options OF THE PRODUCT NAMED BY productId. Each SaasFulfillmentOption carries facts of that stored record: fulfillmentOptionId is "The unique identifier of the fulfillment option", fulfillmentUrl is "The URL of the seller's software registration landing page", and availableFromTime is "The date and time when the SaaS product became available for fulfillment" (Smithy: shape SaasFulfillmentOption, members fulfillmentOptionId / fulfillmentUrl / availableFromTime). availableFromTime in particular is a fact ABOUT THE RECORD — when that SaaS product became fulfillable — not a fact about the catalog's own layout or about when the record is read. In the recording the same fixture's GetListing/GetProduct steps address product p-0122-borealis-data-prep, and the fulfillment option the catalog publishes for it is one SAAS option (quickLaunch DISABLED, deploymentTemplates empty) whose fulfillmentOptionId, registration landing page and availableFromTime all belong to that stored record.

Emulator: for the same productId the emulator answers 200 with one SAAS option whose fulfillmentOptionType, fulfillmentOptionDisplayName, quickLaunch and deploymentTemplates match, but whose record-identifying members are all synthesized from the emulator's seeded stand-in row instead of the addressed product's record: the replay reports $.fulfillmentOptions[0] as not matching the recorded element, with a fulfillmentOptionId issued by the emulator's own id scheme (hex-form, e.g. fo-788610a38e1c5, against the recorded fo-cugxhhnyag2n4), a fulfillmentUrl whose PATH is an emulator-minted /_aws/marketplace-discovery-saas-fulfillment/<optionId>/<authenticator>/register route rather than the seller registration page the record names, and an availableFromTime derived from a catalog-layout constant rather than from the product (services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/src/state.rs FULFILLMENT_EPOCH = 1_699_315_200 plus one day per catalog block via available_for_fulfillment_since(sequence), which for this product's block yields 2024-03-08 where the recorded record states 2024-06-27). The loopback host:port inside that URL is this environment's own announced authority and is NOT part of this finding — announced_page_base/announced_address is behaving as designed; the finding is the record the option is built FROM.

Why: a client that lists a product's fulfillment options gets an option that does not correspond to any record the catalog publishes for that product. Its fulfillmentOptionId cannot be correlated with the ids the same product's other reads and the buyer's agreements carry, so an option looked up or stored by id resolves to nothing; its fulfillmentUrl sends the buyer to a route the emulator mints per option rather than the seller registration landing page the record names; and "available since" display, sorting and availability filtering report the catalog's block layout instead of the product's real availability date, so two products that became fulfillable on the same day appear a day apart and a product's date changes when its position in the catalog does.

Fix: the ListFulfillmentOptions handler and the fulfillment-option state it reads — services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/src/ops/list_fulfillment_options.rs (Product::fulfillment_options / FulfillmentOptionRecord::announced) and the seeding of those records in src/state.rs. The option returned for a productId must be the stored record of THAT product: its own fulfillmentOptionId, the registration landing page its record names, and an availableFromTime stored on the record, not one computed from the catalog block index. This is the same seeded-stand-in substitution already open for other reads of this service (20261221T232102Z-marketplace-discovery-searchlistings-page-one-and-getlisting-answer-emulator-seeded.md and 20261225T041804Z-marketplace-discovery-getlisting-getproduct-and-searchlistings-omit-manufacturer-support-resources.md); neither of those issues carries a ListFulfillmentOptions step, so this operation's divergence is not covered by them.

Traces: marketplace-discovery-search-listings-and-drill-into-listing#task#4 (ListFulfillmentOptions for the product the fixture's earlier steps addressed).

## Evidence
Fixture marketplace-discovery-search-listings-and-drill-into-listing, step task#4, operation ListFulfillmentOptions. Expected status 200, actual status 200 — the divergence is in the body.

Diverging key: $.fulfillmentOptions[0].

Expected (recorded): {'saasFulfillmentOption': {'availableFromTime': 1719446400.0, 'deploymentTemplates': [], 'fulfillmentOptionDisplayName': 'SaaS', 'fulfillmentOptionId': 'fo-cugxhhnyag2n4', 'fulfillmentOptionType': 'SAAS', 'fulfillmentUrl': 'https://example.com/media/19', 'quickLaunch': 'DISABLED'}}

Actual (emulator): {'saasFulfillmentOption': {'fulfillmentOptionId': 'fo-788610a38e1c5', 'fulfillmentOptionType': 'SAAS', 'fulfillmentOptionDisplayName': 'SaaS', 'fulfillmentUrl': 'https://127.0.0.1:33311/_aws/marketplace-discovery-saas-fulfillment/fo-788610a38e1c5/a8ff94a8f999553d04311b185006bccad79a0f1d93137dce8bdaa0e32966d031666f2d37383836313061333865316335/register', 'availableFromTime': 1709856000, 'quickLaunch': 'DISABLED', 'deploymentTemplates': []}}

What agrees: fulfillmentOptionType SAAS, fulfillmentOptionDisplayName 'SaaS', quickLaunch 'DISABLED', deploymentTemplates [], and the option count (one).

What diverges, and why each is a record fact rather than a per-run value:
- fulfillmentOptionId: the record's identifier. The emulator mints it from its own id scheme rather than carrying the addressed product's stored option id, so it correlates with nothing else in the catalog.
- fulfillmentUrl: its PATH. The recording names the seller's registration landing page held on the record; the emulator substitutes an emulator-minted /_aws/marketplace-discovery-saas-fulfillment/<optionId>/<authenticator>/register path. (The scheme+authority in that URL is this environment's announced address and is explicitly not claimed as divergent.)
- availableFromTime: 1709856000 (2024-03-08) against the recorded 2024-06-27. The emulator computes it as FULFILLMENT_EPOCH (1_699_315_200) + one day per catalog block (available_for_fulfillment_since in src/state.rs), i.e. from the record's POSITION in the seeded catalog, not from the product. The specific recorded instant is the recording's value; the requirement is that the instant be a stored fact of the addressed product's option.

Replay summary for this run: emulator_up true, score_pct 59.4, steps_total 32, steps_passed 19, steps_mismatched 10. This cluster reports affected_count 1 and carries no stub_path and no owned_by, so it is filed here.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), trace set simparity-wire-aws-v1.
2. Replay fixture marketplace-discovery-search-listings-and-drill-into-listing up to step task#4: the fixture searches listings, drills into the listing and the product (p-0122-borealis-data-prep in the recording), then calls ListFulfillmentOptions with that productId.
3. POST /2026-02-05/listFulfillmentOptions with {"productId": "<the product the earlier steps addressed>"}.
4. Compare $.fulfillmentOptions[0].saasFulfillmentOption against the recorded response: the emulator answers 200 with one SAAS option whose fulfillmentOptionId, fulfillmentUrl path and availableFromTime come from its own seeded stand-in row (availableFromTime = FULFILLMENT_EPOCH + one day per catalog block) rather than from the addressed product's stored fulfillment record, while type, display name, quickLaunch and deploymentTemplates agree.
5. Re-run the same fixture step after the fix to confirm $.fulfillmentOptions[0] matches.
