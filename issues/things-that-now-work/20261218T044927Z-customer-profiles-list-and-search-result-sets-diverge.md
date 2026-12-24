Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds customer-profiles-ccp-traj-duplicate-then-dedupe
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Key: customer-profiles|SearchProfiles|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 3a0e71c2c5937ff3987ce6f4c549e90663f1e306

# customer-profiles list and search result sets diverge in contents and order

> _Note: this issue was identified against the code base at commit `3a0e71c2c5937ff3987ce6f4c549e90663f1e306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Two net-new causes where a 200 response carries the right shape but the wrong result set: a built-in catalog a new domain is seeded with is absent, and a multi-match search returns its items in a different order than AWS. This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2 — ListCalculatedAttributeDefinitions omits the AWS-managed built-in calculated attribute definitions (fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5).
AWS: every Customer Profiles domain is seeded with a catalog of service-managed calculated attribute definitions whose names begin with an underscore (recorded examples: _campaign_email_last_open, _campaign_email_open_count, _campaign_sms_delivered_count, _campaign_sms_last_blocked, _campaign_sms_last_stop_carrier, _case_first_occurrence, _case_last_occurrence, _cases_closed_status_count, _cases_count, and further entries through index 51 of the recorded listing). Each carries CalculatedAttributeName, DisplayName, a fixed Description (e.g. "Returns created date of the customer's first case." for _case_first_occurrence), Status COMPLETED and Tags {}. ListCalculatedAttributeDefinitions returns these alongside any user-created definitions. Smithy: ListCalculatedAttributeDefinitions output Items targets CalculatedAttributeDefinitionsList; the existence of the built-in catalog is recorded behavior only (the model does not enumerate it).
Emulator: returns only the definitions the fixture created itself, so the listing is ~40 entries short; from $.Items[11] onward every index holds a different definition (e.g. $.Items[15].CalculatedAttributeName expected '_campaign_sms_last_stop_carrier', got the user-created definition) and $.Items[16] through $.Items[51] are absent entirely, with Description unset on the entries that are present.
Why: a client enumerating available calculated attributes (a console listing, a selector, or code that resolves a built-in attribute by name before calling GetCalculatedAttributeForProfile) sees none of the service-managed attributes and cannot reference them. This is the same class of defect as the already-open issues 20261215T201121Z-customer-profiles-listprofileobjecttypetemplates-serves-an-incomplete-built-in.md and 20261213T131433Z-customer-profiles-listsegmentdefinitions-omits-aws-default-segment-definitions.md, but on a third catalog those issues do not cover.
Fix: the domain-creation seed data plus the ListCalculatedAttributeDefinitions handler's state read — the built-in definitions must exist in state and be listed with their Description, DisplayName and Status COMPLETED.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

Cause 2 of 2 — SearchProfiles returns multiple matches in a different order than AWS (fixture customer-profiles-ccp-traj-duplicate-then-dedupe, step task#4).
AWS: when two profiles match the same search key, the two Items are returned in a stable, service-determined order; the recording shows the two matching profiles in the opposite order to the emulator's, with the same ProfileIds and identical FoundByItems ([{KeyName: '_account', Values: [<the searched account number>]}]). Recorded behavior only — the model states no ordering for SearchProfiles.Items. Hypothesis: AWS orders multi-match results by an internal profile key rather than by insertion order.
Emulator: returns the same two profiles with the order of $.Items[0] and $.Items[1] swapped relative to the recording (reported as both a missing and an extra entry at each index).
Why: a client that takes $.Items[0] as "the" match after a duplicate-then-dedupe flow (which is exactly what this fixture exercises) picks the other profile and then merges or deletes the wrong one.
Fix: the result ordering in the SearchProfiles handler's state query (apply a deterministic sort matching AWS rather than returning state iteration order).
Traces: customer-profiles-ccp-traj-duplicate-then-dedupe#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator:

1) ListCalculatedAttributeDefinitions, 200 vs 200: $.Items[11..14].Description missing (expected 'Returns the last email open date of the customer.', 'Returns the number of times emails were opened by a customer.', 'Returns the number of times SMS were delivered to a customer.', 'Returns the last SMS blocked date of the customer.', got None); $.Items[15].CalculatedAttributeName expected '_campaign_sms_last_stop_carrier', got a user-created definition name; $.Items[15].DisplayName expected 'Last SMS carrier blocked date', got 'Visits with a last name'; $.Items[16] through $.Items[51] missing entirely (e.g. expected {'CalculatedAttributeName': '_case_first_occurrence', 'Description': "Returns created date of the customer's first case.", 'DisplayName': 'First case created date', 'Status': 'COMPLETED', 'Tags': {}}, got None).

2) SearchProfiles, 200 vs 200: $.Items[0] expected the profile whose ProfileId the recording lists first and $.Items[1] the second, got them swapped (reported as missing at each index plus an extra at $.Items[0]); FoundByItems identical on both. The ProfileIds are per-run values; the divergence is the relative order of the two matches, not the ids.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds step task#5 — create a domain, then GET /domains/{DomainName}/calculated-attributes; the response contains only the definitions the fixture created and none of the underscore-prefixed service-managed ones.
4. Cause 2: customer-profiles-ccp-traj-duplicate-then-dedupe step task#4 — create two profiles sharing one _account key value, then POST /domains/{d}/profiles/search with KeyName _account and that value; compare the order of $.Items[0] and $.Items[1] against the recording.
