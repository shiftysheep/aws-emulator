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
Issue-Commit: 3eda1037e68e8b2b7881fe239a315f68e67dfb03

# ListFulfillmentOptions synthesizes the SaaS option and points fulfillmentUrl at the emulator's own loopback address

> _Note: this issue was identified against the code base at commit `3eda1037e68e8b2b7881fe239a315f68e67dfb03`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFulfillmentOptions

## Description
This issue carries 1 cause, in marketplace-discovery, on the last hop of the discovery drill-down flow (SearchListings -> GetListing -> GetProduct -> ListFulfillmentOptions).

Cause 1 of 1: ListFulfillmentOptions answers 200 for the addressed productId but returns a fulfillment option the emulator assembles for itself instead of restating the product's stored fulfillment record, and the option's fulfillmentUrl is an emulator-internal URL on the loopback address rather than the seller's software registration landing page.

AWS: Smithy ListFulfillmentOptions (POST /2026-02-05/listFulfillmentOptions; input productId ProductId @required @length(1..255) @pattern ^[\w\-]+$, locale Locale @length(1..256), maxResults Integer @default 25 @range(1..50), nextToken NextToken @length(0..8192) @pattern ^[a-zA-Z0-9+/=]+$; @paginated inputToken/outputToken=nextToken, items=fulfillmentOptions, pageSize=maxResults; @readonly; errors ResourceNotFoundException 404 / AccessDeniedException 403 / ValidationException 400 / ThrottlingException 429 / InternalServerException 500) returns 200 with fulfillmentOptions FulfillmentOptionsList @required. FulfillmentOption is a union whose each element carries exactly one option type; saasFulfillmentOption targets SaasFulfillmentOption{fulfillmentOptionId String @required, fulfillmentOptionType FulfillmentOptionType @required (SAAS among the 16 values), fulfillmentOptionDisplayName String @required, quickLaunch SaasQuickLaunchStatus @required, deploymentTemplates SaasDeploymentTemplateList @required @default [] @length(0..50), fulfillmentUrl String OPTIONAL documented as 'The URL of the seller's software registration landing page', launchUrl URL @length(1..2048) @pattern ^https?://.*$, usageInstructions String, availableFromTime Timestamp documented as 'The date and time when the SaaS product became available for fulfillment'}. The model fixes the shapes and the enum domains but not the CONTENT, so for content this is recorded behavior only: the response restates the fulfillment option(s) stored against the product the request names - that option's own identifier, its own availability timestamp, and a fulfillmentUrl that is the SELLER's registration page for that product (in the recording an https URL on the seller's own documentation host).

Emulator: 200 with one saasFulfillmentOption whose required members are all present and correctly typed (fulfillmentOptionType 'SAAS', fulfillmentOptionDisplayName 'SaaS', quickLaunch 'DISABLED', deploymentTemplates []), but whose identifying and linking content is manufactured at response time rather than read from the product's stored record: fulfillmentOptionId is a locally generated token that is not the stored option's id; availableFromTime is the emulator's own seeded availability date, not the stored record's; and fulfillmentUrl is built as 'https://<emulator loopback host>:<emulator data port>/_aws/marketplace-discovery-saas-fulfillment/<generated fulfillmentOptionId>/<generated hex token>/register' - an internal emulator route on an address the emulator announces but is not reached on, with the generated id echoed back into the path. No seller registration URL from the catalog appears anywhere in the response.

Why: fulfillmentUrl is the link a buyer follows to register the SaaS subscription after choosing a fulfillment option, so a client that renders or follows it is sent to a loopback host/port that resolves to nothing outside the emulator process - the drill-down flow dead-ends at its final step while the response says 200. Because fulfillmentOptionId is synthesized rather than taken from state, it does not correspond to the option the product's stored record holds, so a client that records the option id and reconciles it against the catalog (or re-reads it on a later call) finds no such option; and availableFromTime reports an availability date the addressed product does not have, which a client that gates 'available from' logic on the timestamp acts on.

Fix: the marketplace-discovery crate's ListFulfillmentOptions handler and the product/fulfillment state it reads through - the option must be projected from the fulfillment record stored against the requested productId (its stored id, its stored availableFromTime, and its stored seller registration fulfillmentUrl), not synthesized from the emulator's seeded row and its own listener address. This is the same substitution family as the open discovery-read issues 20261225T200331Z-marketplace-discovery-getlisting-getproduct-and-searchlistings-serve-seeded-substitute-rows.md and 20261221T232102Z-marketplace-discovery-searchlistings-page-one-and-getlisting-answer-emulator-seeded.md, but neither of those carries this cluster's replay key (the replay reports this cluster with owned_by EMPTY and stub_path EMPTY while attributing six other clusters to existing issues), and every earlier ListFulfillmentOptions issue is in the resolved folder. Treat THIS issue as the one carrying the replay key for marketplace-discovery-search-listings-and-drill-into-listing#task#4.

