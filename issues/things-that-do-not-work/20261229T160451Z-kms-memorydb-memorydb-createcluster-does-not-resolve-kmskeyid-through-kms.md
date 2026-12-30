Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__memorydb.create-cluster-kms-key-kms-cannot-resolve-rejected
Issue-Key: kms__memorydb.create-cluster-kms-key-kms-cannot-resolve-rejected|run#20|AssertionError|assert got == unknown(ghost), f"an unknown key ARN was answered {got!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.memorydb#AmazonMemoryDB
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# memorydb: CreateCluster does not resolve KmsKeyId through KMS, so an unknown key ARN is answered with the subnet-group refusal

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: KmsKeyId is never resolved, so a key KMS cannot resolve passes the key rule and the request fails on a later rule instead.
AWS: recorded behavior only — CreateCluster resolves KmsKeyId through KMS before any other validation: a well-formed key ARN in this account and Region that KMS has never issued (and, equivalently, an alias KMS no longer resolves) is refused with HTTP 400, Error.Code "InvalidParameterValueException" and the message "KMS key does not exist with key id: <the KmsKeyId sent>" — the fixed text is "KMS key does not exist with key id: " and the identifier is taken from the request. A key or alias KMS does resolve passes that rule and the request then stops on the next one, which in this check is ('InvalidParameterCombinationException', 'Subnet Group not found.').
Emulator: the unknown key ARN is answered with ('InvalidParameterCombinationException', 'Subnet Group not found.') — the same answer a resolvable key gets, so KmsKeyId is accepted unexamined and the ordering AWS guarantees is inverted.
Why: a client cannot distinguish a bad key from a bad subnet group; a deleted key or retargeted alias is reported as an unrelated networking error, and tooling that retries on InvalidParameterValueException never sees it.
Fix: the CreateCluster handler's KmsKeyId resolution, placed before the subnet-group lookup.
Traces: kms__memorydb.create-cluster-kms-key-kms-cannot-resolve-rejected

## Evidence
Expected: ('InvalidParameterValueException', 'KMS key does not exist with key id: arn:aws:kms:<region>:<account>:key/<uuid KMS never issued>').
Actual: ('InvalidParameterCombinationException', 'Subnet Group not found.') — the identical answer a resolvable key gets; harness: "an unknown key ARN was answered ('InvalidParameterCombinationException', 'Subnet Group not found.')".

## Steps to Reproduce
1. kms:CreateKey and kms:CreateAlias alias/<name> targeting it.
2. memorydb:CreateCluster naming the resolvable key ARN (and the alias) with a SubnetGroupName that does not exist — note the refusal is 'Subnet Group not found.'
3. memorydb:CreateCluster with KmsKeyId = arn:aws:kms:<region>:<account>:key/<random uuid> — the same 'Subnet Group not found.' is returned instead of InvalidParameterValueException 'KMS key does not exist with key id: <arn>'.
4. kms:DeleteAlias and repeat with the alias — again no key-resolution refusal.
