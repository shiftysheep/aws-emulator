Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medical-imaging.list-image-set-versions-token-from-search-image-sets-rejected medical-imaging.search-image-sets-token-from-list-image-set-versions-rejected
Issue-Shape-Id: com.amazonaws.medicalimaging#AHIGatewayService
Issue-Key: medical-imaging.list-image-set-versions-token-from-search-image-sets-rejected|run#13|AssertionError|assert got == expected, f"a search token in a version listing answered {got!r}"
Issue-Key: medical-imaging.search-image-sets-token-from-list-image-set-versions-rejected|run#15|AssertionError|assert got == expected, f"a version-listing token in a search answered {got!r}"
Issue-Finder-Service: com.amazonaws.medicalimaging#AHIGatewayService
Issue-Trace-Services: com.amazonaws.medicalimaging#AHIGatewayService
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# medical-imaging: a foreign pagination token is refused with the wrong ValidationException message in ListImageSetVersions and SearchImageSets

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListImageSetVersions

## Description
HealthImaging refuses a nextToken that was issued by a *different* paginated operation with a ValidationException whose message has a fixed shape: `Pagination token exception in operation '<internal operation name>': filter parameters changed in the request`. The emulator refuses such a token with the right code (ValidationException) and the right HTTP status (400), but builds a different message: it labels the message with the PUBLIC API operation name instead of the internal one AWS names, and it replaces the reason clause with an internal decode diagnostic (`invalid payload wrapping schema -5282`) that AWS never emits. This issue bundles 2 causes, one per operation; both are the same message-construction defect in the medical-imaging pagination-token validator, and each needs its own operation label and the AWS reason clause.

Cause 1 of 2 — ListImageSetVersions (check: medical-imaging.list-image-set-versions-token-from-search-image-sets-rejected).
AWS: Smithy (services/service-com-amazonaws-medicalimaging-ahigatewayservice) models ListImageSetVersions.nextToken as NextToken (@length 1..8192, pattern ^\p{ASCII}{0,8192}$) and binds ValidationException (client, httpError 400); the model says nothing about the message text, so this is recorded behavior only: handed a nextToken minted by SearchImageSets, AWS answers HTTP 400 / ValidationException with the message `Pagination token exception in operation 'ListImageSetResourceVersions': filter parameters changed in the request`. Fixed text: `Pagination token exception in operation '` + the internal operation name + `': filter parameters changed in the request`. The only variable part is the operation name, and for the public ListImageSetVersions API it is the constant `ListImageSetResourceVersions` — the internal name, not the public one. Nothing in the message is derived from the request's datastoreId, imageSetId or the token bytes.
Emulator: answers ValidationException with `Pagination token exception in operation 'ListImageSetVersions': invalid payload wrapping schema -5282`.

Cause 2 of 2 — SearchImageSets (check: medical-imaging.search-image-sets-token-from-list-image-set-versions-rejected).
AWS: Smithy models SearchImageSets.nextToken identically (NextToken, @length 1..8192) and binds ValidationException (client, httpError 400); message text is recorded behavior only: handed a nextToken minted by ListImageSetVersions, AWS answers HTTP 400 / ValidationException with `Pagination token exception in operation 'ListImageSetsMetadata': filter parameters changed in the request`. Same template as cause 1, with the internal operation name for the public SearchImageSets API being the constant `ListImageSetsMetadata`.
Emulator: answers ValidationException with `Pagination token exception in operation 'SearchImageSets': invalid payload wrapping schema -5282`.

Why: a client that matches on the refusal message — the common way to tell "this token belongs to another listing / the filters changed, restart the pagination" from a transient or structural token fault — never matches, because both the operation label and the whole reason clause differ. The leaked `invalid payload wrapping schema -5282` additionally exposes an emulator-internal decoder diagnostic and a magic number that no AWS client can interpret, and makes two different public operations report two different, non-AWS reasons for one and the same condition.

Fix: the pagination-token validation shared by the ListImageSetVersions and SearchImageSets handlers in the medical-imaging crate. When a presented token decodes but belongs to another operation / another filter set, the refusal must be built from AWS's template (`filter parameters changed in the request`) and labelled with the operation's internal name (ListImageSetResourceVersions for ListImageSetVersions, ListImageSetsMetadata for SearchImageSets); the decoder's own failure detail must not be surfaced to the client. Both operations keep ValidationException / HTTP 400 — only the message is wrong.

Traces: medical-imaging.list-image-set-versions-token-from-search-image-sets-rejected, medical-imaging.search-image-sets-token-from-list-image-set-versions-rejected.

## Evidence
Cause 1 — ListImageSetVersions, token minted by SearchImageSets on the same datastore/criteria:
  Expected (AWS): ('ValidationException', "Pagination token exception in operation 'ListImageSetResourceVersions': filter parameters changed in the request")
  Actual (emulator): ('ValidationException', "Pagination token exception in operation 'ListImageSetVersions': invalid payload wrapping schema -5282")
  Assertion: check_medical_imaging_list_image_set_versions_token_from_search_image_sets_rejected.py:284 — "a search token in a version listing answered (...)"

Cause 2 — SearchImageSets, token minted by ListImageSetVersions on the same datastore:
  Expected (AWS): ('ValidationException', "Pagination token exception in operation 'ListImageSetsMetadata': filter parameters changed in the request")
  Actual (emulator): ('ValidationException', "Pagination token exception in operation 'SearchImageSets': invalid payload wrapping schema -5282")
  Assertion: check_medical_imaging_search_image_sets_token_from_list_image_set_versions_rejected.py:286 — "a version-listing token in a search answered (...)"

In both cases the error code and the 400 status match AWS; the divergence is confined to the message. Fixed text that must match exactly: "Pagination token exception in operation '<name>': filter parameters changed in the request". The <name> is the operation's internal name (a constant per operation, not the public API name); no value from the request or from the token appears in the message.

## Steps to Reproduce
1. Create a HealthImaging datastore and wait for ACTIVE; import two DICOM instances for one patient so the store holds two image sets, then UpdateImageSetMetadata on one of them so it has two versions.
2. Mint a cross-operation token:
   a. For cause 1: nextToken = SearchImageSets(datastoreId, searchCriteria=<patient filter>, maxResults=1).nextToken, then call ListImageSetVersions(datastoreId, imageSetId=<the two-version set>, maxResults=1, nextToken=<that token>).
   b. For cause 2: nextToken = ListImageSetVersions(datastoreId, imageSetId=<the two-version set>, maxResults=1).nextToken, then call SearchImageSets(datastoreId, searchCriteria=<patient filter>, maxResults=1, nextToken=<that token>).
3. Observe the refusal's Error.Code and Error.Message. Both calls return ValidationException/400, but the message is "Pagination token exception in operation '<public op name>': invalid payload wrapping schema -5282" instead of "Pagination token exception in operation 'ListImageSetResourceVersions'|'ListImageSetsMetadata': filter parameters changed in the request".
4. Confirm the operations' own tokens still page correctly (they do), so only the foreign-token refusal message diverges.