NOT claimed as requirements: the recorded literal values - the recorded fulfillmentOptionId text, the recorded fulfillmentUrl's literal host/path, and the recorded availableFromTime epoch - are one recording's content, not the requirement. The requirement claimed is that each of those three members is projected from the addressed product's stored fulfillment record, and that fulfillmentUrl is a seller registration URL rather than an emulator-internal route announced on the loopback address.

Traces: marketplace-discovery-search-listings-and-drill-into-listing#task#4 (ListFulfillmentOptions, expected 200 / got 200, diverging key $.fulfillmentOptions[0]).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health 200, data listener accepts), score_pct 59.4, 32 steps total, 19 passed, 10 mismatched, 0 errored, 3 blocked, 7 divergence clusters, 0 not_implemented. Six clusters are reported owned_by an existing open issue; this one is reported with owned_by EMPTY and stub_path EMPTY.

Fixture marketplace-discovery-search-listings-and-drill-into-listing, step task#4, operation ListFulfillmentOptions, divergence_key 'service=marketplace-discovery|ListFulfillmentOptions|status=200->200|keys=$.fulfillmentOptions[0]', verdict mismatch, expected_status 200, actual_status 200, affected_count 1.

$.fulfillmentOptions[0]: missing (the whole union element diverges).
Expected: {'saasFulfillmentOption': {'fulfillmentOptionId': 'fo-cugxhhnyag2n4', 'fulfillmentOptionType': 'SAAS', 'fulfillmentOptionDisplayName': 'SaaS', 'fulfillmentUrl': 'https://example.com/media/19', 'availableFromTime': 1719446400.0, 'quickLaunch': 'DISABLED', 'deploymentTemplates': []}}
Actual: {'saasFulfillmentOption': {'fulfillmentOptionId': 'fo-788610a38e1c5', 'fulfillmentOptionType': 'SAAS', 'fulfillmentOptionDisplayName': 'SaaS', 'fulfillmentUrl': 'https://127.0.0.1:39133/_aws/marketplace-discovery-saas-fulfillment/fo-788610a38e1c5/7a3fcd93b2f5e2735690d9b6f4d25ea0aa4d49f6921de47e328347175a07b5d5666f2d37383836313061333865316335/register', 'availableFromTime': 1711670400, 'quickLaunch': 'DISABLED', 'deploymentTemplates': []}}

Member-by-member: fulfillmentOptionType, fulfillmentOptionDisplayName, quickLaunch and deploymentTemplates agree. The three diverging members are fulfillmentOptionId (a locally generated token, echoed into the URL path), availableFromTime (the emulator's seeded availability date rather than the stored record's) and fulfillmentUrl (an emulator-internal '/_aws/marketplace-discovery-saas-fulfillment/<id>/<hex>/register' route on the emulator's loopback host and data port, in place of the seller's software registration landing page). The literal recorded id/URL/epoch are not claimed as requirements - see the closing paragraph of the description.

Model reference for every AWS claim: smithy_query query=operation operation=ListFulfillmentOptions and query=shape shape=FulfillmentOptionsList,FulfillmentOption,SaasFulfillmentOption,FulfillmentOptionType on services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/smithy-model/com-amazonaws-marketplacediscovery-awsmarketplacediscovery.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Run fixture marketplace-discovery-search-listings-and-drill-into-listing. Steps task#1..task#3 search the catalog and drill into the listing and product; step task#4 POSTs /2026-02-05/listFulfillmentOptions with the productId resolved from that listing.
4. Observe 200 with exactly one fulfillmentOptions element of union arm saasFulfillmentOption. Its fulfillmentOptionType/fulfillmentOptionDisplayName/quickLaunch/deploymentTemplates match the recording.
5. Observe that fulfillmentUrl is not the seller's software registration landing page but an emulator-internal route of the form https://<loopback host>:<emulator data port>/_aws/marketplace-discovery-saas-fulfillment/<fulfillmentOptionId>/<hex token>/register - an address the emulator announces but is not reached on. Try to fetch it from the client's perspective: it does not resolve outside the emulator process.
6. Observe that fulfillmentOptionId is a generated token rather than the id of the fulfillment option stored against that productId (it is the same token that is interpolated into the URL path), and that availableFromTime is the emulator's seeded availability date rather than the stored record's.
7. Confirm the fix by re-replaying marketplace-discovery-search-listings-and-drill-into-listing#task#4: fulfillmentOptions[0] must be projected from the stored fulfillment record of the requested product, with a seller registration fulfillmentUrl.
