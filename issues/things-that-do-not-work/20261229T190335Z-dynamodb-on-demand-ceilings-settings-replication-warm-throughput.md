Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.on-demand-read-ceiling-throttles-consistent-gets-rejected dynamodb.on-demand-write-ceiling-throttles-large-puts-rejected dynamodb.transact-write-under-on-demand-ceiling-throttled-atomically-rejected dynamodb.update-table-on-demand-ceiling-below-minus-one-rejected dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected dynamodb.create-table-settings-replication-enabled-reads-back-until-update-disables-it dynamodb.update-table-enabled-with-overrides-on-regional-table-rejected dynamodb.create-table-index-warm-throughput-below-initial-rejected dynamodb.second-restore-onto-a-target-a-restore-is-creating-rejected dynamodb.confirmed-self-lockout-policy-refuses-the-callers-next-policy-put-rejected dynamodb.table-policy-deny-on-table-arn-leaves-index-query-served-rejected dynamodb.transact-get-items-meeting-an-in-flight-write-rejected dynamodb.execute-statement-next-token-resent-with-other-parameters-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.on-demand-read-ceiling-throttles-consistent-gets-rejected|run#17|AssertionError|assert (err["Code"], err["Message"]) == ("ThrottlingException", _CEILING_MESSAGE), (
Issue-Key: dynamodb.on-demand-write-ceiling-throttles-large-puts-rejected|run#19|AssertionError|assert (err["Code"], err["Message"]) == ("ThrottlingException", _CEILING_MESSAGE), (
Issue-Key: dynamodb.transact-write-under-on-demand-ceiling-throttled-atomically-rejected|run#17|AssertionError|assert (err["Code"], err["Message"]) == ("ThrottlingException", _CEILING_MESSAGE), (
Issue-Key: dynamodb.update-table-on-demand-ceiling-below-minus-one-rejected|run#10|AssertionError|assert cleared == -1, f"after setting -1 the write ceiling reads {cleared!r}, expected -1"
Issue-Key: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected|_paced_arm#16|Timeout|f.result()
Issue-Key: dynamodb|CreateTable|NotImplemented
Issue-Key: dynamodb.update-table-enabled-with-overrides-on-regional-table-rejected|run#12|AssertionError|assert got == want, f"UpdateTable with {mode!r} answered {got!r}, expected {want!r}"
Issue-Key: dynamodb.create-table-index-warm-throughput-below-initial-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: dynamodb.second-restore-onto-a-target-a-restore-is-creating-rejected|run#19|AssertionError|assert (code, message) == (
Issue-Key: dynamodb.confirmed-self-lockout-policy-refuses-the-callers-next-policy-put-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: dynamodb|Query|AccessDeniedException
Issue-Key: dynamodb.transact-get-items-meeting-an-in-flight-write-rejected|run#17|AssertionError|assert cancelled_reads, (
Issue-Key: dynamodb.execute-statement-next-token-resent-with-other-parameters-rejected|_refused#16|AssertionError|raise AssertionError(f"the resumed select was expected to be refused, yet it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dynamodb: on-demand ceilings, settings replication, warm throughput, restore, resource-policy authorization, transaction conflicts and PartiQL paging all diverge (10 causes)

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Ten unrelated root causes in DynamoDB's capacity, control-plane and authorization paths. All ten must be closed.

Cause 1 of 10: an on-demand maximum-throughput ceiling is enforced with the wrong error and message.
AWS: exceeding the MaxReadRequestUnits / MaxWriteRequestUnits ceiling configured through OnDemandThroughput is refused with ThrottlingException and the message "Throughput exceeds the maximum OnDemandThroughput configured on table or index" (fixed text, no substitutions) — distinct from the auto-scaling refusal a PROVISIONED table gets. This holds for reads, writes and TransactWriteItems alike.
Emulator: all three answer ProvisionedThroughputExceededException with "Throughput exceeds the current capacity of your table or index. DynamoDB is automatically scaling your table or index so please try again shortly. If exceptions persist, check if you have a hot key.".
Why: a client cannot tell a configured ceiling (fix: raise or remove the ceiling) from transient auto-scaling (fix: retry), and ProvisionedThroughputExceededException is retried by the SDK while the ceiling refusal will not clear on retry.
Fix: the capacity limiter's refusal selection for on-demand ceilings, in the shared throughput-accounting component the item, read and transaction handlers call.
Traces: dynamodb.on-demand-read-ceiling-throttles-consistent-gets-rejected, dynamodb.on-demand-write-ceiling-throttles-large-puts-rejected, dynamodb.transact-write-under-on-demand-ceiling-throttled-atomically-rejected

