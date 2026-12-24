Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-cluster-group-create-modify-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-cluster-group-create-modify-delete rds-cluster-group-automated-backup-members-at-restore-time rds-cluster-group-retained-automated-backup-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DeleteDBClusterGroup|4xx->2xx|$.ErrorResponse
Issue-Key: rds|DeleteDBClusterGroup|4xx->2xx|status
Issue-Key: rds|DescribeDBClusterGroups|2xx->4xx|$
Issue-Key: rds|DescribeDBClusterGroups|2xx->4xx|$.DescribeDBClusterGroupsResponse
Issue-Key: rds|DescribeDBClusterGroups|2xx->4xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.Status
Issue-Key: rds|DescribeDBClusterGroups|2xx->4xx|status
Issue-Key: rds|DeleteDBClusterGroup|2xx->4xx|$.DeleteDBClusterGroupResponse
Issue-Key: rds|DeleteDBClusterGroup|2xx->4xx|status
Issue-Key: rds|DescribeDBClusterGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBClusterGroupAutomatedBackups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteDBClusterGroupAutomatedBackup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteDBClusterGroupAutomatedBackup|2xx->2xx|$.DeleteDBClusterGroupAutomatedBackupResponse.DeleteDBClusterGroupAutomatedBackupResult.DBClusterGroupAutomatedBackup.RestoreWindow
Issue-Key: rds|DeleteDBClusterGroup|2xx->2xx|$.DeleteDBClusterGroupResponse.DeleteDBClusterGroupResult.DBClusterGroup.PreferredMaintenanceWindow
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: a9f8bb26b8d10bece3ac90469cb065d36ae16c12

# rds DB cluster group teardown ignores deletion protection and the group's not-found/automated-backup refusals are emulator-worded (8 causes)

