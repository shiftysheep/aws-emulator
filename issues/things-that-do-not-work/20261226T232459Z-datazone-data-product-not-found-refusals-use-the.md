Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.data-product-get-reads-back-each-created-member datazone.deleted-data-product-reads-and-revisions-rejected-not-found
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.data-product-get-reads-back-each-created-member|run#27|AssertionError|assert gone == want, f"GetDataProduct of the deleted product answered {gone!r}, expected {want!r}"
Issue-Key: datazone.deleted-data-product-reads-and-revisions-rejected-not-found|run#15|AssertionError|assert got == ("ResourceNotFoundException", gone), f"GetDataProduct after delete gave {got!r}"
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: abcb16f8281ea292e22e32e7dd624c325e736c9c

# datazone: data-product not-found refusals use the generic "Data product not found" wording instead of AWS's "Requested dataProduct cannot be found in domain"

> _Note: this issue was identified against the code base at commit `abcb16f8281ea292e22e32e7dd624c325e736c9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataProduct

## Description
One net-new root cause in the DataZone data-product surface, grounded in two failing behavioral checks of the `datazone` suite. Neither check is marked ALREADY FILED nor OWNED by an open issue. The closest open issue, 20261224T105051Z-datazone-2-net-new-causes-createdataproduct-refuses-an.md, covers CreateDataProduct item validation and CreateListingChangeSet entityType=DATA_PRODUCT — it does NOT name the not-found wording the data-product read/revision/delete operations answer, which is this cause.

=== Cause 1 of 1: every data-product not-found refusal carries the wrong ResourceNotFoundException message ===
AWS: GetDataProduct, CreateDataProductRevision, ListDataProductRevisions and DeleteDataProduct all model ResourceNotFoundException at HTTP 404 (Smithy: GetDataProduct errors include ResourceNotFoundException httpError 404; same for CreateDataProductRevision, ListDataProductRevisions, DeleteDataProduct; GetDataProduct doc: "Prerequisites: The data product ID must exist"). When the addressed data product is not held by the domain — including after a successful DeleteDataProduct — AWS refuses with HTTP 404 `ResourceNotFoundException` and the message `Requested dataProduct cannot be found in domain`. The whole sentence is FIXED text: it names the resource kind by its API member spelling (`dataProduct`) and deliberately echoes back nothing from the request — no data-product id, no domain id, no revision (recorded behavior; the model states the error and status but not its wording).
Emulator: answers the right status and error code but the wrong message — HTTP 404 `ResourceNotFoundException` with `Data product not found`. The text is built by `ResourceKind::DataProduct.not_found_message()`, which has no arm of its own and therefore falls through to the generic `format!("{} not found", self.as_str())` default, so every data-product miss (the read, the pinned-revision read, the revision create, the revision list and the second delete) inherits the generic `<Kind> not found` wording rather than DataZone's data-product sentence. Sibling kinds that DO have recorded sentences (FormType, AssetType, Asset, Glossary, GlossaryTerm, Subscription, SubscriptionRequest, AssetFilter …) each carry an explicit arm; DataProduct is missing one.
Why: the message is part of the API contract a client sees. Code that matches DataZone's not-found wording — error-message assertions in tests and SDK integrations, log-scraping/alarm rules keyed on the service's refusal text, and user-facing surfaces that pass the message through — reads a message AWS never produces, so it fails to recognise an ordinary "this data product is gone" refusal and reports an unknown error instead. The divergence is silent: status and code match, so only the text reveals it.
Fix: the data-product arm of the shared not-found message table in the service state (`ResourceKind::not_found_message`) — add an explicit DataProduct arm (a named constant beside FORM_TYPE_NOT_FOUND_MESSAGE / ASSET_NOT_FOUND_MESSAGE) carrying AWS's fixed sentence, so GetDataProduct, CreateDataProductRevision, ListDataProductRevisions and DeleteDataProduct cannot drift from each other. The handlers themselves already route through that helper and need no change. See Traces for file/line citations.

## Evidence
Cause 1 — check datazone.data-product-get-reads-back-each-created-member [mismatch]:
  Sequence: CreateDataProduct (one ASSET item) -> GetDataProduct (200, fields match) -> ListDataProductRevisions (one revision) -> DeleteDataProduct -> GetDataProduct of the deleted id.
  Expected (AWS): ("ResourceNotFoundException", "Requested dataProduct cannot be found in domain") at HTTP 404
  Actual (emulator): ("ResourceNotFoundException", "Data product not found") at HTTP 404
  Assertion: AssertionError: GetDataProduct of the deleted product answered ('ResourceNotFoundException', 'Data product not found'), expected ('ResourceNotFoundException', 'Requested dataProduct cannot be found in domain')
  The same check then asserts the identical (code, message) for CreateDataProductRevision of the deleted product, which the same helper serves.

Cause 1 — check datazone.deleted-data-product-reads-and-revisions-rejected-not-found [mismatch]:
  Sequence: CreateDomain -> CreateProject -> CreateAssetType -> CreateAsset -> CreateDataProduct -> GetDataProduct (200) -> DeleteDataProduct -> GetDataProduct / CreateDataProductRevision / ListDataProductRevisions / second DeleteDataProduct on the deleted id.
  Expected (AWS): all four refusals are ("ResourceNotFoundException", "Requested dataProduct cannot be found in domain") at HTTP 404
  Actual (emulator): the first of them, GetDataProduct, already answers ("ResourceNotFoundException", "Data product not found"); the check stops there, and the remaining three are served by the same helper so they carry the same wrong text.
  Assertion: AssertionError: GetDataProduct after delete gave ('ResourceNotFoundException', 'Data product not found')

Emulator source:
  services/service-com-amazonaws-datazone-datazone/src/state.rs lines 4505-4523 — `ResourceKind::not_found_message()` has explicit arms for FormType/AssetType/Asset/Glossary/GlossaryTerm/MetadataGenerationRun/LineageNode/LineageEvent/Subscription/SubscriptionRequest/AssetFilter and NO arm for DataProduct, so it falls to `_ => format!("{} not found", self.as_str())` with `Self::DataProduct => "Data product"` (line 4478).
  services/service-com-amazonaws-datazone-datazone/src/ops/get_data_product.rs lines 206-218 — both not-found returns use `ResourceKind::DataProduct.not_found_message()`.

## Steps to Reproduce
1. CreateDomain and wait until AVAILABLE; CreateProject in it; CreateAssetType and CreateAsset so a real asset exists.
2. CreateDataProduct(domainIdentifier=<domain>, owningProjectIdentifier=<project>, name=<unique name>, items=[{"itemType": "ASSET", "identifier": <that asset id>}]); note the returned data product id.
3. Confirm GetDataProduct(domainIdentifier=<domain>, identifier=<product id>) answers 200.
4. DeleteDataProduct(domainIdentifier=<domain>, identifier=<product id>).
5. Call GetDataProduct again with the same identifiers. Observe HTTP 404 ResourceNotFoundException with message "Data product not found"; AWS answers HTTP 404 ResourceNotFoundException with the fixed message "Requested dataProduct cannot be found in domain".
6. Repeat with CreateDataProductRevision, ListDataProductRevisions and a second DeleteDataProduct on the same deleted identifier: each answers the same "Data product not found" instead of AWS's "Requested dataProduct cannot be found in domain".
