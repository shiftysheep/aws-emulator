Issue-Source: trace-sweep-divergence
Issue-Trace: rds-cluster-group-automated-backup-members-at-restore-time
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-cluster-group-automated-backup-members-at-restore-time rds-cluster-group-retained-automated-backup-delete rds-db-cluster-group-create-modify-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBClusterGroup|2xx->2xx|$.CreateDBClusterGroupResponse.CreateDBClusterGroupResult.DBClusterGroup.PreferredMaintenanceWindow
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.EarliestRestorableTime
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.LatestRestorableTime
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.PreferredMaintenanceWindow
Issue-Key: rds|DescribeDBClusterGroups|4xx->2xx|$
Issue-Key: rds|DescribeDBClusterGroups|4xx->2xx|$.ErrorResponse
Issue-Key: rds|DescribeDBClusterGroups|4xx->2xx|status
Issue-Key: rds|CreateDBClusterGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.BackupRetentionPeriod
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.CopyTagsToSnapshot
Issue-Key: rds|DescribeDBClusterGroups|2xx->2xx|$.DescribeDBClusterGroupsResponse.DescribeDBClusterGroupsResult.DBClusterGroups.DBClusterGroup.DeletionProtection
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 0b816a176df30b6c3a6f0c4d2d329beb428a65da

# rds DB cluster group create/modify/describe diverge: maintenance-window case, dropped restorable times, unpersisted modify settings, deleted group still readable