> _Note: this issue was identified against the code base at commit `a9f8bb26b8d10bece3ac90469cb065d36ae16c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDBClusterGroup

## Description
The emulator's DB cluster group surface diverges from AWS in EIGHT distinct ways across the delete path, the group's not-found refusals, the automated-backup refusals and the delete envelope. This bundle carries EIGHT causes (Cause 1 of 8 .. Cause 8 of 8); all eight must be closed before the issue is submitted, and each names its own fixture and step.

The nearest open issue, 20261223T082857Z-rds-db-cluster-group-create-modify-describe-diverge.md, covers CreateDBClusterGroup / ModifyDBClusterGroup / DescribeDBClusterGroups (window case on the CREATE envelope, missing restorable times, unpersisted modify settings, deleted group still answering 200, duplicate-identifier wording). None of the eight causes below is carried by that issue's replay keys: the replay reports every cluster here with no owning issue and no stub block. Where a cause is the same fault class as one of that issue's causes on a different envelope, it is called out below.

Cause 1 of 8: DeleteDBClusterGroup deletes a group that has deletion protection enabled instead of refusing it.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): DeleteDBClusterGroup declares error InvalidDBClusterGroupStateFault, errorKind client, httpError 400, awsQueryError code 'InvalidDBClusterGroupState' with httpResponseCode 400. The recorded response for a delete addressed to a group whose DeletionProtection is true is HTTP 400 with ErrorResponse.Error.Type 'Sender', Error.Code 'InvalidDBClusterGroupState' and Error.Message "Aurora can't delete cluster group with deletion protection enabled." -- that sentence is entirely fixed text; it interpolates nothing from the request or from state.
Emulator: answers HTTP 200 with a DeleteDBClusterGroupResponse and no ErrorResponse, i.e. it performs the deletion. (The companion open issue above reports that ModifyDBClusterGroup never persists DeletionProtection, so the guard may be reading a stale 'false'; even so, the refusal itself is this handler's and must exist.)
Why: a protected DB cluster group is destroyed by a call AWS rejects. Deletion protection is the last line of defence against accidental teardown, so a client or IaC run that relies on it loses the group and its members -- a data-loss exposure, not a cosmetic one.
Fix: the DeleteDBClusterGroup handler's validation in the rds service crate must raise InvalidDBClusterGroupStateFault (400, code InvalidDBClusterGroupState) with AWS's sentence when the stored group's DeletionProtection is set, before any state mutation.
Traces: rds-db-cluster-group-create-modify-delete#task#6.

Cause 2 of 8: after that unrefused delete, DescribeDBClusterGroups answers 404 for a group that must still exist, and the fixture's poll never converges.
AWS: Smithy: DescribeDBClusterGroups is readonly and returns DBClusterGroups; DBClusterGroupNotFoundFault (client, httpError 404, awsQueryError code DBClusterGroupNotFound / 404) is raised only for an identifier the service does not hold. The recording shows HTTP 200 with the DBClusterGroup element in Status 'available', carrying DBClusterGroupArn, DBClusterGroupResourceId, the preferred backup and maintenance windows, BackupRetentionPeriod, CopyTagsToSnapshot and the restorable-time bounds.
Emulator: answers HTTP 404 with Error.Code 'DBClusterGroupNotFound' and message 'DBClusterGroup <identifier> not found.' for the whole poll, which gives up at the 180s cap.
Why: the group was removed by Cause 1, so every later read of the lifecycle is wrong and a client waiting for the group to become available hangs for the full poll budget and then fails. Nothing downstream of a protected delete can be exercised.
Fix: same component as Cause 1 (the DeleteDBClusterGroup handler must not mutate state when the delete is refused); the DescribeDBClusterGroups read path must keep answering 200 for a group that still exists.
Traces: rds-db-cluster-group-create-modify-delete#task#8.

Cause 3 of 8: the subsequent legitimate DeleteDBClusterGroup answers 404 instead of the 'deleting' envelope.
AWS: Smithy: DeleteDBClusterGroup returns DeleteDBClusterGroupResult containing the DBClusterGroup. The recording shows HTTP 200 with the group echoed back in Status 'deleting' (identifier, DBClusterGroupArn, DBClusterGroupResourceId, windows, BackupRetentionPeriod, CopyTagsToSnapshot, TagList, Engine).
Emulator: answers HTTP 404 (the group is already gone, per Cause 1), so no DeleteDBClusterGroupResponse is produced at all.
Why: a client cannot observe the normal teardown transition -- the deleting envelope is what tells it the request was accepted and which resource is going away.
Fix: same component as Cause 1; once the protected delete is correctly refused, the later unprotected delete must return the group with Status 'deleting'.
Traces: rds-db-cluster-group-create-modify-delete#task#9.

Cause 4 of 8: the DescribeDBClusterGroups not-found refusal is worded by the emulator, not by AWS.
AWS: Smithy: DescribeDBClusterGroups declares DBClusterGroupNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBClusterGroupNotFound' / 404. The recorded Error.Message for that class is "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region." -- the whole sentence is fixed text and names no identifier.
Emulator: returns the correct 404 and the correct code but the hand-written sentence 'DBClusterGroup <identifier> not found.', which both drops AWS's remediation clause and injects the requested identifier that AWS's wording does not carry.
Why: refusal text is a requirement: log scrapers, error-to-user mapping and test assertions match on it. A client that distinguishes 'not found' from 'not yet available' by the sentence, or an operator reading emulator logs as if they were AWS's, is misled.
Fix: the DescribeDBClusterGroups not-found path in the rds service crate must emit AWS's fixed sentence for DBClusterGroupNotFoundFault. (The open issue 20261223T082857Z covers only the earlier failure on this step, where the emulator answered 200 instead of 404; the status is now right and only the message diverges, which that issue's keys do not carry.)
Traces: rds-cluster-group-automated-backup-members-at-restore-time#task#9 (also rds-cluster-group-retained-automated-backup-delete#task#5, rds-db-cluster-group-create-modify-delete#task#10).

Cause 5 of 8: the DescribeDBClusterGroupAutomatedBackups not-found refusal is worded by the emulator, not by AWS.
AWS: Smithy: DescribeDBClusterGroupAutomatedBackups declares DBClusterGroupAutomatedBackupNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBClusterGroupAutomatedBackupNotFound' / 404. The recorded Error.Message for that class is "Aurora can't find the specified auto backup for cluster group. Verify that the resource exists and is available in your account." -- entirely fixed text, interpolating nothing.
Emulator: answers 404 with "The specified automated backup of the DB cluster group wasn't found. Verify that the DB cluster group identifier or resource ID is correct." -- a locally composed sentence.
Why: as Cause 4 -- a consumer keyed on AWS's wording for a missing retained backup does not recognise the refusal.
Fix: the DescribeDBClusterGroupAutomatedBackups not-found path in the rds service crate must emit AWS's sentence; it should come from the one place the crate words DBClusterGroupAutomatedBackupNotFoundFault so Cause 6 cannot drift from it.
Traces: rds-cluster-group-retained-automated-backup-delete#task#8.

Cause 6 of 8: DeleteDBClusterGroupAutomatedBackup's not-found refusal carries the same emulator wording.
AWS: Smithy: DeleteDBClusterGroupAutomatedBackup declares the same DBClusterGroupAutomatedBackupNotFoundFault (client, httpError 404, awsQueryError code DBClusterGroupAutomatedBackupNotFound / 404). The recording shows the same fixed sentence as Cause 5: "Aurora can't find the specified auto backup for cluster group. Verify that the resource exists and is available in your account."
Emulator: answers 404 with "The specified automated backup of the DB cluster group wasn't found. Verify that the DB cluster group identifier or resource ID is correct."
Why: a client deleting an already-deleted retained backup (a normal idempotent cleanup) gets a sentence it cannot match against AWS's.
Fix: same single home for the DBClusterGroupAutomatedBackupNotFoundFault message in the rds service crate, used by both the describe and the delete handler.
Traces: rds-cluster-group-retained-automated-backup-delete#task#9.

Cause 7 of 8: DeleteDBClusterGroupAutomatedBackup returns an empty RestoreWindow.
AWS: Smithy: DBClusterGroupAutomatedBackup.RestoreWindow targets RestoreWindow, documented as 'The earliest and latest times to which you can restore the DB cluster group from these automated backups', a structure of EarliestTime and LatestTime, both TStamp. The recording carries both members on the delete envelope of a retained backup (asserted as shaped timestamps, not literals).
Emulator: serialises RestoreWindow as an empty element (''), so neither EarliestTime nor LatestTime is present, with status 200.
Why: point-in-time restore from the retained backup is unusable -- a client cannot choose a valid restore time or even tell whether the backup is restorable, and code that reads LatestTime to decide whether a backup has caught up gets nothing.
Fix: the DeleteDBClusterGroupAutomatedBackup response builder / the automated-backup record in the rds service crate must derive and emit RestoreWindow.EarliestTime and RestoreWindow.LatestTime from the backup's retained window.
Traces: rds-cluster-group-retained-automated-backup-delete#task#7.

Cause 8 of 8: the DeleteDBClusterGroup envelope lowercases PreferredMaintenanceWindow.
AWS: recorded behavior only -- Smithy: DBClusterGroup.PreferredMaintenanceWindow is a plain String ('The weekly time range during which system maintenance can occur, in Universal Coordinated Time (UTC)'); the model states no case normalization. The recording shows the window echoed in the ddd:hh24:mi-ddd:hh24:mi form with the day abbreviations capitalized exactly as supplied at create time ('Sun:10:00-Sun:10:30').
Emulator: the delete response reports the window with the day abbreviations folded to lower case ('sun:10:00-sun:10:30'), status 200.
Why: a client that diffs desired against actual state (Terraform/CloudFormation drift detection) or round-trips the group's configuration sees a permanent difference and re-applies a change that is already in effect.
Fix: the DBClusterGroup state record in the rds service crate must store the maintenance window as supplied rather than case-folding it, so every envelope that echoes it -- create, modify, describe AND delete -- reports the stored form. The open issue 20261223T082857Z reports this same fault on the CREATE and DESCRIBE envelopes; this cause is the DELETE envelope, which that issue's keys do not carry, so fixing only the create path leaves this step diverging.
Traces: rds-cluster-group-automated-backup-members-at-restore-time#task#8 (also rds-cluster-group-retained-automated-backup-delete#task#4).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 1545 steps total, 1321 passed, score 85.5%, 42 divergence clusters. Eight of them are the clusters below -- all service=rds, verdict=mismatch, stub_path empty, owned_by empty (no open issue carries their replay keys).

1) DeleteDBClusterGroup, expected 400 / actual 200, fixture rds-db-cluster-group-create-modify-delete#task#6:
   status: expected 400, got 200
   $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidDBClusterGroupState', 'Message': "Aurora can't delete cluster group with deletion protection enabled."}, 'RequestId': '<shaped-not-asserted>'}, got None)

2) DescribeDBClusterGroups, expected 200 / actual 404, fixture rds-db-cluster-group-create-modify-delete#task#8:
   status: expected 200, got 404; $: poll capped at 180s
   expected a DescribeDBClusterGroupsResponse with DBClusterGroup Status 'available' (plus EarliestRestorableTime / LatestRestorableTime); got {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'DBClusterGroupNotFound', 'Message': 'DBClusterGroup <identifier> not found.'}}}

3) DeleteDBClusterGroup, expected 200 / actual 404, fixture rds-db-cluster-group-create-modify-delete#task#9:
   status: expected 200, got 404
   $.DeleteDBClusterGroupResponse: missing (expected the DBClusterGroup envelope with Status 'deleting', got None)

4) DescribeDBClusterGroups, expected 404 / actual 404, fixture rds-cluster-group-automated-backup-members-at-restore-time#task#9 (3 affected steps: also rds-cluster-group-retained-automated-backup-delete#task#5, rds-db-cluster-group-create-modify-delete#task#10):
   $.ErrorResponse.Error.Message: value_mismatch (expected "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region.", got 'DBClusterGroup <identifier> not found.')

5) DescribeDBClusterGroupAutomatedBackups, expected 404 / actual 404, fixture rds-cluster-group-retained-automated-backup-delete#task#8:
   $.ErrorResponse.Error.Message: value_mismatch (expected "Aurora can't find the specified auto backup for cluster group. Verify that the resource exists and is available in your account.", got "The specified automated backup of the DB cluster group wasn't found. Verify that the DB cluster group identifier or resource ID is correct.")

6) DeleteDBClusterGroupAutomatedBackup, expected 404 / actual 404, fixture rds-cluster-group-retained-automated-backup-delete#task#9:
   $.ErrorResponse.Error.Message: value_mismatch (same expected/actual pair as (5))

7) DeleteDBClusterGroupAutomatedBackup, expected 200 / actual 200, fixture rds-cluster-group-retained-automated-backup-delete#task#7:
   $...DBClusterGroupAutomatedBackup.RestoreWindow: type_mismatch (expected {'EarliestTime': '<shaped-not-asserted>', 'LatestTime': '<shaped-not-asserted>'}, got '')

8) DeleteDBClusterGroup, expected 200 / actual 200, fixture rds-cluster-group-automated-backup-members-at-restore-time#task#8 (2 affected steps: also rds-cluster-group-retained-automated-backup-delete#task#4):
   $...DBClusterGroup.PreferredMaintenanceWindow: value_mismatch (expected 'Sun:10:00-Sun:10:30', got 'sun:10:00-sun:10:30')

Model grounding (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  - DeleteDBClusterGroup: input DBClusterGroupIdentifier (required), DeleteAutomatedBackups; output DBClusterGroup; errors DBClusterGroupNotFoundFault (client, httpError 404, awsQueryError DBClusterGroupNotFound/404) and InvalidDBClusterGroupStateFault (client, httpError 400, awsQueryError InvalidDBClusterGroupState/400).
  - DescribeDBClusterGroups: readonly, paginated; error DBClusterGroupNotFoundFault (client, 404, DBClusterGroupNotFound/404).
  - DescribeDBClusterGroupAutomatedBackups / DeleteDBClusterGroupAutomatedBackup: error DBClusterGroupAutomatedBackupNotFoundFault (client, httpError 404, awsQueryError DBClusterGroupAutomatedBackupNotFound/404); DeleteDBClusterGroupAutomatedBackup additionally InvalidDBClusterGroupAutomatedBackupStateFault (400).
  - DBClusterGroupAutomatedBackup.RestoreWindow -> RestoreWindow { EarliestTime: TStamp, LatestTime: TStamp }.
  - DBClusterGroup.PreferredMaintenanceWindow: plain String (no case constraint) -- the capitalization and the exact refusal sentences are recorded behavior only, so the recordings are the requirement for those.

## Steps to Reproduce
1. git_clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay just the three fixtures named below.
3. Cause 1: fixture rds-db-cluster-group-create-modify-delete, step task#6 -- after ModifyDBClusterGroup has set DeletionProtection=true, call DeleteDBClusterGroup on that group; observe HTTP 200 and the group removed, instead of HTTP 400 ErrorResponse Code 'InvalidDBClusterGroupState' with "Aurora can't delete cluster group with deletion protection enabled."
4. Causes 2 and 3: same fixture, steps task#8 and task#9 -- poll DescribeDBClusterGroups for the group (observe 404 DBClusterGroupNotFound for 180s instead of 200 Status 'available'), then DeleteDBClusterGroup (observe 404 instead of 200 with Status 'deleting').
5. Cause 4: fixture rds-cluster-group-automated-backup-members-at-restore-time, step task#9 -- DescribeDBClusterGroups on a deleted identifier; the status 404 and code DBClusterGroupNotFound are right, but compare Error.Message against "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region."
6. Causes 5 and 6: fixture rds-cluster-group-retained-automated-backup-delete, steps task#8 and task#9 -- DescribeDBClusterGroupAutomatedBackups and DeleteDBClusterGroupAutomatedBackup for an automated backup that is gone; compare Error.Message against "Aurora can't find the specified auto backup for cluster group. Verify that the resource exists and is available in your account."
7. Cause 7: same fixture, step task#7 -- DeleteDBClusterGroupAutomatedBackup on a retained backup; observe RestoreWindow serialised as an empty element instead of carrying EarliestTime and LatestTime.
8. Cause 8: fixture rds-cluster-group-automated-backup-members-at-restore-time, step task#8 -- DeleteDBClusterGroup on a group created with PreferredMaintenanceWindow 'Sun:10:00-Sun:10:30'; observe the delete envelope reports 'sun:10:00-sun:10:30'.