Cause 2 of 10: clearing an on-demand ceiling with -1 is not read back.
AWS: Smithy OnDemandThroughput.MaxWriteRequestUnits documents that -1 REMOVES the ceiling currently set on the table. UpdateTable with MaxWriteRequestUnits -1 is accepted and DescribeTable then reports OnDemandThroughput.MaxWriteRequestUnits == -1; setting 1 reads back 1, while -2 and 0 are refused ValidationException.
Emulator: after UpdateTable with -1, DescribeTable reports no MaxWriteRequestUnits at all (the member is absent, read as None).
Why: a client that clears a ceiling cannot confirm it is cleared, and code comparing the described value to -1 concludes the update did not apply.
Fix: UpdateTable's OnDemandThroughput state update and DescribeTable's rendering — the sentinel -1 must be stored and echoed, not treated as 'unset'.
Traces: dynamodb.update-table-on-demand-ceiling-below-minus-one-rejected

Cause 3 of 10: there is no per-partition-key throttling.
AWS: a single hot partition key driven above the per-partition limit is throttled while keys spread across partitions at the same aggregate rate are served, so a client driving one key hard eventually draws a throughput refusal.
Emulator: the hot-key arm never draws any refusal; the check runs to its 60 s cap with no verdict. (A previously fixed issue, 20261215T135726Z-dynamodb-the-hot-partition-key-write-throttling-check.md, reported the same absence; this is a fresh replay of it, and it is not a refusal, so it is reported here as a live divergence rather than a reopened refusal.)
Why: the single most common DynamoDB production failure — a hot partition key — cannot be reproduced against the emulator, so client-side retry/backoff and key-sharding logic is never exercised.
Fix: the capacity limiter's state — per-partition-key accounting beside the table/index aggregate.
Traces: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected

Cause 4 of 10: GlobalTableSettingsReplicationMode is a scaffold stub on both CreateTable and UpdateTable.
AWS: Smithy models GlobalTableSettingsReplicationMode (enum ENABLED | DISABLED | ENABLED_WITH_OVERRIDES) on UpdateTable's input and on the table description. CreateTable with ENABLED is accepted and DescribeTable reports the mode back until an UpdateTable sets DISABLED. On a single-Region (Regional) table, UpdateTable with ENABLED_WITH_OVERRIDES is refused ValidationException "Value 'ENABLED_WITH_OVERRIDES'  at 'GlobalTableSettingsReplicationMode' failed to satisfy constraint: Only ENABLED and DISABLED settings replication are supported for a Regional Table." — fixed text including the double space after the quoted value; the quoted value is the submitted one — and the table is left with its mode unset and no replicas, while ENABLED on the same table applies and is described back.
Emulator: both answer a non-modelled error code NotImplemented with "operation <CreateTable|UpdateTable> with GlobalTableSettingsReplicationMode is scaffolded but not implemented in this emulator".
Why: a client cannot configure or read settings replication at all, and the error code NotImplemented is not in the operation's modelled error set, so SDK error handling falls through to an unmodelled-error path instead of the ValidationException it is written for.
Fix: CreateTable's and UpdateTable's handling of GlobalTableSettingsReplicationMode, plus its storage in the table state and its echo in DescribeTable.
Traces: dynamodb.create-table-settings-replication-enabled-reads-back-until-update-disables-it, dynamodb.update-table-enabled-with-overrides-on-regional-table-rejected

Cause 5 of 10: an index WarmThroughput below the on-demand initial rate is accepted.
AWS: on an on-demand table, a global secondary index's WarmThroughput may not be set below the initial rate an on-demand index reports. CreateTable with ReadUnitsPerSecond or WriteUnitsPerSecond one unit below that rate is refused ValidationException "One or more parameter values were invalid: Requested <memberName> for WarmThroughput for index <indexName> is lower than initial throughput for OnDemand. See: https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/on-demand-capacity-mode.html#on-demand-capacity-mode-initial" (fixed text; the member name and index name come from the request), and no table is created — DescribeTable on that name answers ResourceNotFoundException "Requested resource not found: Table: <tableName> not found".
Emulator: CreateTable is accepted (TableStatus CREATING) and the index is described back with the below-initial WarmThroughput, e.g. ReadUnitsPerSecond 11999 beside the table's 12000.
Why: a client gets a table whose index claims a warm throughput the service would not grant, so capacity planning built on the echoed value is wrong and the request will fail when run against AWS.
Fix: CreateTable's WarmThroughput validation for secondary indexes under PAY_PER_REQUEST.
Traces: dynamodb.create-table-index-warm-throughput-below-initial-rejected

