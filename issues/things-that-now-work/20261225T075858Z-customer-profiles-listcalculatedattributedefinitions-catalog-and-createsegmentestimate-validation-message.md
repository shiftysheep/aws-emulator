Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds customer-profiles-create-segment-estimate-validation
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Key: customer-profiles|CreateSegmentEstimate|4xx->4xx|$.Message
Issue-Related: 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 83a7f2c043f8e2bf11eed7e86dde08f1ae0d6089

# customer-profiles ListCalculatedAttributeDefinitions catalog and CreateSegmentEstimate validation message diverge from AWS

> _Note: this issue was identified against the code base at commit `83a7f2c043f8e2bf11eed7e86dde08f1ae0d6089`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Two net-new wire divergences in the customer-profiles emulator, both answering with the right HTTP status but the wrong body content. A fixer must close BOTH causes before submitting.

Cause 1 of 2 — ListCalculatedAttributeDefinitions: the service-provided calculated-attribute catalog the emulator seeds into every domain is truncated, and two of the entries it does hold carry no Description (fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5).
AWS: Smithy: ListCalculatedAttributeDefinitions -> GET /domains/{DomainName}/calculated-attributes, HTTP 200, output {Items: CalculatedAttributeDefinitionsList of ListCalculatedAttributeDefinitionItem{CalculatedAttributeName (typeName, len 1..255, pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$), DisplayName, Description (sensitiveText, len 1..1000, sensitive), CreatedAt, LastUpdatedAt, UseHistoricalData, Status (ReadinessStatus), Tags}, NextToken}. The exact membership of the catalog the service itself provisions is NOT in the model, so: recorded behavior only. The recording of a freshly created domain shows the full service catalog, ordered by CalculatedAttributeName and running past index 51, with every entry carrying a DisplayName, a Description sentence, CreatedAt/LastUpdatedAt, Status COMPLETED and an empty Tags map — including entries this emulator does not provision at all (_cases_open_status_count / 'Count of open cases' / "Returns the count of customer's open cases."; _devices_count / 'Count of devices' / 'Returns the count of devices for a customer.'; _frequent_caller / 'Frequent caller' / 'Returns true or false based on the number of times a customer has called.'; _frequent_error_faced / 'Most frequently faced error.'; _frequent_item_id; _frequent_item_title; and the remainder of the catalog through index 51) — and including a Description on _cases_closed_status_count ("Returns the count of customer's closed cases.") and _cases_count ("Returns the count of customer's cases for a customer.").
Emulator: the seeded catalog stops after 20 entries (the last being _cases_count), and the two entries _cases_closed_status_count and _cases_count are seeded with no Description at all, so those members are omitted from the serialized items. The listing therefore ends where AWS's catalog is only ~40% enumerated, and the next index the emulator emits is a caller-created definition rather than the next standard one.
Why: a client enumerating the calculated attributes a fresh domain provides sees roughly 20 of the ~52 AWS provisions, and loses the Description it renders beside two it does see. Any code that resolves a standard attribute by name (for example _cases_open_status_count or _devices_count), builds an attribute picker, or reads a standard definition back with GetCalculatedAttributeDefinition fails against the emulator while working on AWS; conversely a CreateCalculatedAttributeDefinition using one of the missing standard names is accepted here where AWS refuses it as already provisioned.
Fix: the service-provided catalog table in the customer-profiles crate's state (the constant the ListCalculatedAttributeDefinitions handler reads) — extend it to the full set the recording establishes, each with the DisplayName and Description the recording states, kept in CalculatedAttributeName order so the pagination cursor stays resumable, and populate the Description of _cases_closed_status_count and _cases_count instead of leaving them empty.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

