Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Related: 20261226T054101Z-customer-profiles-service-provided-calculated-attribute-catalog-stops.md
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: e43595a44fd88255c12e4c7ccfb72bc32398f08c

# customer-profiles service-provided calculated attribute catalog stops at _last_error_faced

> _Note: this issue was identified against the code base at commit `e43595a44fd88255c12e4c7ccfb72bc32398f08c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Cause 1 of 1: ListCalculatedAttributeDefinitions answers 200, but the set of calculated attribute definitions the SERVICE itself provisions in every domain is still truncated. The catalog now runs further than it used to — it ends at `_last_error_faced` instead of `_frequent_item_title` — but every service-provided definition that sorts after `_last_error_faced` still does not exist in any domain.

AWS: recorded behavior only — the Smithy model does not enumerate the service-provided catalog (Smithy: ListCalculatedAttributeDefinitions -> GET /domains/{DomainName}/calculated-attributes, 200, output {Items: CalculatedAttributeDefinitionsList (sensitive list of ListCalculatedAttributeDefinitionItem{CalculatedAttributeName, DisplayName, Description, CreatedAt, LastUpdatedAt, UseHistoricalData, Status, Tags}), NextToken: token @length 1..1024}; MaxResults targets maxSize100 @range 1..100; errors AccessDeniedException 403, BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429). The recording shows a freshly created domain already holding the whole service catalog, listed in CalculatedAttributeName order and running at least through index 51, every entry carrying its own CalculatedAttributeName, the service's own DisplayName, the service's own Description sentence, CreatedAt/LastUpdatedAt, Status COMPLETED and an empty Tags map. The entries this replay establishes and the emulator does not hold begin at index 32 and include: `_last_interacted_item_id` / "Last interacted item id" / "Returns the customer's last interacted item id."; `_last_interacted_item_title` / "Last interacted item title" / "Returns the customer's last interacted item title."; `_last_search_query` / "Last search query" / "Returns the last search query of the customer."; `_last_used_browser` / "Last used device browser" / "Returns the last used browser by the customer."; `_last_used_device_type` / "Last used device type" / "Returns the last used device type by the customer."; `_last_visited_page` / "Last visited web page" / "Returns the last visited web page by the customer."; and the remaining entries through index 51. Because every service-provided name begins with '_' and a caller-created name matching the modelled pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$ sorts after them, AWS reports a caller's own definition at the END of the listing, after the whole standard catalog.

Emulator: the catalog constant STANDARD_CATALOG now holds 32 entries, the last being `_last_error_faced`, so the listing carries only 32 service-provided items and the caller-created definition lands at index 32 where AWS carries `_last_interacted_item_id`; indices 33..51 are absent altogether. Every definition past `_last_error_faced` therefore does not exist in any domain — GetCalculatedAttributeDefinition (GET /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}) for one of those names answers 404 ResourceNotFoundException where AWS serves it, and a CreateCalculatedAttributeDefinition using one of those names is accepted where AWS refuses it as already provisioned (the emulator's own duplicate-name rule answers 400 BadRequestException with the fixed text "Calculated attribute definition with name " + the request's CalculatedAttributeName + " already exists" only for names it does hold — the name is the request's value, the rest is fixed text).

Why: a client enumerating what a fresh domain provides sees 32 of the ~52 definitions AWS provisions, so attribute pickers and dashboards render a partial catalog, and any code resolving a standard attribute by name (for example `_last_visited_page` or `_last_used_device_type`) fails against the emulator while working on AWS. A client reconciling desired against actual state also mis-reads a provisioned standard name as free and tries to create it, and then sees the create succeed where AWS rejects it.

Fix: the service-provided catalog in this crate's state — the STANDARD_CATALOG table in the customer-profiles crate's state module — must be extended with the entries this recording establishes, each carrying the service's own DisplayName and Description verbatim and kept in CalculatedAttributeName order so the listing cursor stays resumable; the module's own docs state that a further observation of ListCalculatedAttributeDefinitions for a fresh domain is exactly what extends the table.

Related open issue that does NOT cover this: 20261226T054101Z-customer-profiles-service-provided-calculated-attribute-catalog-stops.md described the catalog ending at `_frequent_item_title` with the divergence starting at index 26; the catalog has since been extended through `_last_error_faced`, so that description no longer matches the emulator and the replay reports this step as unowned. Earlier related issues 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md and 20261224T112955Z-customer-profiles-listcalculatedattributedefinitions-hides-caller-created-definitions-behind.md likewise describe behaviors that have changed. None of them owns the entries past `_last_error_faced`.

Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, ListCalculatedAttributeDefinitions; HTTP 200 expected and 200 actual, so the divergence is entirely in $.Items:
  $.Items[32].CalculatedAttributeName: expected '_last_interacted_item_id', got the caller-created definition's name (a per-run generated value, so only its POSITION is the finding)
  $.Items[32].DisplayName: expected 'Last interacted item id', got the caller-created definition's label
  $.Items[32].Description: expected "Returns the customer's last interacted item id.", got None
  $.Items[33]: expected {'CalculatedAttributeName': '_last_interacted_item_title', 'DisplayName': 'Last interacted item title', 'Description': "Returns the customer's last interacted item title.", 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt shaped}, got None
  $.Items[34]: expected {'CalculatedAttributeName': '_last_search_query', 'DisplayName': 'Last search query', 'Description': 'Returns the last search query of the customer.', ...}, got None
  $.Items[35]: expected {'CalculatedAttributeName': '_last_used_browser', 'DisplayName': 'Last used device browser', 'Description': 'Returns the last used browser by the customer.', ...}, got None
  $.Items[36]: expected {'CalculatedAttributeName': '_last_used_device_type', 'DisplayName': 'Last used device type', 'Description': 'Returns the last used device type by the customer.', ...}, got None
  $.Items[37]: expected {'CalculatedAttributeName': '_last_visited_page', 'DisplayName': 'Last visited web page', 'Description': 'Returns the last visited web page by the customer.', ...}, got None
  $.Items[38] .. $.Items[51]: expected further catalog entries, got None (the emulator's list ends at index 32)

Emulator source: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/standard_calculated_attributes.rs — the STANDARD_CATALOG table begins at line 308 and its last entry is `_last_error_faced` (32 entries; the label/sentence table asserting them runs to line 838), and the module header at lines 32-38 states outright that "The observed listing is LONGER than this catalog".

Expected (AWS): one listing containing the whole service-provided catalog in CalculatedAttributeName order through index 51, each entry with the service's DisplayName, its Description sentence, Status COMPLETED and Tags {}, followed by the caller-created definition.
Actual (emulator): 32 service-provided entries ending at `_last_error_faced`, then the caller-created definition at index 32; indices 33..51 absent.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5: CreateDomain, create one calculated attribute definition, then GET /domains/{DomainName}/calculated-attributes with no MaxResults.
3. Observe Items holds 32 `_`-prefixed service-provided definitions ending at `_last_error_faced`, with the caller-created definition at index 32. AWS's listing carries `_last_interacted_item_id` at index 32 and continues through index 51 before the caller-created definition.
4. Equivalently, call GetCalculatedAttributeDefinition(DomainName=<domain>, CalculatedAttributeName='_last_visited_page') on a fresh domain: the emulator answers 404 ResourceNotFoundException where AWS serves the provisioned definition.