Cause 6 of 10: a second restore onto a still-restoring target answers the wrong error.
AWS: Smithy RestoreTableFromBackup models both TableInUseException and TableAlreadyExistsException. A second RestoreTableFromBackup onto a target the first restore is still creating is refused TableInUseException "Table: <targetTableName> is already being restored from backup: <backupArn>"; once the target is ACTIVE the same call is refused TableAlreadyExistsException "Table already exists: <targetTableName>". Both are fixed text with the target name and backup ARN substituted.
Emulator: the in-flight case answers BackupInUseException "Backup is being used to restore table: <backupArn>" — the wrong error class, and a message naming the backup where AWS names the target table.
Why: BackupInUseException tells a client the BACKUP is busy (retry later, or use another backup); TableInUseException tells it the TARGET NAME is taken by a restore in flight (wait for it, or choose another name). A client branching on the error class takes the wrong recovery path.
Fix: RestoreTableFromBackup's pre-condition checks — the target-name collision must be classified against the target table's state, not the backup's.
Traces: dynamodb.second-restore-onto-a-target-a-restore-is-creating-rejected

Cause 7 of 10: PutResourcePolicy is not authorized against the table's own resource policy.
AWS: a confirmed policy (ConfirmRemoveSelfResourceAccess true) that Denies the caller dynamodb:PutResourcePolicy is enforced against the caller's NEXT put: AccessDeniedException "User: <callerArn> is not authorized to perform: dynamodb:PutResourcePolicy on resource: <tableArn> with an explicit deny in a resource-based policy" (fixed text; caller and table ARNs substituted), the attached document and its RevisionId are unchanged, and only after DeleteResourcePolicy (which stays allowed) does the replacement put land.
Emulator: the locked-out caller's PutResourcePolicy succeeds (HTTP 200 with a fresh RevisionId) and replaces the lockout document — even though the SAME policy's Deny of dynamodb:GetItem IS enforced on the same table, so the policy is in force and only PutResourcePolicy escapes it.
Why: the self-lockout guarantee is the reason ConfirmRemoveSelfResourceAccess exists. A caller can silently undo a deny that AWS would hold them to, so a policy tested against the emulator behaves differently in production — and the operator never discovers the lockout they are about to create.
Fix: PutResourcePolicy's authorization — the table's attached resource-based policy must be evaluated for the dynamodb:PutResourcePolicy action itself, as it already is for item actions.
Traces: dynamodb.confirmed-self-lockout-policy-refuses-the-callers-next-policy-put-rejected

Cause 8 of 10: a resource-policy Deny scoped to the table ARN is also applied to the table's index.
AWS: a resource-policy statement whose Resource is the table ARN covers that ARN only. With Deny of dynamodb:Query on arn:<partition>:dynamodb:<region>:<account>:table/<table>, a Query on the base table is refused AccessDeniedException "User: <callerArn> is not authorized to perform: dynamodb:Query on resource: <tableArn> with an explicit deny in a resource-based policy", while a Query on arn:.../table/<table>/index/<index> — an ARN the Deny does not name — is still SERVED.
Emulator: the index Query is refused too, with AccessDeniedException "... dynamodb:Query on resource: arn:aws:dynamodb:<region>:<account>:table/<table>/index/<index> with an explicit deny in a resource-based policy" — the Deny is matched against the index ARN it does not name.
Why: resource-level scoping is how table policies are written. Over-matching makes a policy deny strictly more than the operator wrote, so access that AWS grants is refused and the emulator cannot be used to verify index-scoped grants.
Fix: the resource-policy evaluator's ARN matching — a statement Resource must match the exact ARN of the resource being accessed (index ARNs are distinct from the table ARN), with no implicit prefix match.
Traces: dynamodb.table-policy-deny-on-table-arn-leaves-index-query-served-rejected

