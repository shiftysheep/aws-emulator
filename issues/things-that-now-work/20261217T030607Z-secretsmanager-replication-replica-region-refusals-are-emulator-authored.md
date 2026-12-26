Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-replicate-secret-to-regions-refuses-the-primary-region
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-replicate-secret-to-regions-refuses-the-primary-region secretsmanager-replication-unknown-own-region-and-pending-secret secretsmanager-remove-regions-from-replication-no-replica-region-accepted-primary-region-refused
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|ReplicateSecretToRegions|4xx->4xx|$.Message
Issue-Key: secretsmanager|CreateSecret|4xx->4xx|$.Message
Issue-Key: secretsmanager|ReplicateSecretToRegions|2xx->4xx|$.ARN
Issue-Key: secretsmanager|ReplicateSecretToRegions|2xx->4xx|$.ReplicationStatus
Issue-Key: secretsmanager|ReplicateSecretToRegions|2xx->4xx|status
Issue-Key: secretsmanager|RemoveRegionsFromReplication|2xx->4xx|$.ARN
Issue-Key: secretsmanager|RemoveRegionsFromReplication|2xx->4xx|$.ReplicationStatus
Issue-Key: secretsmanager|RemoveRegionsFromReplication|2xx->4xx|status
Issue-Key: secretsmanager|RemoveRegionsFromReplication|4xx->2xx|$.Message
Issue-Key: secretsmanager|RemoveRegionsFromReplication|4xx->2xx|$.__type
Issue-Key: secretsmanager|RemoveRegionsFromReplication|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager replication: replica-region refusals are emulator-authored and valid replication calls are refused

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReplicateSecretToRegions

## Description
Six net-new root causes in secretsmanager's multi-Region replication surface. None of the divergences was marked ALREADY FILED or OWNED, and the open secretsmanager issues on file concern rotation, CloudFormation and cross-service integrations, not these.

Cause 1 of 6: ReplicateSecretToRegions authors its own sentence when the secret's own Region is named.
AWS: Smithy ReplicateSecretToRegions declares InvalidParameterException (a service-common error, client, HTTP 400) and InvalidRequestException. Naming the secret's own Region in AddReplicaRegions is refused with HTTP 400 and the message "Invalid replica region." — entirely fixed text, with no Region, secret name or member name interpolated.
Emulator: it answers HTTP 400 with a sentence of its own that interpolates the Region, "Invalid AddReplicaRegions. The secret is already in <region>, so it can't be replicated there."
Why: a client that branches on AWS's message text does not recognise the refusal, and the emulator teaches a message AWS never emits.
Fix: the AddReplicaRegions validation in the ReplicateSecretToRegions handler — emit AWS's fixed sentence.
Traces: secretsmanager-replicate-secret-to-regions-refuses-the-primary-region#task#2 (cluster also covers that fixture's task#6 and secretsmanager-replication-unknown-own-region-and-pending-secret#task#5).

Cause 2 of 6: CreateSecret's AddReplicaRegions validation has the same authored sentence.
AWS: CreateSecret accepts AddReplicaRegions, and naming the creating Region there is refused HTTP 400 with the same fixed sentence "Invalid replica region."
Emulator: it answers "Invalid AddReplicaRegions. The secret is created in <region>, so it can't be replicated there."
Why: the same message mismatch, on the create path, where it is the first thing a client sees.
Fix: the AddReplicaRegions validation in the CreateSecret handler.
Traces: secretsmanager-replication-unknown-own-region-and-pending-secret#task#6.

Cause 3 of 6: RemoveRegionsFromReplication does not refuse the secret's own Region.
AWS: RemoveRegionsFromReplication naming the primary (own) Region in RemoveReplicaRegions is refused with HTTP 400, __type InvalidParameterException and the fixed message "Invalid replica region." Nothing is removed.
Emulator: the call answers HTTP 200 with neither member present.
Why: a client can ask for the primary Region to be removed and is told it succeeded, so a replication-teardown script reports a state AWS would have rejected.
Fix: the RemoveReplicaRegions validation in the RemoveRegionsFromReplication handler — refuse the secret's own Region before any replica is dropped.
Traces: secretsmanager-remove-regions-from-replication-no-replica-region-accepted-primary-region-refused#task#6.

