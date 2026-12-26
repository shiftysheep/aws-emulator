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
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# cloudformation__guardduty: the Region has no GuardDuty detector at boot, so every AWS::GuardDuty::* stack check is blocked before it deploys (1 cause)

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDetectors

## Description
Cause 1 of 1: GuardDuty answers ListDetectors with an empty detectorIds on a freshly booted emulator, so the account/Region singleton detector that every `requires:guardduty-detector` check reads does not exist. Nine cloudformation__guardduty checks never reach their CreateStack: they stop at the precondition that the Region holds exactly one detector (failing check ids below).

AWS: a detector is the account's single GuardDuty resource per Region ("you can have only one detector per account per Region") and the recorded environment has GuardDuty enabled, so ListDetectors answers HTTP 200 with detectorIds carrying exactly one id, and every AWS::GuardDuty::Filter / ::ThreatIntelSet / ::TrustedEntitySet / ::ThreatEntitySet / ::CustomDetectionRuleAssociation / publishing-destination stack is deployed against that id. Smithy: ListDetectors -> GET /detector, output member DetectorIds (jsonName detectorIds) required, @length min 0 max 50, paginated by NextToken; errors BadRequestException (400) and InternalServerErrorException (500). The model cannot state that an account HAS a detector, so the one-detector-per-Region precondition is recorded behavior only: the recorded account answers ListDetectors with one id, and the nine checks are written against that.

Emulator: ListDetectors answers 200 with an empty detectorIds. services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/list_detectors.rs reports `state.detector_ids_in(&region)`, and nothing in the crate's state (ComAmazonawsGuarddutyGuarddutyapiserviceState derives Default, detectors map empty) ever puts the account's enabled detector there: a detector exists only after a caller's own CreateDetector. The guardduty-only checks that carry the same account-singleton tag paper over this by calling CreateDetector when ListDetectors comes back empty, which is why they pass and these nine do not; the nine read the Region's detector and assert there is exactly one.

Why: a client that discovers its detector the documented way — ListDetectors, then use detectorIds[0] — finds nothing on an account where GuardDuty is enabled, and every GuardDuty resource that must be created under a detector id (CloudFormation templates included, since the template's DetectorId property is filled from that lookup) cannot be addressed at all. The whole AWS::GuardDuty::* CloudFormation surface is unexercisable against the emulator even though the per-resource handlers exist.

Fix: the GuardDuty service state's initial contents — the account's single enabled detector per served Region should be present when the emulator boots (the state module / engine bootstrap of services/service-com-amazonaws-guardduty-guarddutyapiservice), so ListDetectors reports it and the detector-scoped operations resolve it. Hypothesis: the nine checks' `requires:guardduty-detector` tag names exactly that seeded singleton; neither the Smithy model nor any recording states how it comes to exist, only that it does.

Traces: the nine failing cloudformation__guardduty checks listed in trace_ids; each stops with "ListDetectors returned 0 detectors" / "expected one GuardDuty detector, found 0". The two remaining failures of this service (the AWS::GuardDuty::MalwareProtectionPlan resource type) are already filed as 20261209T081705Z-cloudformation-guardduty-aws-guardduty-malwareprotectionplan-is-not-a.md and are not part of this issue.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: cloudformation__guardduty 0/11 (0%).

- cloudformation__guardduty.deploy-custom-detection-rule-association-dry-run-reads-back-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector, found 0` (helper _free_rule, after paginate(gd, "list_detectors", "DetectorIds")).
- cloudformation__guardduty.deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete: `AssertionError: ListDetectors returned 0 detectors; this check runs under the account's single detector (requires:guardduty-detector)`.
- cloudformation__guardduty.deploy-guardduty-filter-description-with-comma-rejected: `AssertionError: expected the Region's one GuardDuty detector (requires:guardduty-detector), ListDetectors returned 0`.
- cloudformation__guardduty.deploy-guardduty-threatintelset-read-back-update-in-place-then-stack-delete: `AssertionError: expected exactly one GuardDuty detector in the Region (requires:guardduty-detector), found 0`.
- cloudformation__guardduty.deploy-guardduty-threatintelset-unsupported-format-rejected: `AssertionError: needs exactly one GuardDuty detector (requires:guardduty-detector), found 0`.
- cloudformation__guardduty.deploy-guardduty-trustedentityset-read-back-relocate-then-stack-delete: `AssertionError: this check needs the Region's single GuardDuty detector (requires:guardduty-detector); ListDetectors returned 0`.
- cloudformation__guardduty.deploy-publishing-destination-exports-to-own-bucket-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector in the Region, found 0`.
- cloudformation__guardduty.deploy-threat-entity-set-reads-back-through-guardduty-and-stack-delete-removes-it: `AssertionError: expected one GuardDuty detector in the Region, found 0`.
- cloudformation__guardduty.deploy-threat-entity-set-with-unsupported-format-rejected: `AssertionError: expected one GuardDuty detector in the Region, found 0`.

Expected: ListDetectors -> 200, detectorIds = [<the Region's one detector id>]. Actual: 200 with detectorIds = [] (0 ids), on every call, from boot.

Model evidence: smithy_query(operation="ListDetectors", model_path="services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json") -> GET /detector, output DetectorIds (jsonName detectorIds, required, length 0..50), paginated {inputToken NextToken, items DetectorIds}. Source evidence: src/ops/list_detectors.rs:156 reports state.detector_ids_in(&region); src/state.rs:112-118 — the detector map is populated only by CreateDetector.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. Without creating anything, call guardduty ListDetectors (GET /detector) in the Region the suite uses: observe 200 with detectorIds = [].
3. Replay any of the nine checks in trace_ids, e.g. cloudformation__guardduty.deploy-guardduty-filter-criteria-read-back-redescribe-then-stack-delete: it resolves the account's single detector before building its template and stops with "ListDetectors returned 0 detectors".
4. Confirm a fix by re-replaying all nine check ids in trace_ids: each must find exactly one detector id and go on to deploy, read back and delete its stack.
