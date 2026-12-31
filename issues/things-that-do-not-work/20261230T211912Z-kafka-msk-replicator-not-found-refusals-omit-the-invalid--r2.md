Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.replicator-read-paths-report-clean-miss kafka.delete-nonexistent-resources-should-fail kafka.replicator-delete-transition kafka.update-replication-info-nonexistent-replicator-rejected
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.replicator-read-paths-report-clean-miss|run#8|AssertionError|assert describe_err == expected, f"describe: expected {expected!r}, got {describe_err!r}"
Issue-Key: kafka.delete-nonexistent-resources-should-fail|run#9|AssertionError|assert observed[label] == expected, f"{label}: expected {expected!r}, got {observed[label]!r}"
Issue-Key: kafka.replicator-delete-transition|run#14|AssertionError|assert redelete_message == "Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.", (
Issue-Key: kafka.update-replication-info-nonexistent-replicator-rejected|run#13|AssertionError|assert code_describe == expected_describe, f"expected {expected_describe!r}, got {code_describe!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 7c0949c7204595ab78142d840127067c89976030

# MSK replicator not-found refusals omit the 'Invalid parameter replicatorArn:' prefix from the NotFoundException message

> _Note: this issue was identified against the code base at commit `7c0949c7204595ab78142d840127067c89976030`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicator

## Description
Cause 1 of 1: Every MSK replicator read/delete path that refuses an unknown replicator ARN returns the right error code and status but the WRONG message text — it serves the bare generic not-found sentence instead of the replicator-specific one AWS words, which names the offending input member.

AWS: DescribeReplicator (GET /replication/v1/replicators/{ReplicatorArn}) and DeleteReplicator (DELETE /replication/v1/replicators/{ReplicatorArn}) both model NotFoundException (Smithy: services/service-com-amazonaws-kafka-kafka, DescribeReplicator/DeleteReplicator errors include NotFoundException, @httpError 404; ReplicatorArn is a required @httpLabel __string). The model does not fix the message text, so this is recorded behavior only: for a replicator ARN that was never issued — or one whose replicator has already been deleted — real MSK answers HTTP 404 with Error.Code 'NotFoundException' and Error.Message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' The fixed text of that message is 'Invalid parameter ' + <input member name> + ': The requested resource doesn’t exist.'; the only variable part is the input member name the refusal is attributed to ('replicatorArn' for both of these operations), and the sentence ends with a typographic apostrophe U+2019, not an ASCII '. MSK uses the un-prefixed form 'The requested resource doesn’t exist.' for its other resources (e.g. DeleteCluster, DeleteTopic, DeleteVpcConnection), so the prefix is specific to the replicator ARN paths, not a general decoration.

Emulator: for a well-formed but nonexistent replicator ARN, DescribeReplicator and DeleteReplicator return Code 'NotFoundException' with Message 'The requested resource doesn’t exist.' — the 'Invalid parameter replicatorArn: ' prefix is missing. The same bare message is served for a re-delete of an already-deleted replicator, and for the DescribeReplicator probe that follows a refused UpdateReplicationInfo. The code and status are correct; only the message diverges, identically on all of these paths, so one shared replicator not-found error constructor is producing it.

Why: a client that matches on the refusal message — operator tooling, CDK/CFN error surfacing, log scrapers, and parity tests that distinguish 'this ARN is not a replicator' from the generic resource miss — cannot tell which input member MSK blamed. Code alone does not carry that: MSK deliberately attributes the replicator miss to the replicatorArn parameter, and clients that reproduce AWS's wording in their own user-facing errors emit text that never matches what AWS produces.

Fix: the kafka replicator handlers' not-found error construction (the shared helper that builds the NotFoundException for a replicator-ARN lookup miss, used by DescribeReplicator, DeleteReplicator and the replicator lookup that backs UpdateReplicationInfo). It must emit the member-attributed message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' with U+2019, while leaving the generic 'The requested resource doesn’t exist.' in place for cluster, topic, channel, cluster-policy and VPC-connection misses, which the suite confirms are already correct.

Traces: kafka.replicator-read-paths-report-clean-miss (DescribeReplicator on a never-issued ARN), kafka.delete-nonexistent-resources-should-fail (DeleteReplicator on a never-issued ARN; the cluster/topic/VPC-connection cases in the same check pass), kafka.replicator-delete-transition (delete of an already-deleted replicator), kafka.update-replication-info-nonexistent-replicator-rejected (DescribeReplicator effect-absent probe after a refused UpdateReplicationInfo).

## Evidence
kafka.replicator-read-paths-report-clean-miss:
  AssertionError: describe: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')

kafka.delete-nonexistent-resources-should-fail:
  AssertionError: DeleteReplicator: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')

kafka.replicator-delete-transition:
  AssertionError: delete on an already-deleted replicator: message 'The requested resource doesn’t exist.'
  (expected 'Invalid parameter replicatorArn: The requested resource doesn’t exist.')

kafka.update-replication-info-nonexistent-replicator-rejected:
  AssertionError: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')

Expected (AWS): HTTP 404, Error.Code=NotFoundException, Error.Message='Invalid parameter replicatorArn: The requested resource doesn’t exist.' — fixed text 'Invalid parameter <member>: The requested resource doesn’t exist.', variable part = the input member name ('replicatorArn'), apostrophe U+2019.
Actual (emulator): HTTP 404, Error.Code=NotFoundException, Error.Message='The requested resource doesn’t exist.' — prefix absent.

Note the same checks confirm the un-prefixed form IS correct for DeleteCluster, DeleteTopic and DeleteVpcConnection, so the divergence is isolated to the replicator ARN paths.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Build a well-formed replicator ARN for a replicator that was never created, e.g. arn:aws:kafka:<region>:<account>:replicator/<name>/00000000-0000-0000-0000-000000000000-1 (ListReplicators first as a positive control: it returns a Replicators key, so the replicator surface is reachable).
3. Call DescribeReplicator(ReplicatorArn=<that ARN>). Observe HTTP 404 / NotFoundException with Message 'The requested resource doesn’t exist.'; AWS returns 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'
4. Call DeleteReplicator(ReplicatorArn=<that ARN>). Same divergence.
5. Create a replicator, delete it, wait for it to be gone, then call DeleteReplicator again on its ARN. Same divergence.
6. For contrast, call DeleteCluster/DeleteTopic/DeleteVpcConnection on never-issued ARNs: those correctly return the un-prefixed 'The requested resource doesn’t exist.'
