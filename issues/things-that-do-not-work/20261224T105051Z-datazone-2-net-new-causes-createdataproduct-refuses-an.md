Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.create-data-product-naming-absent-asset-rejected datazone.published-data-product-found-by-search-listings-with-its-asset
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.create-data-product-naming-absent-asset-rejected|run#10|AssertionError|assert got == (
Issue-Key: datazone|CreateListingChangeSet|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: e33b895f641351e826c4ef150532929b436d4029

# datazone: 2 net-new causes — CreateDataProduct refuses an absent asset item with ResourceNotFoundException instead of AWS's ValidationException, and CreateListingChangeSet cannot publish a DATA_PRODUCT at all

> _Note: this issue was identified against the code base at commit `e33b895f641351e826c4ef150532929b436d4029`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataProduct

## Description
Two net-new root causes in the DataZone data-product surface, both grounded in failing behavioral checks of the `datazone` suite. Neither is marked ALREADY FILED nor OWNED by an open issue; the closest open issues (20261215T073144Z-datazone-mutation-refusals-missing-and-error-responses-carry.md, 20261216T214714Z-datazone-4-net-new-causes-startmetadatagenerationrun-refuses-with.md, 20261223T171614Z-datazone-3-net-new-causes-a-denied-createdatasource.md) do not name CreateDataProduct item validation or CreateListingChangeSet entityType=DATA_PRODUCT. A fixer must close BOTH causes before submitting.

=== Cause 1 of 2: CreateDataProduct classifies an item naming a non-existent asset as a not-found instead of a validation failure ===
AWS: CreateDataProduct takes `items` (DataProductItems, @length min 1), each item carrying `itemType: ASSET` and an `identifier`. When an item names an asset the domain never had (or pins an asset revision that does not exist), AWS does not report a missing resource — it refuses the REQUEST as invalid: HTTP 400 `ValidationException` with the message `One or more assets with versions provided in the input are invalid.` (fixed text, no variable parts: the message deliberately names neither the asset id nor the revision, because the identifier set is reported as a whole). Smithy: CreateDataProduct.items -> DataProductItems @length min 1; modeled errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404) — the model carries both, so the choice between them is the behavior. Recorded behavior: the refusal is ValidationException/400 and no data product is created, while the same request naming a real asset succeeds.
Emulator: answers HTTP 404 `ResourceNotFoundException` with the generic asset-not-found wording `The given Asset doesn't exist. Try creating Asset before accessing it.` — the store's single ASSET_NOT_FOUND_MESSAGE, reused for this request-shape failure.
Why: a client that distinguishes "the asset reference I sent is bad, fix the payload" (400, non-retryable, surfaced as a user input error) from "a resource I addressed is gone" (404, often treated as a race to be re-read or re-created) takes the wrong branch. botocore raises ResourceNotFoundException, so `except dz.exceptions.ValidationException` handlers around CreateDataProduct never fire and the error escapes; the HTTP status also differs (404 vs 400), breaking status-based retry/alarm policy.
Fix: the item-resolution branch of the CreateDataProduct handler's validation — it must raise the operation's ValidationException with AWS's fixed item-invalid wording rather than the shared asset not-found message. See Traces for the file/line citation.

=== Cause 2 of 2: CreateListingChangeSet refuses every entityType=DATA_PRODUCT change set, so a data product can never be published ===
AWS: CreateListingChangeSet accepts `entityType` of EntityType, modeled as `ASSET | DATA_PRODUCT`, with `action` PUBLISH | UNPUBLISH. Publishing an existing data product mints a listing: HTTP 200 with `listingId` (ListingId, pattern ^[a-zA-Z0-9_-]{1,36}$), `listingRevision` and `status` (ACTIVE | CREATING | INACTIVE), and that listing then appears in SearchListings as a `dataProductListing` naming the product's dataProductId, dataProductRevision and owningProjectId, grouping its member assets' listings — while the member asset's own listing stays INACTIVE/unlisted. Smithy: CreateListingChangeSet.entityType -> EntityType enum values ASSET, DATA_PRODUCT; output listingId/listingRevision/status all @required. ResourceNotFoundException (404) is modeled only for an entity the domain does not hold.
Emulator: for a data product that was just created by CreateDataProduct in the same domain and is readable, CreateListingChangeSet(entityType="DATA_PRODUCT", action="PUBLISH") answers HTTP 404 `ResourceNotFoundException` with the message `Data product not found`. The handler resolves the entity only for ASSET and hard-codes `None` for every other entityType (services/service-com-amazonaws-datazone-datazone/src/ops/create_listing_change_set.rs lines 269-286), and its own module doc states the data-product catalog record "is not served here yet".
Why: the DATA_PRODUCT half of the publish surface is unreachable. A client that publishes a data product gets a 404 for a resource it just created and can read, which reads as state loss rather than a gap; everything downstream of the listing — GetListing on a data product listing, SearchListings returning a dataProductListing, DeleteListing of that listing, and the asset-vs-product listing visibility rule — can never be exercised. The 404 is also indistinguishable from a genuinely absent product, so retry/backoff logic keyed on not-found loops or gives up wrongly.
Fix: the entity-resolution branch of the CreateListingChangeSet handler plus the data-product listing projection in the service state — resolve DATA_PRODUCT entity identifiers against the domain's stored data products, snapshot the product revision into a listing, and project it as a dataProductListing in listing reads and search. See Traces for file/line citations.

