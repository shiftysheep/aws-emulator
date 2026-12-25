Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-segment-definition-created-at-as-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-segment-definition-created-at-as-epoch-seconds customer-profiles-segment-definition-list-membership-and-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListSegmentDefinitions|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 2519082a768c685f361b5ff9c5b2e885e7dc84c4

# customer-profiles ListSegmentDefinitions omits Description on the AWS default segment definitions

> _Note: this issue was identified against the code base at commit `2519082a768c685f361b5ff9c5b2e885e7dc84c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSegmentDefinitions

## Description
ListSegmentDefinitions returns the service-managed ("_default_") segment definitions a new Customer Profiles domain is seeded with, but serializes each of them WITHOUT its Description member. This issue bundles 2 net-new divergence clusters of this one root cause; both must be closed before submitting.

Cause 1 of 2: ListSegmentDefinitions omits Description on every seeded default segment definition (fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#4).
AWS: every domain is seeded with AWS-managed segment definitions whose names begin with an underscore, and each is listed with a fixed, service-authored Description together with SegmentDefinitionName, DisplayName, SegmentDefinitionArn, CreatedAt, Tags and SegmentType. The recording shows, for the default definitions: _default_lifetime_value_low -> "Customers whose total order value is at or below the low lifetime value threshold.", _default_lifetime_value_medium -> "Customers whose total order value falls between the high and low lifetime value thresholds.", _default_repeat_caller -> "Customers who have called multiple times.". Smithy: ListSegmentDefinitions output Items targets SegmentDefinitionsList of SegmentDefinitionItem, whose Description member targets sensitiveString1To4000 (@length 1..4000, @sensitive), documented as "The description of the segment definition." The existence and exact text of the seeded catalog's descriptions is recorded behavior only (the model does not enumerate the built-ins). The per-definition description text is FIXED service text, not a value derived from the request; the names and ARNs in a recording vary only by the domain name in the ARN.
Emulator: returns 200 with the right item count, names, display names and ARNs, but Description is absent (None) on $.Items[1], $.Items[2] and $.Items[3] — the three default definitions — while the user-created definition at $.Items[0] is unaffected.
Why: a client enumerating the segment catalogue (a console listing, a picker, or code that shows the description alongside the display name) gets a blank description for every AWS-provided segment and cannot tell the three lifetime-value/repeat-caller defaults apart from their names alone. A client that treats Description as present-for-built-ins will also fail or render empty rows.
Fix: the domain-creation seed data for the default segment definitions plus the ListSegmentDefinitions handler's item serializer — the seeded records must carry their fixed Description and the serializer must emit it.
Traces: customer-profiles-segment-definition-created-at-as-epoch-seconds#task#4.

Cause 2 of 2: the same omission on the membership/delete flow's listing, where it is reported as a whole-item mismatch (fixture customer-profiles-segment-definition-list-membership-and-delete, step task#5; also step task#11 of the same fixture).
AWS: same as Cause 1 — the listing returned after creating a segment definition and listing memberships still contains the three seeded defaults WITH their fixed Descriptions, alongside the fixture's own definition.
Emulator: $.Items[1], $.Items[2] and $.Items[3] match AWS on SegmentDefinitionName, DisplayName, SegmentDefinitionArn, SegmentType and Tags but have no Description key at all, so the comparison reports each entry as missing/extra rather than as a member diff. CreatedAt is not asserted here (per-run value).
Why: identical client impact to Cause 1, and it shows the gap is in the seeded state rather than in one code path: every listing of the domain's segment definitions, whenever taken in the resource's lifecycle, is missing the descriptions.
Fix: same component as Cause 1 (seed data + ListSegmentDefinitions item serialization); closing Cause 1 in the seed data closes this cluster too, but it must be re-replayed to confirm.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#5 (and #task#11).

Not covered by an existing issue: the open issue 20261218T044927Z-customer-profiles-list-and-search-result-sets-diverge.md covers the ListCalculatedAttributeDefinitions and SearchProfiles catalogues, not the segment-definition descriptions, and the resolved issue it cites about ListSegmentDefinitions omitting the defaults entirely is closed — the defaults are now served, just without Description.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, score 88.9%):

1) ListSegmentDefinitions, expected 200 / got 200, fixture customer-profiles-segment-definition-created-at-as-epoch-seconds step task#4:
   $.Items[1].Description: missing (expected 'Customers whose total order value is at or below the low lifetime value threshold.', got None)
   $.Items[2].Description: missing (expected 'Customers whose total order value falls between the high and low lifetime value thresholds.', got None)
   $.Items[3].Description: missing (expected 'Customers who have called multiple times.', got None)

2) ListSegmentDefinitions, expected 200 / got 200, fixture customer-profiles-segment-definition-list-membership-and-delete step task#5 (and task#11):
   $.Items[1]: expected {'SegmentDefinitionName': '_default_lifetime_value_low', 'DisplayName': 'Low lifetime value', 'Description': 'Customers whose total order value is at or below the low lifetime value threshold.', 'SegmentDefinitionArn': 'arn:aws:profile:<region>:<account>:domains/<domain>/segment-definitions/_default_lifetime_value_low', 'CreatedAt': <shaped-not-asserted>, 'Tags': {}, 'SegmentType': 'CLASSIC'}, got the same object with NO 'Description' key.
   $.Items[2]: same, for '_default_lifetime_value_medium' / 'Medium lifetime value' / 'Customers whose total order value falls between the high and low lifetime value thresholds.'
   $.Items[3]: same, for '_default_repeat_caller' / 'Repeat caller' / 'Customers who have called multiple times.'

Status, headers and every other member match; the only divergence is the absent Description. The domain name inside the ARN and CreatedAt are per-run values and are not part of the requirement; the three Description strings are fixed AWS text.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: fixture customer-profiles-segment-definition-created-at-as-epoch-seconds, step task#4 — create a domain, create a segment definition, then GET /domains/{DomainName}/segment-definitions. Inspect $.Items for the entries named _default_lifetime_value_low, _default_lifetime_value_medium and _default_repeat_caller: each is returned without a Description member.
4. Cause 2: fixture customer-profiles-segment-definition-list-membership-and-delete, steps task#5 and task#11 — same GET taken during the membership/delete lifecycle; the three _default_* entries again carry no Description, so each entry mismatches the recorded item as a whole.
5. Expected: each default segment definition carries its fixed AWS Description (see Evidence). Actual: Description absent.
