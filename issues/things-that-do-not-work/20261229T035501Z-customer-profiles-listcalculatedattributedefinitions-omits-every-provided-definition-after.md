Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Related: 20261228T135218Z-customer-profiles-service-provided-calculated-attribute-catalog-stops-48c649.md
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 67b4efcd2b932af62e2247679d8d2b830f30c93d

# customer-profiles ListCalculatedAttributeDefinitions omits every provided definition after _last_error_faced

> _Note: this issue was identified against the code base at commit `67b4efcd2b932af62e2247679d8d2b830f30c93d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Cause 1 of 1: ListCalculatedAttributeDefinitions on a freshly created domain answers 200 but reports only part of the calculated-attribute catalog the SERVICE itself provisions in every domain; the listing stops after the provided definition named `_last_error_faced`, and every provided definition that sorts after it is absent from the domain altogether. Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5.

AWS: recorded behavior only for the CONTENT of the catalog — the Smithy model does not enumerate the definitions the service provides. Smithy: ListCalculatedAttributeDefinitions -> GET /domains/{DomainName}/calculated-attributes, success 200; input DomainName (httpLabel, required, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$), NextToken (httpQuery next-token, @length 1..1024), MaxResults (maxSize100, httpQuery max-results, @range 1..100); output {Items: CalculatedAttributeDefinitionsList (sensitive list), NextToken: token @length 1..1024}; errors AccessDeniedException 403, BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429. The recording shows a domain created moments earlier already holding the whole provided catalog, walked in CalculatedAttributeName order and running at least through index 51, each entry carrying its own CalculatedAttributeName, the service's own DisplayName, the service's own Description sentence, CreatedAt and LastUpdatedAt, Status COMPLETED and an empty Tags map. Because every provided name begins with '_' and a caller-created name matching the modelled name pattern sorts after them, a caller's own definition is reported at the END of the listing, after the whole provided catalog. The provided entries this step establishes and the emulator does not hold begin at index 32: `_last_interacted_item_id` / "Last interacted item id" / "Returns the customer's last interacted item id."; `_last_interacted_item_title` / "Last interacted item title" / "Returns the customer's last interacted item title."; `_last_search_query` / "Last search query" / "Returns the last search query of the customer."; `_last_used_browser` / "Last used device browser" / "Returns the last used browser by the customer."; `_last_used_device_type` / "Last used device type" / "Returns the last used device type by the customer."; `_last_visited_page` / "Last visited web page" / "Returns the last visited web page by the customer."; and the further entries through index 51 (the replay's detail is truncated past index 38, but every index 33..51 is reported missing).

Emulator: the provided catalog is a 32-entry constant whose last entry is `_last_error_faced`, so the listing carries 32 provided items and then the caller-created definition at index 32 — the slot where AWS carries `_last_interacted_item_id` — and indices 33..51 do not exist. Because a new domain's definition map is seeded from that same constant, the missing names do not exist anywhere in the domain either: GetCalculatedAttributeDefinition (GET /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}) for one of them answers 404 ResourceNotFoundException where AWS serves the provisioned definition, and CreateCalculatedAttributeDefinition with one of those names is ACCEPTED where AWS refuses it as already provisioned (the emulator's duplicate-name rule answers 400 BadRequestException with the fixed text "Calculated attribute definition with name " + the request's CalculatedAttributeName + " already exists" — the name is the request's value, the surrounding text is fixed — but only for names the constant holds).

Why: a client enumerating what a fresh domain provides sees roughly 32 of the ~52 definitions AWS provisions, so attribute pickers, segment builders and dashboards render a partial catalog; code that resolves a provided attribute by name (for example `_last_visited_page` or `_last_used_device_type`) gets 404 against the emulator while working on AWS; and a client reconciling desired against actual state reads a provisioned provided name as free, issues a create, and sees it succeed where AWS rejects it. Pagination is affected the same way: the NextToken cursor walks a catalog that ends early, so a client paging the listing never reaches the tail.

Fix: the provided-catalog table in this service crate's state module (the STANDARD_CATALOG constant that seeds every new domain's definition map) must be extended with the entries this recording establishes, each carrying the service's own DisplayName and Description verbatim and kept in CalculatedAttributeName order so a page cursor stays resumable; the readers themselves are correct — they report whatever the table holds.

Related open issue that does NOT own this step: 20261228T135218Z-customer-profiles-service-provided-calculated-attribute-catalog-stops-48c649.md describes the same truncation at `_last_error_faced`, and the earlier 20261226T054101Z-customer-profiles-service-provided-calculated-attribute-catalog-stops.md described it ending at `_frequent_item_title`; this replay still reports step task#5 as unowned, so the gap is re-filed here with the verbatim replay key.

Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, operation ListCalculatedAttributeDefinitions, verdict mismatch. HTTP status expected 200, actual 200 — the whole divergence is in the response body $.Items:
  $.Items[32].CalculatedAttributeName: expected '_last_interacted_item_id', got the caller-created definition's generated name (the name itself is a per-run value, so only its POSITION is the finding)
  $.Items[32].DisplayName: expected 'Last interacted item id', got the caller-created definition's label
  $.Items[32].Description: expected "Returns the customer's last interacted item id.", got None
  $.Items[33]: expected {'CalculatedAttributeName': '_last_interacted_item_title', 'DisplayName': 'Last interacted item title', 'Description': "Returns the customer's last interacted item title.", 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt shaped}, got None
  $.Items[34]: expected '_last_search_query' / 'Last search query' / 'Returns the last search query of the customer.', got None
  $.Items[35]: expected '_last_used_browser' / 'Last used device browser' / 'Returns the last used browser by the customer.', got None
  $.Items[36]: expected '_last_used_device_type' / 'Last used device type' / 'Returns the last used device type by the customer.', got None
  $.Items[37]: expected '_last_visited_page' / 'Last visited web page' / 'Returns the last visited web page by the customer.', got None
  $.Items[38] .. $.Items[51]: expected further provided catalog entries, got None (the emulator's list ends after index 32)
Divergence key: service=customer-profiles|ListCalculatedAttributeDefinitions|status=200->200|keys=$.Items[32].CalculatedAttributeName,...,$.Items[51]

Expected (AWS): one listing holding the entire provided catalog in CalculatedAttributeName order through index 51 — each entry with the service's DisplayName, its Description sentence, Status COMPLETED and Tags {} — followed by the caller-created definition.
Actual (emulator): 32 provided entries ending at `_last_error_faced`, then the caller-created definition at index 32; indices 33..51 absent.

Emulator source: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/standard_calculated_attributes.rs — STANDARD_CATALOG opens at line 308 and closes at line 584, its final entry `_last_error_faced` at lines 576-583; the module header at lines 32-38 states that "The observed listing is LONGER than this catalog" and that a further observation of ListCalculatedAttributeDefinitions for a fresh domain is what extends the table.

## Steps to Reproduce
1. git_clone, then build and boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1), fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5: CreateDomain, create one calculated attribute definition in that domain, then GET /domains/{DomainName}/calculated-attributes with no MaxResults.
3. Observe the 200 response's Items: 32 '_'-prefixed provided definitions ending at `_last_error_faced`, with the caller-created definition at index 32. AWS reports `_last_interacted_item_id` at index 32 and continues through index 51 before the caller-created definition.
4. Equivalently, on a fresh domain call GetCalculatedAttributeDefinition(DomainName=<domain>, CalculatedAttributeName='_last_visited_page'): the emulator answers 404 ResourceNotFoundException where AWS serves the provisioned definition; and CreateCalculatedAttributeDefinition with that same name succeeds where AWS refuses it with 400 BadRequestException.
