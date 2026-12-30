Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__kms.backup-keeps-its-creation-key-after-the-table-switches-keys
Issue-Key: dynamodb__kms.backup-keeps-its-creation-key-after-the-table-switches-keys|_until#26|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {value!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# dynamodb: a table restored from a backup comes back with no SSEDescription, losing the backup's SSE-KMS key

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreTableFromBackup

## Description
Cause 1 of 1: RestoreTableFromBackup produces an ACTIVE table that reports no server-side-encryption state at all.
AWS: recorded behavior only — restoring a backup of an SSE-KMS table yields a table whose DescribeTable carries SSEDescription with Status "ENABLED" and KMSMasterKeyArn equal to the key the backup was taken under (the first key, even after the source table has since been switched to another key). The check waits for (TableStatus, SSEDescription.Status) to reach ('ACTIVE','ENABLED') and then asserts SSEDescription.KMSMasterKeyArn.
Emulator: the restored table reaches TableStatus 'ACTIVE' but DescribeTable returns no SSEDescription member at all, so Status and KMSMasterKeyArn read as absent — ('ACTIVE', None, None).
Why: a client cannot tell whether restored data is encrypted or under which CMK; automation that asserts a restored table's key (compliance checks, key-rotation audits) fails even though the restore "succeeded".
Fix: the RestoreTableFromBackup handler / restored-table state must carry the backup's SSESpecification forward, and DescribeTable must serialize SSEDescription for it.
Traces: dynamodb__kms.backup-keeps-its-creation-key-after-the-table-switches-keys

## Evidence
Expected: DescribeTable of the restored table -> TableStatus 'ACTIVE', SSEDescription.Status 'ENABLED', SSEDescription.KMSMasterKeyArn = the first key's ARN (the key the backup was taken under).
Actual: last read ('ACTIVE', None, None) — no SSEDescription on the restored table; AssertionError: the restored table becoming ACTIVE did not happen in time.

## Steps to Reproduce
1. kms:CreateKey twice (first_key, second_key).
2. dynamodb:CreateTable with SSESpecification {Enabled: true, SSEType: KMS, KMSMasterKeyId: first_key}; wait for ACTIVE/ENABLED.
3. PutItem, then dynamodb:CreateBackup; wait for AVAILABLE.
4. dynamodb:UpdateTable with SSESpecification pointing at second_key.
5. dynamodb:RestoreTableFromBackup into a new name and DescribeTable it — the table is ACTIVE but has no SSEDescription (expected Status ENABLED with KMSMasterKeyArn = first_key).
