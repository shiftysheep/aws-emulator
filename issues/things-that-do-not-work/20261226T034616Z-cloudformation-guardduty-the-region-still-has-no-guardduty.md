Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__guardduty.deploy-custom-detection-rule-association-dry-run-reads-back-and-stack-delete-removes-it cloudformation__guardduty.deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete cloudformation__guardduty.deploy-guardduty-filter-description-with-comma-rejected cloudformation__guardduty.deploy-guardduty-threatintelset-read-back-update-in-place-then-stack-delete cloudformation__guardduty.deploy-guardduty-threatintelset-unsupported-format-rejected cloudformation__guardduty.deploy-guardduty-trustedentityset-read-back-relocate-then-stack-delete cloudformation__guardduty.deploy-publishing-destination-exports-to-own-bucket-and-stack-delete-removes-it cloudformation__guardduty.deploy-threat-entity-set-reads-back-through-guardduty-and-stack-delete-removes-it cloudformation__guardduty.deploy-threat-entity-set-with-unsupported-format-rejected
Issue-Key: cloudformation__guardduty.deploy-custom-detection-rule-association-dry-run-reads-back-and-stack-delete-removes-it|_free_rule#3|AssertionError|assert len(detectors) == 1, f"expected one GuardDuty detector, found {len(detectors)}"
Issue-Key: cloudformation__guardduty.deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete|_the_detector#3|AssertionError|assert len(detectors) == 1, (
Issue-Key: cloudformation__guardduty.deploy-guardduty-filter-description-with-comma-rejected|_single_detector#3|AssertionError|assert len(found) == 1, (
Issue-Key: cloudformation__guardduty.deploy-guardduty-threatintelset-read-back-update-in-place-then-stack-delete|_only_detector#4|AssertionError|assert len(ids) == 1, (
Issue-Key: cloudformation__guardduty.deploy-guardduty-threatintelset-unsupported-format-rejected|_detector#4|AssertionError|assert len(ids) == 1, (
Issue-Key: cloudformation__guardduty.deploy-guardduty-trustedentityset-read-back-relocate-then-stack-delete|_detector_id#4|AssertionError|assert len(found) == 1, (
Issue-Key: cloudformation__guardduty.deploy-publishing-destination-exports-to-own-bucket-and-stack-delete-removes-it|_detector#5|AssertionError|assert len(ids) == 1, f"expected one GuardDuty detector in the Region, found {len(ids)}"
Issue-Key: cloudformation__guardduty.deploy-threat-entity-set-reads-back-through-guardduty-and-stack-delete-removes-it|_region_detector#4|AssertionError|assert len(ids) == 1, f"expected one GuardDuty detector in the Region, found {len(ids)}"
Issue-Key: cloudformation__guardduty.deploy-threat-entity-set-with-unsupported-format-rejected|_only_detector#4|AssertionError|assert len(ids) == 1, f"expected one GuardDuty detector in the Region, found {len(ids)}"
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: e80225174aab21d507e5698ad8a796d40f1500af

# cloudformation__guardduty: the Region still has no GuardDuty detector at boot — ListDetectors answers an empty detectorIds, blocking all nine AWS::GuardDuty::* stack checks before they deploy (1 cause)