Cause 9 of 10: TransactGetItems never conflicts with an in-flight write.
AWS: Smithy TransactGetItems models TransactionCanceledException. A TransactGetItems whose items are concurrently being written is cancelled: TransactionCanceledException with a TransactionConflict cancellation reason for the contended item.
Emulator: across 3 rounds of 6 concurrent writes to the same items, no TransactGetItems is ever cancelled — read transactions never observe write contention.
Why: a client's conflict-retry path for read transactions is never exercised, and code that depends on TransactGetItems failing under contention (rather than reading a torn or stale view) is validated against behaviour the service does not have.
Fix: the transaction state/conflict detection shared by TransactGetItems and the item-write path.
Traces: dynamodb.transact-get-items-meeting-an-in-flight-write-rejected

Cause 10 of 10: a PartiQL NextToken resent with different parameters is accepted.
AWS: ExecuteStatement's NextToken binds to the request that produced it. Resending it with a different Statement/Parameters is refused ValidationException with the message "NextToken does not match request" (fixed text, no substitutions); the refusal leaves the token usable for its OWN request, which still resumes after the page it ended on.
Emulator: the mismatched call is served HTTP 200 — the token is applied to the new parameters and returns items and a fresh NextToken for a different query.
Why: a paging client that mixes up cursors between queries gets silently wrong results instead of a refusal; a cursor can be replayed against any statement, so page boundaries carry no integrity at all.
Fix: ExecuteStatement's NextToken encoding/validation — the token must carry and verify the request it was issued for.
Traces: dynamodb.execute-statement-next-token-resent-with-other-parameters-rejected

## Evidence
Expected vs actual, as replayed:

1) Over-ceiling read / write / transaction on a table with OnDemandThroughput Max*RequestUnits = 1
   Expected: ('ThrottlingException', 'Throughput exceeds the maximum OnDemandThroughput configured on table or index').
   Actual (all three checks): ('ProvisionedThroughputExceededException', 'Throughput exceeds the current capacity of your table or index. DynamoDB is automatically scaling your table or index so please try again shortly. If exceptions persist, check if you have a hot key.').

2) UpdateTable OnDemandThroughput={MaxWriteRequestUnits: -1} then DescribeTable
   Expected: OnDemandThroughput.MaxWriteRequestUnits == -1.
   Actual: "after setting -1 the write ceiling reads None, expected -1".

3) Hot partition key driven above its per-partition limit
   Expected: a throughput refusal on the hot key while distributed keys at the same aggregate rate are served.
   Actual: "Check timed out after 60.0s" — no refusal ever observed.

4) CreateTable / UpdateTable with GlobalTableSettingsReplicationMode
   Expected (UpdateTable, Regional table, ENABLED_WITH_OVERRIDES): ('ValidationException', "Value 'ENABLED_WITH_OVERRIDES'  at 'GlobalTableSettingsReplicationMode' failed to satisfy constraint: Only ENABLED and DISABLED settings replication are supported for a Regional Table."); ENABLED accepted and described back.
   Actual: ('NotImplemented', 'operation UpdateTable with GlobalTableSettingsReplicationMode is scaffolded but not implemented in this emulator'); CreateTable likewise "An error occurred (NotImplemented) when calling the CreateTable operation: operation CreateTable with GlobalTableSettingsReplicationMode is scaffolded but not implemented in this emulator".

5) CreateTable with GSI WarmThroughput one read unit below the on-demand initial rate
   Expected: ('ValidationException', "One or more parameter values were invalid: Requested ReadUnitsPerSecond for WarmThroughput for index by-region is lower than initial throughput for OnDemand. See: https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/on-demand-capacity-mode.html#on-demand-capacity-mode-initial") and no table created.
   Actual: accepted — TableStatus CREATING, GlobalSecondaryIndexes[0].WarmThroughput {'ReadUnitsPerSecond': 11999, 'WriteUnitsPerSecond': 4000, 'Status': 'ACTIVE'} beside the table's 12000/4000.

6) Second RestoreTableFromBackup onto a still-restoring target
   Expected: ('TableInUseException', 'Table: <target> is already being restored from backup: <backupArn>').
   Actual: ('BackupInUseException', 'Backup is being used to restore table: arn:aws:dynamodb:us-west-2:000000000000:table/sim2real-rstdup-src-.../backup/...').

