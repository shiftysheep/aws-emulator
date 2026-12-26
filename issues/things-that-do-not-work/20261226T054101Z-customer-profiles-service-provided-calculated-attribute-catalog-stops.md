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
Issue-Related: 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: aa56e9004cb729c5230768638faf4607c78b74f4

# customer-profiles service-provided calculated attribute catalog stops at _frequent_item_title

> _Note: this issue was identified against the code base at commit `aa56e9004cb729c5230768638faf4607c78b74f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Cause 1 of 1: ListCalculatedAttributeDefinitions answers 200, but the set of definitions the SERVICE itself provisions in every domain is truncated — the emulator's catalog ends at `_frequent_item_title`, so every service-provided definition that sorts after it does not exist in any domain.

AWS: recorded behavior only — the Smithy model does not enumerate the service-provided catalog (Smithy: ListCalculatedAttributeDefinitions -> GET /domains/{DomainName}/calculated-attributes, 200, output {Items: CalculatedAttributeDefinitionsList (sensitive list of ListCalculatedAttributeDefinitionItem{CalculatedAttributeName, DisplayName, Description, CreatedAt, LastUpdatedAt, UseHistoricalData, Status, Tags}), NextToken: token @length 1..1024}; MaxResults is maxSize100 @range 1..100). The recording shows a freshly created domain already holding the whole service catalog, listed in CalculatedAttributeName order and running at least through index 51 — every entry carrying its own CalculatedAttributeName, the service's own DisplayName, the service's own Description sentence, CreatedAt/LastUpdatedAt, Status COMPLETED and an empty Tags map. The entries established by this recording and absent from the emulator begin at index 26 and include: `_frequent_page` / "Most frequently visited web page" / "Returns the most frequently visited web page by the customer."; `_frequent_payment_gateway` / "Most used payment gateway" / "Returns the most used payment gateway by the customer."; `_frequent_search_query` / "Most frequent search query" / "Returns the most frequent search query of the customer."; `_last_agent_id` / "Last agent identifier" / "Returns identifier of the last agent customer connected with."; `_last_channel` / "Last channel" / "Returns customer's last communication channel. Channels include voice, chat, task."; `_last_error_faced` / "Last error faced" / "Returns the last error faced by the customer."; and the remaining entries through index 51. Because every service-provided name begins with '_' and a caller-created name matching the modelled pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$ sorts after them, AWS reports a caller's own definition at the END of the listing, after the whole standard catalog.

Emulator: the catalog constant STANDARD_CATALOG holds exactly 26 entries, the last being `_frequent_item_title`, so the listing carries only 26 service-provided items and the caller-created definition lands at index 26 where AWS carries `_frequent_page`; indices 27..51 are absent altogether. Every definition past `_frequent_item_title` therefore does not exist in any domain — GetCalculatedAttributeDefinition for one of those names is a 404 where AWS serves it, and a CreateCalculatedAttributeDefinition using one of those names is accepted where AWS refuses it as already provisioned (the emulator's own duplicate-name rule answers 400 BadRequestException "Calculated attribute definition with name <CalculatedAttributeName> already exists" for names it does hold, with the name taken from the request). Note the two earlier faults on this same step are no longer reproducing: _cases_closed_status_count / _cases_count now carry their Description, and no spurious NextToken is emitted — the short catalog is what remains.

Why: a client enumerating what a fresh domain provides sees 26 of the ~52 definitions AWS provisions, so attribute pickers and dashboards render a partial catalog, and any code that resolves a standard attribute by name (for example `_last_channel` or `_frequent_search_query`) fails against the emulator while working on AWS. A client reconciling desired against actual state also mis-reads a provisioned standard name as free and tries to create it.

Fix: the service-provided catalog in this crate's state — the STANDARD_CATALOG table in the customer-profiles crate's state module — must be extended with the entries this recording establishes, each carrying the service's own DisplayName and Description verbatim and kept in CalculatedAttributeName order so the listing cursor stays resumable; the module's own docs state that a further observation of ListCalculatedAttributeDefinitions for a fresh domain is exactly what extends the table.

Related open issues that do NOT cover this: 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md (its Cause 1 described the catalog ending at `_cases_count` with two missing Descriptions, and its Cause 2 the 20-item page cap — both behaviors have since changed; the replay reports this step as unowned) and 20261224T112955Z-customer-profiles-listcalculatedattributedefinitions-hides-caller-created-definitions-behind.md (the behavioral page-cap issue). Neither owns the entries past `_frequent_item_title`.

Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, ListCalculatedAttributeDefinitions; HTTP 200 expected and 200 actual, so the divergence is entirely in $.Items:
  $.Items[26].CalculatedAttributeName: expected '_frequent_page', got the caller-created definition's name (a per-run generated value, so only its position is the finding)
  $.Items[26].DisplayName: expected 'Most frequently visited web page', got the caller-created definition's label
  $.Items[26].Description: expected 'Returns the most frequently visited web page by the customer.', got None
  $.Items[27]: expected {'CalculatedAttributeName': '_frequent_payment_gateway', 'DisplayName': 'Most used payment gateway', 'Description': 'Returns the most used payment gateway by the customer.', 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt shaped}, got None
  $.Items[28]: expected {'CalculatedAttributeName': '_frequent_search_query', 'DisplayName': 'Most frequent search query', 'Description': 'Returns the most frequent search query of the customer.', ...}, got None
  $.Items[29]: expected {'CalculatedAttributeName': '_last_agent_id', 'DisplayName': 'Last agent identifier', 'Description': 'Returns identifier of the last agent customer connected with.', ...}, got None
  $.Items[30]: expected {'CalculatedAttributeName': '_last_channel', 'DisplayName': 'Last channel', 'Description': "Returns customer's last communication channel. Channels include voice, chat, task.", ...}, got None
  $.Items[31]: expected {'CalculatedAttributeName': '_last_error_faced', 'DisplayName': 'Last error faced', 'Description': 'Returns the last error faced by the customer.', ...}, got None
  $.Items[32] .. $.Items[51]: expected further catalog entries, got None (the emulator's list ends at index 26)

Emulator source: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/standard_calculated_attributes.rs — STANDARD_CATALOG's last entry is `_frequent_item_title` (26 entries total; see the label/sentence table around lines 631-740), and the module header states outright that "the observed listing is LONGER than this catalog".

Expected (AWS): one listing containing the whole service-provided catalog in CalculatedAttributeName order through index 51, each entry with the service's DisplayName, its Description sentence, Status COMPLETED and Tags {}, followed by the caller-created definition.
Actual (emulator): 26 service-provided entries ending at `_frequent_item_title`, then the caller-created definition; indices 27..51 absent.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5: CreateDomain, create one calculated attribute definition, then GET /domains/{DomainName}/calculated-attributes with no MaxResults.
3. Observe Items holds 26 `_`-prefixed service-provided definitions ending at `_frequent_item_title`, with the caller-created definition at index 26. AWS's listing carries `_frequent_page` at index 26 and continues through index 51 before the caller-created definition.
4. Equivalently, call GetCalculatedAttributeDefinition(DomainName=<domain>, CalculatedAttributeName='_last_channel') on a fresh domain: the emulator answers 404 ResourceNotFoundException where AWS serves the provisioned definition.