Cause 2 of 2 — CreateSegmentEstimate: the BadRequestException raised when neither segment query is supplied uses the emulator's own wording instead of AWS's (fixture customer-profiles-create-segment-estimate-validation, step task#4).
AWS: Smithy: CreateSegmentEstimate -> POST /domains/{DomainName}/segment-estimates, 200; input {DomainName (httpLabel, required), SegmentQuery: SegmentGroupStructure, SegmentSqlQuery: sensitiveString1To50000} — NEITHER query member is @required, so the "one of them must be present" rule is enforced in the handler, not by shape validation; errors include BadRequestException (client, httpError 400, member Message). Recorded behavior for the message: a request that omits both members is answered HTTP 400 BadRequestException with Message "Segment query is null". That message is entirely FIXED TEXT — it interpolates nothing from the request or from state (no domain name, no member names).
Emulator: answers the correct 400 BadRequestException but with Message "Must specify either SegmentSqlQuery or SegmentQuery. Domain: <DomainName>" — different fixed text, plus a trailing "Domain: " clause interpolated from the request's DomainName label that AWS never emits. (The domain name in the recording is a per-run generated value and is not itself part of any requirement; the defect is that the message carries it at all, and that the fixed text differs.)
Why: clients and test suites that branch on, assert against, or surface the BadRequestException message for a malformed CreateSegmentEstimate see text AWS never produces, and the leaked domain name makes the message non-deterministic across runs where AWS's is constant.
Fix: the CreateSegmentEstimate handler's input validation — the branch that rejects a request carrying neither SegmentQuery nor SegmentSqlQuery must raise BadRequestException with the exact message "Segment query is null" and no interpolated request values.
Traces: customer-profiles-create-segment-estimate-validation#task#4.

Overlap with open issues: the replay reported no owner for either cluster. Cause 1 overlaps the catalog half of the open issue 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md (its Cause 1 describes the same short catalog and the same two missing Descriptions; its Cause 2, the 20-item default page cap, no longer reproduces — the emulator now emits items past index 19). The open issue 20261224T112955Z-customer-profiles-listcalculatedattributedefinitions-hides-caller-created-definitions-behind.md covers the behavioral page-cap checks, not the catalog membership. Cause 2 is not described by any open customer-profiles issue. Closing Cause 1 together with that issue's Cause 1 is expected.

## Evidence
Cause 1 — ListCalculatedAttributeDefinitions, fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5 (HTTP 200 expected, 200 actual; verdict mismatch, divergence_key service=customer-profiles|ListCalculatedAttributeDefinitions|status=200->200):
  $.Items[18].Description: missing — expected "Returns the count of customer's closed cases.", got None
  $.Items[19].Description: missing — expected "Returns the count of customer's cases for a customer.", got None
  $.Items[20].CalculatedAttributeName: value_mismatch — expected '_cases_open_status_count', got a caller-created definition's name (per-run generated)
  $.Items[20].DisplayName: value_mismatch — expected 'Count of open cases', got the caller-created definition's display name
  $.Items[20].Description: missing — expected "Returns the count of customer's open cases.", got None
  $.Items[21]: missing — expected {'CalculatedAttributeName': '_devices_count', 'DisplayName': 'Count of devices', 'Description': 'Returns the count of devices for a customer.', 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt shaped}, got None
  $.Items[22]: missing — expected {'CalculatedAttributeName': '_frequent_caller', 'DisplayName': 'Frequent caller', 'Description': 'Returns true or false based on the number of times a customer has called.', ...}, got None
  $.Items[23]: missing — expected {'CalculatedAttributeName': '_frequent_error_faced', 'DisplayName': 'Most frequently faced error.', 'Description': 'Returns the most frequently faced error by the customer.', ...}, got None
  $.Items[24]: missing — expected {'CalculatedAttributeName': '_frequent_item_id', 'Description': "Returns the customer's most frequently interacted item id.", ...}, got None
  $.Items[25]: missing — expected {'CalculatedAttributeName': '_frequent_item_title', ...}, got None
  ... the same 'missing' verdict continues for every index through $.Items[51]
  (reported keys: $.Items[18].Description, $.Items[19].Description, $.Items[20].CalculatedAttributeName/.Description/.DisplayName, and $.Items[21] .. $.Items[51])

Cause 2 — CreateSegmentEstimate, fixture customer-profiles-create-segment-estimate-validation, step task#4 (HTTP 400 expected, 400 actual; verdict mismatch, divergence_key service=customer-profiles|CreateSegmentEstimate|status=400->400|keys=$.Message):
  $.Message: value_mismatch
    Expected (AWS): 'Segment query is null'   — fixed text, no interpolation
    Actual (emulator): 'Must specify either SegmentSqlQuery or SegmentQuery. Domain: <DomainName from the request>'
  Error shape and status agree on both sides: HTTP 400, BadRequestException.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5 — CreateDomain, then GET /domains/{DomainName}/calculated-attributes (ListCalculatedAttributeDefinitions) with no MaxResults. Observe the service-provided catalog ends at _cases_count after 20 entries, and that _cases_closed_status_count and _cases_count carry no Description. AWS returns the catalog through index 51 — _cases_open_status_count, _devices_count, _frequent_caller, _frequent_error_faced, _frequent_item_id, _frequent_item_title and the rest — each with DisplayName, Description, Status COMPLETED and empty Tags.
3. Cause 2: replay fixture customer-profiles-create-segment-estimate-validation, step task#4 — CreateDomain, then POST /domains/{DomainName}/segment-estimates (CreateSegmentEstimate) with NEITHER SegmentQuery nor SegmentSqlQuery in the body. Both sides answer HTTP 400 BadRequestException; compare $.Message: the emulator returns 'Must specify either SegmentSqlQuery or SegmentQuery. Domain: <domain>' where AWS returns exactly 'Segment query is null'.