> _Note: this issue was identified against the code base at commit `e80225174aab21d507e5698ad8a796d40f1500af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDetectors

## Description
Cause 1 of 1: on a freshly booted emulator GuardDuty answers ListDetectors with an empty detectorIds, so the account/Region singleton detector that every `requires:guardduty-detector` check resolves does not exist, and nine cloudformation__guardduty checks stop at that precondition before they ever call CreateStack. This repeats the cause of the RESOLVED issue 20261216T234410Z-cloudformation-guardduty-the-region-has-no-guardduty-detector.md, which claimed exactly this fixed; the behaviour is back (the call is not refused — it answers 200 with zero ids — so this is a regression of that fix, not a refusal left behind by it). It is also NOT covered by the open issue 20261225T201441Z-cloudformation-guardduty-stacks-declaring-aws-guardduty-filter-aws.md: that issue grades what happens AFTER such a stack reaches CREATE_COMPLETE and was filed from a run in which ListDetectors did return one id; today these checks never get that far. The two remaining failures of this service heading (AWS::GuardDuty::MalwareProtectionPlan) are already filed as 20261209T081705Z and are not part of this issue.

AWS: a detector is the account's single GuardDuty resource per Region ("you can have only one detector per account per Region"), and in an account with GuardDuty enabled — the recorded environment — ListDetectors answers HTTP 200 with detectorIds carrying exactly one id, which every AWS::GuardDuty::Filter / ::ThreatIntelSet / ::TrustedEntitySet / ::ThreatEntitySet / ::CustomDetectionRuleAssociation / ::PublishingDestination template is deployed against. Smithy (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): ListDetectors -> GET /detector, success 200, output member DetectorIds (jsonName detectorIds, @required, @length min 0 max 50), paginated {inputToken NextToken, outputToken NextToken, items DetectorIds, pageSize MaxResults}; errors BadRequestException (400), InternalServerErrorException (500). The model cannot state that an account HAS a detector, so the one-detector-per-Region precondition is recorded behavior only: the recorded account answers ListDetectors with exactly one id and all nine checks are written against that id.

Emulator: ListDetectors answers 200 with detectorIds = [] from boot, on every call, until some caller's own CreateDetector (POST /detector) creates one. The handler reports the Region's stored ids and nothing seeds them; its own comment states the rule it implements — "the detectors a `CreateDetector` enabled this Region's GuardDuty with, and none before one did". The guardduty-only checks that carry the same account-singleton tag pass because they call CreateDetector when the listing comes back empty (`_get_or_create_detector`); these nine read the Region's detector and assert there is exactly one, so they stop with "ListDetectors returned 0 detectors" / "expected one GuardDuty detector, found 0".

Why: a client that discovers its detector the documented way — ListDetectors, then use detectorIds[0] — finds nothing in a Region where GuardDuty is enabled, and every GuardDuty resource that must be addressed under a detector id becomes unreachable, including every CloudFormation template whose DetectorId property is filled from that lookup. The whole AWS::GuardDuty::* CloudFormation surface is unexercisable even though the per-resource handlers exist, and the genuine fidelity defects behind it (the open Filter/ThreatIntelSet issue) cannot be re-graded.

Fix: the GuardDuty service's initial state — the account's single enabled detector for each served Region must be present when the emulator boots (the state module / engine bootstrap of services/service-com-amazonaws-guardduty-guarddutyapiservice), so ListDetectors reports it and every detector-scoped operation resolves it; the listing handler itself is already correct over whatever state holds. Hypothesis: the nine checks' `requires:guardduty-detector` tag names exactly that seeded singleton; neither the Smithy model nor any recording states how it comes to exist, only that it does.

Traces: the nine failing cloudformation__guardduty check ids in trace_ids; source citations services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/list_detectors.rs:152-156 (reports state.detector_ids_in(&region) with the comment above).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: cloudformation__guardduty 0/11 (0%), 11 failed (2 of them owned by the MalwareProtectionPlan issue).

Expected (recorded AWS): ListDetectors -> HTTP 200, detectorIds = [<the Region's one detector id>].
Actual (emulator): HTTP 200, detectorIds = [] — zero ids, from boot, before and independent of any CreateStack.

Per check, the assertion each one dies on:
- deploy-custom-detection-rule-association-dry-run-reads-back-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector, found 0` (helper _free_rule, after paginate(gd, "list_detectors", "DetectorIds")).
- deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete: `AssertionError: ListDetectors returned 0 detectors; this check runs under the account's single detector (requires:guardduty-detector)` (helper _the_detector).
- deploy-guardduty-filter-description-with-comma-rejected: `AssertionError: expected the Region's one GuardDuty detector (requires:guardduty-detector), ListDetectors returned 0` (helper _single_detector).
- deploy-guardduty-threatintelset-read-back-update-in-place-then-stack-delete: `AssertionError: expected exactly one GuardDuty detector in the Region (requires:guardduty-detector), found 0` (helper _only_detector).
- deploy-guardduty-threatintelset-unsupported-format-rejected: `AssertionError: needs exactly one GuardDuty detector (requires:guardduty-detector), found 0` (helper _detector).
- deploy-guardduty-trustedentityset-read-back-relocate-then-stack-delete: `AssertionError: this check needs the Region's single GuardDuty detector (requires:guardduty-detector); ListDetectors returned 0` (helper _detector_id).
- deploy-publishing-destination-exports-to-own-bucket-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector in the Region, found 0` (helper _detector).
- deploy-threat-entity-set-reads-back-through-guardduty-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector in the Region, found 0` (helper _region_detector).
- deploy-threat-entity-set-with-unsupported-format-rejected: `AssertionError: expected one GuardDuty detector in the Region, found 0` (helper _only_detector).

Model evidence: smithy_query(query="operation", operation="ListDetectors") -> GET /detector, 200, output DetectorIds (jsonName detectorIds, required, length 0..50), paginated by NextToken; CreateDetector -> POST /detector with Enable @required.
Source evidence: src/ops/list_detectors.rs:156 returns state.detector_ids_in(&region); the comment at :152-155 states a detector exists only once a caller's CreateDetector made one, i.e. no boot-time seed.
Regression evidence: the resolved issue 20261216T234410Z-cloudformation-guardduty-the-region-has-no-guardduty-detector.md carries the identical nine replay keys and the identical "found 0" assertions.

## Steps to Reproduce
1. git_clone() and build/boot the emulator from the checkout.
2. Without creating anything, call GuardDuty ListDetectors (GET /detector) in the Region the suite uses: `aws guardduty list-detectors`. Observe HTTP 200 with detectorIds = []. On the recorded AWS account the same call returns exactly one detector id.
3. Replay any of the nine checks in trace_ids, e.g. cloudformation__guardduty.deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete: it resolves the account's single detector before building its template and stops with "ListDetectors returned 0 detectors" without ever calling CreateStack.
4. Confirm a fix by re-replaying all nine check ids in trace_ids: each must find exactly one detector id from a cold boot (no CreateDetector call of its own) and go on to deploy, read back and delete its stack.
