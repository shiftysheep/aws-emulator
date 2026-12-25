Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use
Issue-Key: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use|_until#21|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.kms#TrentService
Issue-Commit: c793a15818dc8166c6caef90b0d98e9d35102cff

# CreateFarm's grant on a customer managed KMS key omits CreateGrant/Encrypt and the aws:deadline:accountId encryption-context entry

> _Note: this issue was identified against the code base at commit `c793a15818dc8166c6caef90b0d98e9d35102cff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFarm

## Description
A farm created with `kmsKeyArn` takes one KMS grant on that key (services/service-com-amazonaws-deadline-deadline/src/state/farm_key_grant.rs). The grant the emulator mints is not the grant AWS Deadline Cloud takes, in two independent ways, and a client auditing the key with kms:ListGrants never sees the documented grant. The behavioral check `deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use` polls ListGrants for a grant whose `Operations` set is exactly {CreateGrant, Decrypt, DescribeKey, Encrypt, GenerateDataKey} AND whose `Constraints.EncryptionContextSubset` is exactly {aws:deadline:farmId: <farmId>, aws:deadline:accountId: <accountId>}; no such grant is ever produced, so the poll never settles and the check is killed by the harness after 60 s. Both causes below must be closed before the check can pass — fixing only one leaves the poll still unsatisfied.

Cause 1 of 2: the grant's Operations set is too narrow.
AWS: Deadline Cloud, for a farm on a customer managed key, creates a grant on that key permitting CreateGrant, Decrypt, DescribeKey, Encrypt and GenerateDataKey (AWS Deadline Cloud developer guide, key-management.html; every one of these is a value of the KMS model's `GrantOperation` enum, smithy: com.amazonaws.kms#GrantOperation values include Decrypt, Encrypt, GenerateDataKey, CreateGrant, DescribeKey). Encrypt and CreateGrant are part of the set because the service re-encrypts farm data and takes derived grants for the resources held under the farm.
Emulator: `GRANT_OPERATIONS` is `["Decrypt", "DescribeKey", "GenerateDataKey"]` (farm_key_grant.rs), and that same constant is what is written into the grant record and what `holds_farm` matches on, so ListGrants reports a 3-operation grant.
Why: a client that audits or asserts on the permissions Deadline holds on its farm key — the documented set — sees a different, narrower set and concludes the service was never granted use of the key; anything that reasons about the key policy / grant surface (compliance tooling, a key owner's review, a test of farm encryption setup) is wrong against the emulator.
Fix: the grant construction in `crate::state::farm_key_grant` (the `GRANT_OPERATIONS` constant and the `insert_grant` call that copies it, plus the `holds_farm` recogniser and the key-usability precheck that maps each operation through `kms_store::grant_operation_refusal`).
Traces: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use.

Cause 2 of 2: the grant's encryption-context constraint names the farm but not the account.
AWS: the grant is scoped by an `EncryptionContextSubset` that carries BOTH `aws:deadline:farmId` = the farm's id and `aws:deadline:accountId` = the farm owner's account id (AWS Deadline Cloud developer guide, key-management.html; smithy: com.amazonaws.kms#GrantConstraints.EncryptionContextSubset is "a list of key-value pairs that must be included in the encryption context"). Both entries are variable: the farm id is the one CreateFarm minted for this request, the account id is the caller's account — neither is a fixed literal.
Emulator: `farm_encryption_context(farm_id)` builds a one-entry map containing only `aws:deadline:farmId`; a unit test in the same file even asserts `context.len() == 1`, so the account entry is absent by construction and `holds_farm` would not recognise a correct two-entry grant either.
Why: the grant the emulator reports is scoped more loosely than AWS's (it is not bound to the owning account), and a client asserting on the documented scope — or matching the grant to retire it — does not find it.
Fix: `crate::state::farm_key_grant::farm_encryption_context` (and its callers: the grant write, the `holds_farm` matcher used by DeleteFarm's retire path, and the in-file test that pins one entry).
Traces: deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use.

## Evidence
Suite report, ### deadline__kms:
  #### [mismatch] deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use
  Error: Check timed out after 60.0s

The check creates a customer managed key, creates a farm with `kmsKeyArn=<that key>`, then polls kms:ListGrants on the key for:
  set(g["Operations"]) == {"CreateGrant", "Decrypt", "DescribeKey", "Encrypt", "GenerateDataKey"}
  and (g["Constraints"] or {}).get("EncryptionContextSubset") == {"aws:deadline:farmId": <farmId>, "aws:deadline:accountId": <accountId>}
No grant ever satisfies either predicate, so `_until(...)` spins until the harness's 60 s check budget expires (the check's own wait budget is 120 s).

Expected (AWS): ListGrants on the farm's key reports one grant with GranteePrincipal = RetiringPrincipal = deadline.amazonaws.com, Operations = {CreateGrant, Decrypt, DescribeKey, Encrypt, GenerateDataKey}, Constraints.EncryptionContextSubset = {aws:deadline:farmId: <the farm's id>, aws:deadline:accountId: <the caller's account id>}, retired when the farm is deleted.

Actual (emulator), from services/service-com-amazonaws-deadline-deadline/src/state/farm_key_grant.rs:
  line 86: pub const GRANT_OPERATIONS: &[&str] = &["Decrypt", "DescribeKey", "GenerateDataKey"];
  lines 138-140: farm_encryption_context(farm_id) -> HashMap::from([(FARM_CONTEXT_KEY /* "aws:deadline:farmId" */, farm_id)])
  lines 393-400: the inserted Grant copies GRANT_OPERATIONS and sets encryption_context_subset = farm_encryption_context(farm_id)
  lines 408-414: holds_farm() matches a grant only against that same one-entry context
  lines 429-448: an in-file test asserts the context has exactly one entry
Grantee/retiring principal (deadline.amazonaws.com) and retirement on DeleteFarm are correct; only the operation set and the context entries diverge. No HTTP status or error code is involved — both calls succeed, the reported grant content is wrong.

## Steps to Reproduce
1. kms:CreateKey -> note KeyMetadata.Arn.
2. deadline:CreateFarm with displayName=<any> and kmsKeyArn=<that ARN> -> note farmId (200).
3. kms:ListGrants with KeyId=<that ARN>.
4. Observe the single returned grant: Operations is ["Decrypt", "DescribeKey", "GenerateDataKey"] instead of the documented five (CreateGrant, Decrypt, DescribeKey, Encrypt, GenerateDataKey), and Constraints.EncryptionContextSubset is {"aws:deadline:farmId": "<farmId>"} with no "aws:deadline:accountId" entry.
5. Replay deadline__kms.farm-with-customer-key-grants-deadline-farm-scoped-use: it polls for the documented grant and is killed by the 60 s check timeout.