## Evidence
Cause 1 — check datazone.create-data-product-naming-absent-asset-rejected [mismatch]:
  Request: CreateDataProduct(domainIdentifier=<dzd-...>, owningProjectIdentifier=<project>, name=<unique>, items=[{itemType: ASSET, identifier: <id of an asset the domain never had>}])
  Expected (AWS): ("ValidationException", "One or more assets with versions provided in the input are invalid.") at HTTP 400
  Actual (emulator): ("ResourceNotFoundException", "The given Asset doesn't exist. Try creating Asset before accessing it.") at HTTP 404
  Assertion: AssertionError: an absent asset item gave ('ResourceNotFoundException', "The given Asset doesn't exist. Try creating Asset before accessing it.")
  Emulator source: services/service-com-amazonaws-datazone-datazone/src/ops/create_data_product.rs lines 297-310 (`absent_data_product_item(...)` -> ResourceNotFoundException { ResourceKind::Asset.not_found_message() }).

Cause 2 — check datazone.published-data-product-found-by-search-listings-with-its-asset [error]:
  Request: CreateListingChangeSet(domainIdentifier=<dzd-...>, entityIdentifier=<id returned by a successful CreateDataProduct in the same domain>, entityType="DATA_PRODUCT", action="PUBLISH")
  Expected (AWS): HTTP 200 with listingId matching ^[a-zA-Z0-9_-]{1,36}$, a listingRevision and a status in ACTIVE|CREATING|INACTIVE; the listing then readable as item.dataProductListing with dataProductId == the product id, dataProductRevision == "1" and owningProjectId == the owning project, grouping the one member asset's listing.
  Actual (emulator): botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the CreateListingChangeSet operation: Data product not found
  Emulator source: services/service-com-amazonaws-datazone-datazone/src/ops/create_listing_change_set.rs lines 269-286 — `let entity = match entity_type { ENTITY_TYPE_ASSET => domain.assets.get(..), _ => None };` with the module doc at lines 27-30 stating entityType=DATA_PRODUCT "answers with the operation's own ResourceNotFoundException rather than inventing an entity".

## Steps to Reproduce
Cause 1:
1. CreateDomain, wait AVAILABLE; CreateProject in it; CreateAssetType and CreateAsset so a real asset exists.
2. Call CreateDataProduct(domainIdentifier=<domain>, owningProjectIdentifier=<project>, name=<unique name>, items=[{"itemType": "ASSET", "identifier": "<32-char id of no asset>"}]).
3. Observe HTTP 404 ResourceNotFoundException "The given Asset doesn't exist. Try creating Asset before accessing it."; AWS answers HTTP 400 ValidationException "One or more assets with versions provided in the input are invalid." and creates nothing.

Cause 2:
1. Same domain/project/assetType/asset setup; create an asset and call CreateDataProduct with items=[{"itemType": "ASSET", "identifier": <that asset id>}]; note the returned data product id and confirm GetDataProduct reads it back.
2. Call CreateListingChangeSet(domainIdentifier=<domain>, entityIdentifier=<that data product id>, entityType="DATA_PRODUCT", action="PUBLISH").
3. Observe HTTP 404 ResourceNotFoundException "Data product not found"; AWS mints a listing (200 with listingId/listingRevision/status) that SearchListings then returns as a dataProductListing while the member asset's own listing stays INACTIVE and unlisted.
