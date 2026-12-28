Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds customer-profiles-calculated-attribute-definitions-listed-then-removed calculated-attributes-for-a-profile-without-objects
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.NextToken
Issue-Key: customer-profiles|ListCalculatedAttributesForProfile|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: f4abd2af84b95ce169d4bf02704957bea0a0fe2d

# customer-profiles calculated-attribute listings diverge: short standard catalog and 20-item page cap

> _Note: this issue was identified against the code base at commit `f4abd2af84b95ce169d4bf02704957bea0a0fe2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
The calculated-attribute readers of customer-profiles answer 200 with a list that is not the list AWS serves. TWO independent causes, both in the calculated-attribute listing path; a fixer must close BOTH before submitting.

Cause 1 of 2 — the service-provided calculated attribute catalog is short, and two of the entries it does hold report no Description (fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, ListCalculatedAttributeDefinitions).
AWS: recorded behavior only — the set of definitions the service itself provisions in every domain is not in the Smithy model (Smithy: ListCalculatedAttributeDefinitions -> Items: CalculatedAttributeDefinitionsList of ListCalculatedAttributeDefinitionItem{CalculatedAttributeName, DisplayName, Description (sensitiveText, len 1..1000), CreatedAt, LastUpdatedAt, UseHistoricalData, Status, Tags}; HTTP GET /domains/{DomainName}/calculated-attributes, 200). The recording shows a domain holding the full service catalog: every entry carries CalculatedAttributeName, DisplayName, a Description sentence, CreatedAt/LastUpdatedAt, Status COMPLETED and an empty Tags map, and the listing runs past index 51 — it includes, in CalculatedAttributeName order, entries this emulator does not hold at all (_cases_open_status_count "Count of open cases", _devices_count "Count of devices", _frequent_caller "Frequent caller", _frequent_error_faced "Most frequently faced error.", _frequent_item_id, _frequent_item_title and the rest of the catalog through index 51), and it carries a Description for _cases_closed_status_count and _cases_count, which this emulator holds with no Description.
Emulator: the catalog constant STANDARD_CATALOG holds exactly 20 entries, ending at _cases_count, and marks description: None for _cases_closed_status_count and _cases_count, so the listing stops at index 19 and those two items omit Description. Every definition past _cases_count therefore does not exist in any domain: a read or a listing of one is a resource the emulator does not have (and a CreateCalculatedAttributeDefinition of such a name would be accepted where AWS rejects it as already provisioned).
Why: a client enumerating the calculated attributes a fresh domain provides sees roughly 20 of the ~52 AWS provisions and loses the Description it renders beside each one, so attribute pickers, dashboards and any code that resolves a standard attribute by name (for example _cases_open_status_count) fail against the emulator while working on AWS.
Fix: the service-provided catalog in the customer-profiles crate's state — src/state/standard_calculated_attributes.rs STANDARD_CATALOG — extend it with the entries the recording establishes, each with the DisplayName and Description the recording states verbatim, kept in CalculatedAttributeName order so the listing cursor stays resumable; the module docs say a recording of ListCalculatedAttributeDefinitions is exactly what extends this table.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

Cause 2 of 2 — a 20-item default page cap is applied to calculated-attribute listings, so the caller's own definition is pushed onto a second page and a NextToken AWS never returns is emitted (fixtures customer-profiles-calculated-attribute-definitions-listed-then-removed#task#5 for ListCalculatedAttributeDefinitions and calculated-attributes-for-a-profile-without-objects#task#6 for ListCalculatedAttributesForProfile).
AWS: recorded behavior only for the default page size — Smithy declares MaxResults (maxSize100, range 1..100) on both ListCalculatedAttributeDefinitions and ListCalculatedAttributesForProfile and documents no default for either ("The maximum number of calculated attribute definitions returned per page"); the modelled NextToken (token, len 1..1024) is the cursor of the next page. The recordings send no MaxResults and AWS answers with every definition the domain holds in ONE page and NO NextToken: in customer-profiles-calculated-attribute-definitions-listed-then-removed the caller-created definition is present in the response and NextToken is absent, and in calculated-attributes-for-a-profile-without-objects the per-profile listing contains the caller-created attribute with DisplayName "purchase count", IsDataPartial "true" and Value "0" (a COUNT over a profile with no objects is reported as the string "0", not omitted).
Emulator: crate::state::paginate falls back to DEFAULT_PAGE_SIZE = 20 whenever MaxResults is absent, so both handlers cut the first page after 20 definitions. Because the service-provided names all begin with '_' and sort before a caller's name, the caller's own definition always lands past the cut: ListCalculatedAttributeDefinitions returned the 20 standard definitions with NextToken set to the deferred definition's name where AWS returned it in the page with no NextToken, and ListCalculatedAttributesForProfile omitted the caller's attribute item entirely from the first page.
Why: the operation a client performs right after creating a calculated attribute — list it back, or read its value for a profile — does not find it, and a client that treats an absent NextToken as "last page" (the modelled contract) stops before ever seeing its own definition. The spurious NextToken also makes a single-page client's result silently incomplete.
Fix: the pagination default these two handlers use — the MaxResults fallback in src/state.rs (DEFAULT_PAGE_SIZE, applied by paginate) as consumed by src/ops/list_calculated_attribute_definitions.rs and src/ops/list_calculated_attributes_for_profile.rs: the 20 taken from SearchProfiles' documented default must not be applied to the calculated-attribute listings, which return the whole set when no MaxResults is sent, and NextToken must stay absent when no item was withheld.
Traces: customer-profiles-calculated-attribute-definitions-listed-then-removed#task#5, calculated-attributes-for-a-profile-without-objects#task#6.

Neither cause is covered by an open issue: the open customer-profiles issues 20261218T044927Z-customer-profiles-success-responses-serialize-members-aws-omits, 20261220T084629Z-customer-profiles-listsegmentdefinitions-omits-description-on-the-aws, 20261219T194535Z-customer-profiles-listprofileobjecttypetemplates-built-in-template-catalog-is and 20261223T105726Z-customer-profiles-batchgetintentforprofile-error-messages-and-errors-ordering own the segment-definition, object-type-template and intent divergences, not the calculated-attribute catalog or the calculated-attribute page size.

## Evidence
Cause 1 (ListCalculatedAttributeDefinitions, fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5; HTTP 200 both sides):
  $.Items[18].Description: expected "Returns the count of customer's closed cases.", got None
  $.Items[19].Description: expected "Returns the count of customer's cases for a customer.", got None
  $.Items[20]: expected {'CalculatedAttributeName': '_cases_open_status_count', 'Description': "Returns the count of customer's open cases.", 'DisplayName': 'Count of open cases', 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt shaped}, got None
  $.Items[21]: expected {'CalculatedAttributeName': '_devices_count', 'Description': 'Returns the count of devices for a customer.', 'DisplayName': 'Count of devices', ...}, got None
  $.Items[22]: expected {'CalculatedAttributeName': '_frequent_caller', 'Description': 'Returns true or false based on the number of times a customer has called.', 'DisplayName': 'Frequent caller', ...}, got None
  $.Items[23]: expected {'CalculatedAttributeName': '_frequent_error_faced', ...}, got None
  ... through $.Items[51], plus $.NextToken
  Emulator source: src/state/standard_calculated_attributes.rs STANDARD_CATALOG ends at the 20th entry (_cases_count), and _cases_closed_status_count / _cases_count carry description: None.

Cause 2a (ListCalculatedAttributeDefinitions, fixture customer-profiles-calculated-attribute-definitions-listed-then-removed, step task#5; HTTP 200 both sides):
  $.Items[0]: expected {'CalculatedAttributeName': 'sim2real-probe-spend-8f8043e1', 'Description': 'sum of order amounts', 'DisplayName': 'Order total', 'Status': 'COMPLETED', 'Tags': {}} — missing from the emulator's page, which starts at '_asset_first_occurrence'
  $.NextToken: expected absent (null), got 'sim2real-probe-spend-8f8043e1' — the emulator deferred the caller's own definition to a second page

Cause 2b (ListCalculatedAttributesForProfile, fixture calculated-attributes-for-a-profile-without-objects, step task#6; HTTP 200 both sides):
  $.Items[0]: expected {'CalculatedAttributeName': 'sim2real-probe-visits-73084194', 'DisplayName': 'purchase count', 'IsDataPartial': 'true', 'Value': '0'}, got {'CalculatedAttributeName': '_asset_first_occurrence', 'DisplayName': 'First asset purchased date', 'IsDataPartial': 'true'} — the caller's attribute is absent from the first page
  Emulator source: src/ops/list_calculated_attributes_for_profile.rs and src/ops/list_calculated_attribute_definitions.rs both call crate::state::paginate(..., input.max_results), and paginate uses `max_results.map_or(DEFAULT_PAGE_SIZE, ...)` with DEFAULT_PAGE_SIZE = 20 (src/state.rs).

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator built from this checkout.
2. Cause 1: replay fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5 — GET /domains/{DomainName}/calculated-attributes on a freshly created domain with no MaxResults. The response carries 20 Items; AWS's carries the whole service catalog through index 51, with a Description on every entry including _cases_closed_status_count and _cases_count.
3. Cause 2a: replay fixture customer-profiles-calculated-attribute-definitions-listed-then-removed, step task#5 — create a calculated attribute definition (for example 'sim2real-probe-spend-8f8043e1'), then GET /domains/{DomainName}/calculated-attributes with no MaxResults. The emulator answers the 20 service-provided definitions and NextToken = the created definition's name; AWS answers with the created definition present and no NextToken.
4. Cause 2b: replay fixture calculated-attributes-for-a-profile-without-objects, step task#6 — create a COUNT calculated attribute, create a profile with no ingested objects, then GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes with no MaxResults. The created attribute (DisplayName 'purchase count', IsDataPartial 'true', Value '0') is missing from the emulator's page.
