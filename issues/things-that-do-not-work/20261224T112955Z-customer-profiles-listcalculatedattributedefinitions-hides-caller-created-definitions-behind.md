Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.duplicate-calculated-attribute-name-rejected customer-profiles.concurrent-calculated-attribute-creation-exactly-one-wins
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.duplicate-calculated-attribute-name-rejected|run#18|AssertionError|assert len(matches) == 1, f"expected exactly 1 definition named {attr_name}, found {len(matches)}: {listed}"
Issue-Key: customer-profiles.concurrent-calculated-attribute-creation-exactly-one-wins|run#24|AssertionError|assert len(matches) == 1, f"expected exactly one persisted definition named {attr_name!r}, got: {matches}"
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: b4485087b595096ed2c27597e427ba763548dfb5

# customer-profiles ListCalculatedAttributeDefinitions hides caller-created definitions behind a 20-item default page

> _Note: this issue was identified against the code base at commit `b4485087b595096ed2c27597e427ba763548dfb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Cause 1 of 1: ListCalculatedAttributeDefinitions, called with no MaxResults on a domain in which the caller has just created a calculated attribute definition, answers 200 with a page that contains only the service-provided (`_`-prefixed) catalog entries and does NOT contain the caller's own definition, so a client cannot list back a definition the service itself confirms exists.

AWS: Smithy: ListCalculatedAttributeDefinitions -> GET /domains/{DomainName}/calculated-attributes, 200, output {Items: CalculatedAttributeDefinitionsList, NextToken: token len 1..1024}; MaxResults is maxSize100 range 1..100 and the model documents NO default ("The maximum number of calculated attribute definitions returned per page"); NextToken is "The pagination token from the previous call". Recorded behavior only for the default page size: with no MaxResults, AWS returns every definition the domain holds in ONE page — the caller-created definition included — and omits NextToken. CreateCalculatedAttributeDefinition (POST /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}, 200) is what makes that definition exist in the domain, and the emulator itself proves it stored it: a second create of the same name is correctly refused 400 BadRequestException with the message whose fixed text is "Calculated attribute definition with name " + <CalculatedAttributeName from the request> + " already exists". So the defect is in the reader, not the writer.

Emulator: the handler builds its page with crate::state::paginate(listed, input.next_token, input.max_results), and paginate falls back to DEFAULT_PAGE_SIZE = 20 whenever MaxResults is absent. Definitions are iterated in CalculatedAttributeName order and every service-provided name begins with '_', which sorts before any caller name matching the modeled pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$, so a caller's definition is always pushed past the 20-item cut. Replay shows ListCalculatedAttributeDefinitions(DomainName=<domain>)["Items"] containing only `_asset_first_occurrence`, `_asset_last_occurrence`, `_assets_count`, `_assets_name_first_occurrence`, ... with ZERO entries whose CalculatedAttributeName equals the name just created (checks asserted exactly one and found none), and the emulator sets NextToken to the deferred name where AWS returns none.

Why: the first thing a client does after CreateCalculatedAttributeDefinition — list the definitions back, or reconcile desired vs. actual state — never finds the definition it just created. A client that treats an absent NextToken as "last page" (the modeled contract) is additionally misled: here NextToken is present when AWS returns none, and a single-page client's result is silently incomplete. Create/list round-trips, idempotent reconcilers and "exactly one definition persisted" invariants all break against the emulator while working on AWS.

Fix: the pagination default this reader consumes — the MaxResults fallback applied by crate::state::paginate as called from the ListCalculatedAttributeDefinitions handler. When the request carries no MaxResults the listing must return the whole set the domain holds (service-provided plus caller-created), and NextToken must stay absent when nothing was withheld.

Note: the open issue 20261224T024112Z-customer-profiles-calculated-attribute-listings-diverge-short-standard.md describes the same page-cap behavior from the WIRE corpus (its Cause 2). This issue is grounded in two BEHAVIORAL checks the suite reports as failing and NOT marked owned by it, and is filed so those checks are carried by a work item; closing them together with that issue's Cause 2 is expected.

Traces: customer-profiles.duplicate-calculated-attribute-name-rejected, customer-profiles.concurrent-calculated-attribute-creation-exactly-one-wins.

## Evidence
Check customer-profiles.duplicate-calculated-attribute-name-rejected (mismatch):
  The duplicate-name rejection itself PASSED — the second CreateCalculatedAttributeDefinition returned 400 BadRequestException with message "Calculated attribute definition with name <attr_name> already exists" as AWS words it, proving the definition is stored.
  Then: assert len(matches) == 1 over ListCalculatedAttributeDefinitions(DomainName=<domain>)["Items"]
  AssertionError: expected exactly 1 definition named s2r_cp_calc_3994f86803ae, found 0: [{'CalculatedAttributeName': '_asset_first_occurrence', ...}, {'CalculatedAttributeName': '_asset_last_occurrence', ...}, {'CalculatedAttributeName': '_assets_count', ...}, {'CalculatedAttributeName': '_assets_name_first_occurrence', ...}, ...]  — the page holds only `_`-prefixed service-provided entries; the created name (which the run generates, so the literal value is per-run) is absent.

Check customer-profiles.concurrent-calculated-attribute-creation-exactly-one-wins (mismatch):
  The race semantics PASSED — exactly 1 of 6 concurrent creates succeeded and the other 5 were refused 400 BadRequestException with "Calculated attribute definition with name <attr_name> already exists".
  Then: matches = [i for i in ListCalculatedAttributeDefinitions(DomainName=<domain>)["Items"] if i["CalculatedAttributeName"] == attr_name]
  AssertionError: expected exactly one persisted definition named 's2r_cp_race_cd4f53ab4812', got: []  — the winner's definition is not in the returned page.

Emulator source: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_calculated_attribute_definitions.rs:181 calls crate::state::paginate(listed, input.next_token.as_deref(), input.max_results); paginate in src/state.rs applies DEFAULT_PAGE_SIZE = 20 when max_results is None.

Expected (AWS): one page containing every definition the domain holds, including the caller-created one, and no NextToken.
Actual (emulator): first 20 `_`-prefixed service-provided definitions only, with NextToken set to the deferred caller definition's name.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a customer-profiles client at it.
2. CreateDomain(DomainName=<domain>, DefaultExpirationDays=30) and PutProfileObjectType(DomainName=<domain>, ObjectTypeName='Orders', Fields={'Amount': {ContentType: NUMBER, Source: '_source.amount', Target: '_profile.Attributes.amount'}}, Keys={'uniqueKey': [{StandardIdentifiers: ['PROFILE','UNIQUE'], FieldNames: ['Amount']}]}).
3. CreateCalculatedAttributeDefinition(DomainName=<domain>, CalculatedAttributeName=<name>, AttributeDetails={'Attributes': [{'Name': 'Amount'}], 'Expression': '{Orders.Amount}'}, Statistic='SUM') — succeeds with 200.
4. Call ListCalculatedAttributeDefinitions(DomainName=<domain>) with NO MaxResults. Observe Items holds 20 `_`-prefixed service-provided definitions and NextToken = <name>; <name> itself is absent. AWS returns <name> in the single page with no NextToken.
5. Equivalently, replay behavioral checks customer-profiles.duplicate-calculated-attribute-name-rejected and customer-profiles.concurrent-calculated-attribute-creation-exactly-one-wins.
