Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-field-option-filter-and-event-field-bounds
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-field-option-filter-and-event-field-bounds connectcases-case-batch-and-search-request-bounds
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|GetCaseEventConfiguration|4xx->2xx|$.message
Issue-Key: connectcases|GetCaseEventConfiguration|4xx->2xx|$.resourceId
Issue-Key: connectcases|GetCaseEventConfiguration|4xx->2xx|$.resourceType
Issue-Key: connectcases|GetCaseEventConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|GetCaseEventConfiguration|4xx->2xx|status
Issue-Key: connectcases|GetCaseEventConfiguration|2xx->2xx|$.eventBridge.includedData.relatedItemData
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[*]
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[*].name
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: a74c505fafff94081c81e6321dc364648947eb45

# connectcases: case-event-configuration and GetCase responses omit modeled data and never 404

> _Note: this issue was identified against the code base at commit `a74c505fafff94081c81e6321dc364648947eb45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCaseEventConfiguration, GetCase

## Description
Three net-new root causes in the Amazon Connect Cases emulator's READ path: a read that AWS answers with a modeled 404 is answered 200 instead, and two reads drop a modeled member from the response body. All three are in the response construction of a readonly operation and must be closed separately.

Cause 1 of 3 - GetCaseEventConfiguration: a domain with no case event configuration answers 200 instead of 404.
AWS: Smithy: GetCaseEventConfiguration output eventBridge -> EventBridgeConfiguration, REQUIRED; modeled error ResourceNotFoundException (client, httpError 404) whose members message, resourceId and resourceType are all required, documented as "We couldn't find the requested resource." Because the output's only member is required, there is no valid 200 for a domain that has no configuration: AWS refuses with HTTP 404 ResourceNotFoundException, the x-amzn-errortype error header, the message `Requested resource not found.` (the whole string is fixed text), resourceId set to the identifier of the missing resource taken from the request (the domain id) and resourceType set to the fixed string `CaseEventConfiguration`.
Emulator: HTTP 200 with no message, no resourceId, no resourceType and no error header - it manufactures a success for a configuration that was never put.
Why: a client that calls GetCaseEventConfiguration to decide whether to install one relies on the 404 to mean "not configured". Against the emulator it gets a 200, concludes a configuration exists, and skips the PutCaseEventConfiguration it needed; code that catches ResourceNotFoundException is never exercised, and the resourceId/resourceType a caller uses to report which resource is missing is unavailable.
Fix: the GetCaseEventConfiguration handler must look the configuration up in domain state and raise ResourceNotFoundException (populating all three required members) when there is none, instead of returning a default-constructed output.
Traces: connectcases-field-option-filter-and-event-field-bounds#task#10.

Cause 2 of 3 - GetCaseEventConfiguration: relatedItemData is dropped from includedData.
AWS: Smithy: GetCaseEventConfiguration output eventBridge -> EventBridgeConfiguration.includedData -> EventIncludedData, which has BOTH a caseData member (-> CaseEventIncludedData) and a relatedItemData member (-> RelatedItemEventIncludedData, whose includeContent is required). GetCaseEventConfiguration echoes the configuration that PutCaseEventConfiguration stored, so a configuration put with relatedItemData is read back with relatedItemData present and includeContent carrying the boolean that was stored (false in the recording).
Emulator: the response's eventBridge.includedData carries caseData but relatedItemData is absent entirely - the member is either not persisted by PutCaseEventConfiguration or not serialized by the read.
Why: the read is not a faithful echo of the write, so a client that reads the configuration, edits one field and puts it back silently DROPS the related-item event settings - a destructive round-trip. A client that branches on includeContent sees an absent member where AWS gives it an explicit false.
Fix: the case-event-configuration state and the GetCaseEventConfiguration response serializer must carry EventIncludedData.relatedItemData (including includeContent) through the put/get round trip.
Traces: connectcases-field-option-filter-and-event-field-bounds#task#12.

Cause 3 of 3 - GetCase: returned field values omit the modeled `name` member.
AWS: Smithy: GetCase output fields -> FieldValueList, required, of FieldValue{id, value, name}; FieldValue.name -> FieldName @length min 1 max 100, pattern ^.*[\S]$, documented "In GetCase and SearchCases responses, this is the name of the field". So every FieldValue in a GetCase response carries the field's name alongside its id and value - for the system title field, the name `Title`. AWS also returns the fields the request asked for (GetCase.fields -> FieldIdentifierList @length 0..220) and no others.
Emulator: the returned FieldValue entries carry only id and value - `name` is missing from every entry - and the response additionally contains an entry the recording does not have (the customer_id field value written by the BatchUpdateCase the emulator should have rejected; that extra entry is a consequence of the BatchUpdateCase validation gap filed separately, while the missing `name` is this cause).
Why: a client or UI that renders a case from GetCase uses `name` as the human-readable label for each field value; with the member absent it has nothing to display and must issue extra BatchGetField calls AWS makes unnecessary. A consumer that keys off `name` rather than `id` finds no field at all.
Fix: the GetCase response serializer (the FieldValue projection in its handler) must resolve each returned field's name from the domain's field definitions and populate FieldValue.name.
Traces: connectcases-case-batch-and-search-request-bounds#task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 323 steps, 26 mismatched).

Cause 1 - connectcases-field-option-filter-and-event-field-bounds#task#10 (GetCaseEventConfiguration)
  status: expected 404, got 200
  $.message: missing (expected 'Requested resource not found.', got None)
  $.resourceId: missing (expected the domain id from the request, recorded as 'a73d95c8-411d-4b3b-9070-d39df2d4d7d8', got None)
  $.resourceType: missing (expected 'CaseEventConfiguration', got None)
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)
  (the UUID is this run's domain id - a value from the request; the message and resourceType are fixed text)

Cause 2 - connectcases-field-option-filter-and-event-field-bounds#task#12 (GetCaseEventConfiguration), status 200 both sides
  $.eventBridge.includedData.relatedItemData: missing (expected {'includeContent': False}, got None)

Cause 3 - connectcases-case-batch-and-search-request-bounds#task#15 (GetCase), status 200 both sides
  $.fields[0].name: missing (expected 'Title', got None)
  $.fields[1]: extra (expected None, got {'id': 'customer_id', 'value': {'stringValue': <the customer id the emulator wrongly accepted>}})
  (the missing `name` is this cause; the extra entry follows from the BatchUpdateCase customerId validation gap filed as a separate issue)

## Steps to Reproduce
Common setup (as the fixtures do): CreateDomain, poll GetDomain until domainStatus is 'Active', CreateField and CreateTemplate(status='Active').

Cause 1: on a freshly created, Active domain for which PutCaseEventConfiguration has NOT been called, call GetCaseEventConfiguration(domainId). Expect HTTP 404 ResourceNotFoundException with message 'Requested resource not found.', resourceId = domainId and resourceType = 'CaseEventConfiguration'; the emulator answers 200.

Cause 2: call PutCaseEventConfiguration(domainId, eventBridge={enabled:true, includedData:{caseData:{fields:[{id:<an existing field id>}]}, relatedItemData:{includeContent:false}}}), then call GetCaseEventConfiguration(domainId) and inspect eventBridge.includedData: relatedItemData is absent from the emulator's response.

Cause 3: CreateCase in the domain, then call GetCase(domainId, caseId, fields=[{id:'title'}]) and inspect fields[0]: the emulator returns id and value but no `name`, where AWS returns name 'Title'.