Cause 4 of 6: ReplicateSecretToRegions refuses a replication request AWS accepts.
AWS: replicating a secret to a different Region answers HTTP 200 with the secret's ARN and a ReplicationStatus list carrying one entry per requested Region, each with Region, Status (InProgress immediately after the call) and KmsKeyId (alias/aws/secretsmanager when no customer key was named).
Emulator: the call answers HTTP 400 and returns neither ARN nor ReplicationStatus.
Why: multi-Region secrets cannot be created at all once the emulator takes this path, so every downstream replica assertion is unreachable.
Fix: the ReplicateSecretToRegions handler and its replica-region state (the refusal is leaking from the own-Region check in Cause 1 onto a legitimate Region).
Traces: secretsmanager-replication-unknown-own-region-and-pending-secret#task#7.

Cause 5 of 6: RemoveRegionsFromReplication refuses a removal AWS accepts.
AWS: removing the one replica Region from a replicated secret answers HTTP 200 with the secret's ARN and an empty ReplicationStatus list.
Emulator: HTTP 400, no ARN and no ReplicationStatus.
Why: a replica that exists cannot be removed, so replication state can never be wound back.
Fix: the RemoveRegionsFromReplication handler's resolution of the named replica Regions against the secret's replication state.
Traces: secretsmanager-replication-unknown-own-region-and-pending-secret#task#8.

Cause 6 of 6: the same removal is refused on the teardown path.
AWS: a RemoveRegionsFromReplication issued while tearing a replicated secret down answers HTTP 200.
Emulator: HTTP 400.
Why: the secret cannot be cleaned up, so a replicated secret leaks and later runs against the same name collide.
Fix: same component as Cause 5 — the replica-Region resolution in RemoveRegionsFromReplication.
Traces: secretsmanager-replication-unknown-own-region-and-pending-secret#teardown#11.

## Evidence
Cause 1 (secretsmanager-replicate-secret-to-regions-refuses-the-primary-region#task#2): $.Message expected "Invalid replica region.", got "Invalid AddReplicaRegions. The secret is already in us-west-2, so it can't be replicated there." (status 400 both sides; us-west-2 is this recording's Region, not part of the requirement).
Cause 2 (secretsmanager-replication-unknown-own-region-and-pending-secret#task#6): $.Message expected "Invalid replica region.", got "Invalid AddReplicaRegions. The secret is created in us-west-2, so it can't be replicated there."
Cause 3 (secretsmanager-remove-regions-from-replication-no-replica-region-accepted-primary-region-refused#task#6): expected HTTP 400 with {"__type": "InvalidParameterException", "Message": "Invalid replica region."}; got HTTP 200 with neither member.
Cause 4 (secretsmanager-replication-unknown-own-region-and-pending-secret#task#7): expected HTTP 200 with $.ARN and $.ReplicationStatus [{Region: <requested region>, Status: "InProgress", KmsKeyId: "alias/aws/secretsmanager"}]; got HTTP 400 with neither.
Cause 5 (#task#8): expected HTTP 200 with $.ARN and $.ReplicationStatus []; got HTTP 400.
Cause 6 (#teardown#11): expected HTTP 200; got HTTP 400.

## Steps to Reproduce
Cause 1: CreateSecret in the current Region, then ReplicateSecretToRegions(SecretId, AddReplicaRegions=[{Region: <the secret's own Region>}]).
Cause 2: CreateSecret(..., AddReplicaRegions=[{Region: <the creating Region>}]).
Cause 3: CreateSecret, then RemoveRegionsFromReplication(SecretId, RemoveReplicaRegions=[<the secret's own Region>]) — answers 200 instead of InvalidParameterException.
Cause 4: CreateSecret, then ReplicateSecretToRegions(SecretId, AddReplicaRegions=[{Region: <a different Region>}]) — refused 400.
Cause 5/6: after a successful replication, RemoveRegionsFromReplication(SecretId, RemoveReplicaRegions=[<that Region>]) on the task path and again on teardown — both refused 400.