> _Note: this issue was identified against the code base at commit `0b816a176df30b6c3a6f0c4d2d329beb428a65da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBClusterGroup

## Description
The emulator's DB cluster group surface (CreateDBClusterGroup / ModifyDBClusterGroup / DescribeDBClusterGroups) diverges from AWS in six distinct ways. All six are net-new: no open issue covers the DB cluster group resource (the nearest open rds issues -- 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md and 20261220T113203Z-rds-db-cluster-automated-backup-envelopes-return-a.md -- are about describe catalogs and automated-backup ARNs, not cluster groups). This bundle carries SIX causes; all six must be closed.

Cause 1 of 6: CreateDBClusterGroup lowercases PreferredMaintenanceWindow in its response envelope.
AWS: recorded behavior only -- Smithy: CreateDBClusterGroup.PreferredMaintenanceWindow is a plain String input and DBClusterGroup.PreferredMaintenanceWindow is a plain String output ('The weekly time range during which system maintenance can occur, in Universal Coordinated Time (UTC).'); the model states no case normalization. The recording shows the created group's window echoed back in the ddd:hh24:mi-ddd:hh24:mi form with the day abbreviations capitalized exactly as the request supplied them (recording: request window 'Sun:10:00-Sun:10:30', response 'Sun:10:00-Sun:10:30').
Emulator: returns the window with the day abbreviations folded to lower case ('sun:10:00-sun:10:30'), status 200.
Why: a client that round-trips the group's configuration -- reads PreferredMaintenanceWindow and writes it back, or diffs desired state against actual state (Terraform/CloudFormation drift detection) -- sees a permanent difference between what it asked for and what the service reports, so it loops re-applying a change that is already in effect.
Fix: the CreateDBClusterGroup handler / the DBClusterGroup state record in the rds service crate must store the maintenance window as supplied rather than case-folding it on ingest or on serialization.
Traces: rds-cluster-group-automated-backup-members-at-restore-time#task#1 (also rds-cluster-group-retained-automated-backup-delete#task#1, rds-db-cluster-group-create-modify-delete#task#1).

Cause 2 of 6: DescribeDBClusterGroups omits EarliestRestorableTime and LatestRestorableTime, and repeats the lowercased window.
AWS: Smithy: DBClusterGroup.EarliestRestorableTime and DBClusterGroup.LatestRestorableTime are TStamp (timestamp) members -- 'The earliest/latest time to which the DB cluster group can be restored with point-in-time restore.' The recording carries both members on a describe of an available, backup-retaining group (asserted as shaped values, not literals), together with PreferredMaintenanceWindow in the capitalized form of Cause 1.
Emulator: both members are absent from the DescribeDBClusterGroups DBClusterGroup element (got None), and PreferredMaintenanceWindow is 'sun:10:00-sun:10:30' where the recording has 'Sun:10:00-Sun:10:30'. Status 200.
Why: point-in-time restore of a cluster group is unusable -- a client cannot determine the restorable window, so it cannot choose a valid RestoreToTime and cannot tell whether the group is yet restorable at all. Code that reads LatestRestorableTime to decide when a backup has caught up gets a null and either crashes or waits forever.
Fix: the DescribeDBClusterGroups response builder / DBClusterGroup state in the rds service crate must derive and emit EarliestRestorableTime and LatestRestorableTime for a group whose backup retention is in effect.
Traces: rds-cluster-group-automated-backup-members-at-restore-time#task#2 (also rds-cluster-group-retained-automated-backup-delete#task#2, rds-db-cluster-group-create-modify-delete#task#2).

Cause 3 of 6: a deleted DB cluster group is still served by DescribeDBClusterGroups -- the not-found refusal never arrives.
AWS: Smithy: DescribeDBClusterGroups declares error DBClusterGroupNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBClusterGroupNotFound' with httpResponseCode 404; the shape documents 'The specified DB cluster group wasn't found.' The recording shows that after DeleteDBClusterGroup, a describe addressed to that identifier answers HTTP 404 with an ErrorResponse whose Error.Type is 'Sender', Error.Code is 'DBClusterGroupNotFound' and Error.Message is "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region." -- that sentence is entirely fixed text, with no value interpolated from the request or state.
Emulator: keeps answering HTTP 200 with the full DBClusterGroup element (Status 'available') for the deleted identifier. The fixture polls for the not-found code and gives up: 'poll: error code None not in [DBClusterGroupNotFound] after 19 attempt(s)', capped at 180s.
Why: deletion is not observable. A client that deletes a cluster group and waits for the 404 to confirm teardown never terminates; a client that re-creates the identifier sees a stale, supposedly-live resource; and any cleanup/idempotency logic keyed on 'gone' never fires.
Fix: DeleteDBClusterGroup must remove the group from the rds service crate's state (or move it through 'deleting' to removal), and the DescribeDBClusterGroups handler must raise DBClusterGroupNotFoundFault (404, code DBClusterGroupNotFound) for an identifier it no longer holds.
Traces: rds-cluster-group-automated-backup-members-at-restore-time#task#9 (also rds-cluster-group-retained-automated-backup-delete#task#5).

Cause 4 of 6: CreateDBClusterGroup's duplicate-identifier refusal is worded by the emulator, not by AWS.
AWS: Smithy: CreateDBClusterGroup declares DBClusterGroupAlreadyExistsFault, errorKind client, httpError 400, awsQueryError code 'DBClusterGroupAlreadyExists'. The recording's Error.Message for that class is "Aurora can't create the DB cluster group because a DB cluster group with the specified identifier already exists. Specify a different DB cluster group identifier and try again, or use the existing DB cluster group." -- the whole sentence is fixed text; it interpolates nothing from the request (the conflicting identifier is not named in it).
Emulator: answers the correct 400 but with the message 'DB cluster group <identifier> already exists' (the identifier here being the one from the request, e.g. the fixture's generated group name) -- a hand-written sentence that both drops AWS's remediation clause and injects a value AWS's wording does not carry.
Why: clients and operators match on refusal text (log scrapers, test assertions, error-to-user mapping). A message that neither matches AWS's text nor offers the documented remediation breaks those consumers and misleads anyone reading the emulator's logs as if they were AWS's.
Fix: the CreateDBClusterGroup handler's already-exists path in the rds service crate must emit AWS's fixed sentence for DBClusterGroupAlreadyExistsFault instead of a locally composed one.
Traces: rds-db-cluster-group-create-modify-delete#task#3.

Cause 5 of 6: ModifyDBClusterGroup does not persist DeletionProtection, BackupRetentionPeriod or CopyTagsToSnapshot.
AWS: Smithy: ModifyDBClusterGroup accepts DeletionProtection (BooleanOptional), BackupRetentionPeriod (IntegerOptional), CopyTagsToSnapshot (BooleanOptional) and PreferredMaintenanceWindow (String), and returns the modified DBClusterGroup; the corresponding DBClusterGroup members report the group's settings ('Specifies whether the DB cluster group has deletion protection enabled', 'The number of days for which automated backups ... are retained', 'Specifies whether tags are copied ... to snapshots'). The recording shows the subsequent DescribeDBClusterGroups reporting the modified values.
Emulator: the describe that follows the modify still reports the creation-time values -- DeletionProtection 'false' where the recording has 'true', BackupRetentionPeriod '2' where the recording has '5', CopyTagsToSnapshot 'false' where the recording has 'true' -- plus the Cause 1 lowercased window ('sun:09:00-sun:09:30' vs 'Sun:09:00-Sun:09:30') and the Cause 2 missing EarliestRestorableTime/LatestRestorableTime. Status 200.
Why: modify is a silent no-op for these settings. A client that enables deletion protection believes the group is protected when it is not, and a client that lengthens backup retention believes it has more recovery coverage than exists -- both are data-loss exposures, not cosmetic ones.
Fix: the ModifyDBClusterGroup handler in the rds service crate must write the supplied DeletionProtection, BackupRetentionPeriod and CopyTagsToSnapshot (and the maintenance window) back into the stored DBClusterGroup record, leaving unsupplied members untouched.
Traces: rds-db-cluster-group-create-modify-delete#task#5.

Cause 6 of 6: the unpersisted modify settings are still unreported on the later re-read of the group.
AWS: as Cause 5 -- once ModifyDBClusterGroup has been applied, every later DescribeDBClusterGroups reports the modified BackupRetentionPeriod, CopyTagsToSnapshot and PreferredMaintenanceWindow, plus the restorable-time members, until something changes them again.
Emulator: the second describe in the same fixture still reports BackupRetentionPeriod '2' (recording: '5'), CopyTagsToSnapshot 'false' (recording: 'true'), PreferredMaintenanceWindow 'sun:09:00-sun:09:30' (recording: 'Sun:09:00-Sun:09:30'), and omits EarliestRestorableTime and LatestRestorableTime. Status 200.
Why: confirms the loss is in stored state and not merely in the modify response envelope -- a client re-reading the group at any later point, including after a restart or from another session, never observes the change it made.
Fix: same component as Cause 5 -- the DBClusterGroup state record in the rds service crate, which must be the single source the describe path reads from after a modify.
Traces: rds-db-cluster-group-create-modify-delete#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1545 steps, score 82.7%). Six net-new divergence clusters, all service=rds, none stub-blocked, none owned by an open issue:

1) CreateDBClusterGroup, expected 200 / actual 200, fixture rds-cluster-group-automated-backup-members-at-restore-time#task#1 (3 affected steps):
   $.CreateDBClusterGroupResponse.CreateDBClusterGroupResult.DBClusterGroup.PreferredMaintenanceWindow: value_mismatch (expected 'Sun:10:00-Sun:10:30', got 'sun:10:00-sun:10:30')

2) DescribeDBClusterGroups, expected 200 / actual 200, fixture rds-cluster-group-automated-backup-members-at-restore-time#task#2 (3 affected steps):
   ...DBClusterGroup.PreferredMaintenanceWindow: value_mismatch (expected 'Sun:10:00-Sun:10:30', got 'sun:10:00-sun:10:30')
   ...DBClusterGroup.EarliestRestorableTime: missing (expected '<shaped-not-asserted>', got None)
   ...DBClusterGroup.LatestRestorableTime: missing (expected '<shaped-not-asserted>', got None)

3) DescribeDBClusterGroups, expected 404 / actual 200, fixture rds-cluster-group-automated-backup-members-at-restore-time#task#9 (2 affected steps):
   status: expected 404, got 200
   $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'DBClusterGroupNotFound', 'Message': "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region."}, 'RequestId': '<shaped-not-asserted>'}, got None)
   $: poll: error code None not in ['DBClusterGroupNotFound'] after 19 attempt(s); poll capped at 180s. Actual body was a full DescribeDBClusterGroupsResponse with Status 'available' for the already-deleted identifier.

4) CreateDBClusterGroup, expected 400 / actual 400, fixture rds-db-cluster-group-create-modify-delete#task#3:
   $.ErrorResponse.Error.Message: value_mismatch (expected "Aurora can't create the DB cluster group because a DB cluster group with the specified identifier already exists. Specify a different DB cluster group identifier and try again, or use the existing DB cluster group.", got 'DB cluster group sim2real-probe-rds-cg-fccc005d already exists')

5) DescribeDBClusterGroups after ModifyDBClusterGroup, expected 200 / actual 200, fixture rds-db-cluster-group-create-modify-delete#task#5:
   ...DeletionProtection: value_mismatch (expected 'true', got 'false')
   ...BackupRetentionPeriod: value_mismatch (expected '5', got '2')
   ...CopyTagsToSnapshot: value_mismatch (expected 'true', got 'false')
   ...PreferredMaintenanceWindow: value_mismatch (expected 'Sun:09:00-Sun:09:30', got 'sun:09:00-sun:09:30')
   ...EarliestRestorableTime / ...LatestRestorableTime: missing (got None)

6) DescribeDBClusterGroups re-read, expected 200 / actual 200, fixture rds-db-cluster-group-create-modify-delete#task#8:
   ...BackupRetentionPeriod: value_mismatch (expected '5', got '2')
   ...CopyTagsToSnapshot: value_mismatch (expected 'true', got 'false')
   ...PreferredMaintenanceWindow: value_mismatch (expected 'Sun:09:00-Sun:09:30', got 'sun:09:00-sun:09:30')
   ...EarliestRestorableTime / ...LatestRestorableTime: missing (got None)

Model grounding (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  - DBClusterGroup.EarliestRestorableTime / .LatestRestorableTime: target TStamp (timestamp), documented as the point-in-time restore bounds.
  - DBClusterGroup.DeletionProtection / .CopyTagsToSnapshot: BooleanOptional; .BackupRetentionPeriod: IntegerOptional; .PreferredMaintenanceWindow: String.
  - ModifyDBClusterGroup input accepts PreferredMaintenanceWindow, BackupRetentionPeriod, CopyTagsToSnapshot, DeletionProtection and returns DBClusterGroup.
  - DescribeDBClusterGroups errors: DBClusterGroupNotFoundFault (client, httpError 404, awsQueryError code DBClusterGroupNotFound / 404).
  - CreateDBClusterGroup errors: DBClusterGroupAlreadyExistsFault (client, httpError 400, awsQueryError code DBClusterGroupAlreadyExists / 400).
The case of the maintenance-window day abbreviations and the exact refusal sentences are recorded behavior only; the model constrains neither, so the recordings are the requirement for those.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay just the two fixtures below.
3. Cause 1: fixture rds-cluster-group-automated-backup-members-at-restore-time, step task#1 -- CreateDBClusterGroup with PreferredMaintenanceWindow 'Sun:10:00-Sun:10:30'; observe the response returns 'sun:10:00-sun:10:30'.
4. Cause 2: same fixture, step task#2 -- DescribeDBClusterGroups on that group; observe the lowercased window and that EarliestRestorableTime and LatestRestorableTime are absent.
5. Cause 3: same fixture, step task#9 -- after DeleteDBClusterGroup, poll DescribeDBClusterGroups on the deleted identifier; observe HTTP 200 with Status 'available' for 180s instead of HTTP 400/404 ErrorResponse Code 'DBClusterGroupNotFound'.
6. Cause 4: fixture rds-db-cluster-group-create-modify-delete, step task#3 -- CreateDBClusterGroup with an identifier that already exists; observe 400 with message 'DB cluster group <id> already exists' instead of AWS's "Aurora can't create the DB cluster group because a DB cluster group with the specified identifier already exists. ..." sentence.
7. Causes 5 and 6: same fixture, steps task#5 and task#8 -- ModifyDBClusterGroup setting DeletionProtection=true, BackupRetentionPeriod=5, CopyTagsToSnapshot=true and PreferredMaintenanceWindow 'Sun:09:00-Sun:09:30', then DescribeDBClusterGroups twice; observe the creation-time values ('false', '2', 'false') still reported on both reads.