7) PutResourcePolicy after a confirmed Deny of dynamodb:PutResourcePolicy + dynamodb:GetItem for the caller
   Expected: ('AccessDeniedException', 'User: <caller> is not authorized to perform: dynamodb:PutResourcePolicy on resource: <tableArn> with an explicit deny in a resource-based policy'), policy unchanged.
   Actual: "expected a refusal, but the call succeeded: {'RevisionId': '1798570106189', ... 'HTTPStatusCode': 200 ...}" — while the same policy's GetItem deny WAS enforced.

8) Query on a GSI while a Deny of dynamodb:Query names only the table ARN
   Expected: the index Query served (items box-1, box-2).
   Actual: "An error occurred (AccessDeniedException) when calling the Query operation: User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: dynamodb:Query on resource: arn:aws:dynamodb:us-west-2:000000000000:table/sim2real-tbldeny-.../index/bySize with an explicit deny in a resource-based policy".

9) TransactGetItems against concurrently written items
   Expected: at least one TransactionCanceledException carrying a TransactionConflict reason.
   Actual: "no TransactGetItems was cancelled across 3 rounds of 6 concurrent writes to the same items; expected 'TransactionCanceledException' with 'TransactionConflict'".

10) ExecuteStatement NextToken from a 'pk = harbor' page resent with Parameters for 'pk = meadow'
   Expected: ('ValidationException', 'NextToken does not match request'), the token still usable for its own request.
   Actual: HTTP 200 — "the resumed select was expected to be refused, yet it answered {'Items': [{'pk': {'S': 'meadow'}, 'sk': {'S': 'k1'}}], 'NextToken': 'a076b5271f43bced:S6d6561646f77.S6b31', ...}".

Model references: Smithy OnDemandThroughput.MaxWriteRequestUnits doc ("set the value of MaxWriteRequestUnits to -1" to remove the maximum); GlobalTableSettingsReplicationMode enum ENABLED|DISABLED|ENABLED_WITH_OVERRIDES on UpdateTable input; RestoreTableFromBackup errors include TableInUseException and TableAlreadyExistsException (BackupInUseException is modelled for a backup in use, not a target in use); TransactGetItems errors include TransactionCanceledException.

## Steps to Reproduce
1. CreateTable PAY_PER_REQUEST with OnDemandThroughput={MaxReadRequestUnits: 1} (and a second with MaxWriteRequestUnits: 1); drive ~20 consistent GetItems of a ~380 KB item, a dozen ~380 KB PutItems, and a TransactWriteItems of several ~190 KB items -> read the error code and message of each refusal.
2. On a table created with OnDemandThroughput={MaxWriteRequestUnits: <n>}: UpdateTable with MaxWriteRequestUnits -2 and 0 (expect ValidationException), then -1, then DescribeTable -> read OnDemandThroughput.MaxWriteRequestUnits.
3. Drive sustained writes against one partition key and, at the same aggregate rate, against keys spread over many partitions -> observe whether the hot key is ever throttled.
4. CreateTable with GlobalTableSettingsReplicationMode=ENABLED; and on a single-Region table, UpdateTable with GlobalTableSettingsReplicationMode=ENABLED_WITH_OVERRIDES and then ENABLED -> read the error code and message.
5. CreateTable PAY_PER_REQUEST with a GSI and no WarmThroughput; once the index is ACTIVE read its WarmThroughput; then CreateTable the same shape with ReadUnitsPerSecond one below that value -> observe the create accepted.
6. CreateBackup a seeded table, RestoreTableFromBackup onto a new target, and immediately RestoreTableFromBackup onto the same target again -> read the error code and message; repeat once the target is ACTIVE.
7. PutResourcePolicy on a table with ConfirmRemoveSelfResourceAccess=true and a Deny of [dynamodb:PutResourcePolicy, dynamodb:GetItem] for the caller; confirm GetItem is denied, then PutResourcePolicy a replacement document -> observe it accepted.
8. PutResourcePolicy with a Deny of dynamodb:Query whose Resource is the TABLE ARN only; Query the base table (expect denied) and Query a GSI on the same table -> observe the index Query denied.
9. Run TransactGetItems on the same items in a loop while 6 threads write those items concurrently -> observe no cancellation.
10. ExecuteStatement 'SELECT pk, sk FROM "<table>" WHERE pk = ?' with Parameters=[{S: harbor}], Limit=1; take NextToken and resend it with Parameters=[{S: meadow}] -> observe HTTP 200.
