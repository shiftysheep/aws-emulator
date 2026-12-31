Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.replicator-read-paths-report-clean-miss kafka.replicator-delete-transition kafka.update-replication-info-nonexistent-replicator-rejected kafka.delete-nonexistent-resources-should-fail
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.replicator-read-paths-report-clean-miss|run#8|AssertionError|assert describe_err == expected, f"describe: expected {expected!r}, got {describe_err!r}"
Issue-Key: kafka.replicator-delete-transition|run#14|AssertionError|assert redelete_message == "Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.", (
Issue-Key: kafka.update-replication-info-nonexistent-replicator-rejected|run#13|AssertionError|assert code_describe == expected_describe, f"expected {expected_describe!r}, got {code_describe!r}"
Issue-Key: kafka.delete-nonexistent-resources-should-fail|run#9|AssertionError|assert observed[label] == expected, f"{label}: expected {expected!r}, got {observed[label]!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 073a12ac6dd4dd142d66c4efdf58e9560f0baf0a

# MSK replicator-ARN NotFoundException message omits the "Invalid parameter replicatorArn: " prefix on DescribeReplicator and DeleteReplicator

> _Note: this issue was identified against the code base at commit `073a12ac6dd4dd142d66c4efdf58e9560f0baf0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicator

## Description
Cause 1 of 1: the NotFoundException raised for an unknown replicator ARN carries the generic resource-missing message instead of MSK's replicator-specific, parameter-qualified message. Failing checks: kafka.replicator-read-paths-report-clean-miss, kafka.replicator-delete-transition, kafka.update-replication-info-nonexistent-replicator-rejected, kafka.delete-nonexistent-resources-should-fail.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka) models NotFoundException with httpError 404 on DescribeReplicator (GET /replication/v1/replicators/{ReplicatorArn}), DeleteReplicator (DELETE /replication/v1/replicators/{ReplicatorArn}) and UpdateReplicationInfo (PUT /replication/v1/replicators/{ReplicatorArn}/replication-info); ReplicatorArn is a required @httpLabel on all three. The model does not constrain the message string, so the message text here is recorded behavior only: for a replicator ARN that was never issued — or one whose replicator has already been deleted — real MSK refuses with HTTP 404, error code "NotFoundException", and the message

    Invalid parameter replicatorArn: The requested resource doesn’t exist.

That message has two parts. Fixed text: the prefix "Invalid parameter ", the separator ": ", and the sentence "The requested resource doesn’t exist." — whose apostrophe is the typographic U+2019 RIGHT SINGLE QUOTATION MARK, not ASCII U+0027. Variable part: the input member name whose value could not be resolved, rendered in the wire/lowerCamel spelling of the member — "replicatorArn" for these three operations, taken from the request member that carried the unresolvable ARN. The replicator ARN value itself is NOT echoed in the message. MSK's generic, unqualified "The requested resource doesn’t exist." is what other MSK resources (cluster, topic, channel, VPC connection, cluster policy) return; the replicator read/delete/update paths qualify theirs with the parameter name.

Emulator: the same 404/NotFoundException is returned, but the message is the unqualified "The requested resource doesn’t exist." — the "Invalid parameter replicatorArn: " qualification is missing entirely. Replay shows this identically on DescribeReplicator for a never-issued ARN (kafka.replicator-read-paths-report-clean-miss: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')), on DescribeReplicator after a rejected UpdateReplicationInfo against a bogus ARN (kafka.update-replication-info-nonexistent-replicator-rejected, same expected/got pair), on DeleteReplicator for a never-issued ARN (kafka.delete-nonexistent-resources-should-fail, label DeleteReplicator), and on a second DeleteReplicator of an already-deleted replicator (kafka.replicator-delete-transition: message 'The requested resource doesn’t exist.'). The status code and the error code are correct in every instance; only the message diverges. Note the emulator appears to route the replicator paths through the shared MSK not-found message used by cluster/topic/channel/VPC-connection, which is why the replicator-specific qualification is absent.

Why: clients and tooling that key off the message text cannot tell WHICH parameter of a replicator call was unresolvable. The parameter-qualified form is how MSK distinguishes "the replicatorArn you passed names nothing" from a not-found on some other ARN-bearing member of the same request (e.g. a source/target cluster ARN on UpdateReplicationInfo), so error-message matchers, operator runbooks and log-scrapers calibrated against real MSK mis-classify or fail to match. Tests and retry/abort logic that assert on the exact refusal text — including the U+2019 apostrophe — see a false negative against the emulator while passing against AWS, which is exactly the divergence that makes an emulator unusable as a pre-production gate.

Fix: belongs in the kafka service's replicator operation handlers — the not-found path of DescribeReplicator, DeleteReplicator and UpdateReplicationInfo's replicator lookup — where the NotFoundException is constructed. These paths should build the message from a replicator-specific template that prefixes "Invalid parameter " + the request's member name ("replicatorArn") + ": " ahead of the shared "The requested resource doesn’t exist." sentence, rather than reusing the unqualified shared MSK not-found message that the cluster/topic/channel/VPC-connection handlers return. Keep the 404 status and the "NotFoundException" code as they are, and preserve the U+2019 apostrophe in the trailing sentence. The already-deleted case must take the same path as the never-issued case, so the fix has to cover lookup misses against deleted replicators too, not only unknown ARNs.

Traces: kafka.replicator-read-paths-report-clean-miss (DescribeReplicator and DeleteReplicator on a bogus ARN), kafka.replicator-delete-transition (re-delete of a deleted replicator), kafka.update-replication-info-nonexistent-replicator-rejected (DescribeReplicator after the rejected update), kafka.delete-nonexistent-resources-should-fail (the DeleteReplicator label; the other Delete* labels in that check expect the unqualified message and are unaffected).

Not covered by any open issue: the open kafka issues 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md, 20261217T113817Z-kafka-msk-in-vpc-addressing-and-the-cross-cluster.md and 20261228T052728Z-kafka-msk-control-plane-state-machines-never-settle-cluster.md concern replicator lifecycle settling and in-VPC addressing, not the text of the replicator not-found refusal.

## Evidence
Expected (real MSK), for every replicator-ARN miss on DescribeReplicator / DeleteReplicator:
  HTTP 404
  Error.Code    = "NotFoundException"
  Error.Message = "Invalid parameter replicatorArn: The requested resource doesn’t exist."
      fixed text: "Invalid parameter " ... ": " ... "The requested resource doesn’t exist." (U+2019 apostrophe)
      variable:   the offending input member's wire name, here "replicatorArn"

Actual (emulator), all four checks:
  HTTP 404
  Error.Code    = "NotFoundException"            <- correct
  Error.Message = "The requested resource doesn’t exist."   <- prefix missing

Replay assertions:
- kafka.replicator-read-paths-report-clean-miss, check_kafka_replicator_read_paths_report_clean_miss.py:47 ->
  AssertionError: describe: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
- kafka.update-replication-info-nonexistent-replicator-rejected, check_kafka_update_replication_info_nonexistent_replicator_rejected.py:59 ->
  AssertionError: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
- kafka.delete-nonexistent-resources-should-fail, check_kafka_delete_nonexistent_resources_should_fail.py:95 ->
  AssertionError: DeleteReplicator: expected ('NotFoundException', 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'), got ('NotFoundException', 'The requested resource doesn’t exist.')
- kafka.replicator-delete-transition, check_kafka_replicator_delete_transition.py:423 ->
  AssertionError: delete on an already-deleted replicator: message 'The requested resource doesn’t exist.'

Model grounding: DescribeReplicator / DeleteReplicator / UpdateReplicationInfo each bind NotFoundException with httpError 404 and take ReplicatorArn as a required @httpLabel; no message constraint is modeled, so the message text above is from recorded MSK behavior.

## Steps to Reproduce
1. Boot the emulator and point a kafka client at it.
2. Build a replicator ARN that was never issued, e.g.
   arn:aws:kafka:<region>:<account>:replicator/<name>/00000000-0000-0000-0000-000000000000-1
3. Call DescribeReplicator(ReplicatorArn=<that ARN>). Observe HTTP 404 with
   Code=NotFoundException and Message="The requested resource doesn’t exist.";
   AWS returns Message="Invalid parameter replicatorArn: The requested resource doesn’t exist."
4. Call DeleteReplicator(ReplicatorArn=<that ARN>). Same divergence.
5. For the already-deleted variant: CreateReplicator, wait for it to be deletable,
   DeleteReplicator once, then DeleteReplicator again on the same ARN. The second
   delete returns the unqualified message instead of the parameter-qualified one.
6. Re-replay to confirm: kafka.replicator-read-paths-report-clean-miss,
   kafka.replicator-delete-transition,
   kafka.update-replication-info-nonexistent-replicator-rejected,
   kafka.delete-nonexistent-resources-should-fail.
