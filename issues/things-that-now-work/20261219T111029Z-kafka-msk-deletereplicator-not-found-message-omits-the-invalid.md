Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-operate-on-nonexistent-replicator
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-operate-on-nonexistent-replicator kafka-replicator-crud-notfound-error-paths
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DeleteReplicator|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 6364bd06c610d36e6c866813259b04565c27e09a

# MSK DeleteReplicator not-found message omits the "Invalid parameter replicatorArn: " prefix

> _Note: this issue was identified against the code base at commit `6364bd06c610d36e6c866813259b04565c27e09a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteReplicator

## Description
ONE net-new root cause from the wire replay of simparity-wire-aws-v1, in the kafka (MSK) service. The replay report marks this divergence with NO stub_path and an EMPTY owned_by, so no open issue carries its replay key.

Cause 1 of 1: the NotFoundException DeleteReplicator raises for a replicator ARN that resolves to nothing carries only the bare sentence, without the 'Invalid parameter replicatorArn: ' prefix AWS puts on this error class.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DeleteReplicator as DELETE /replication/v1/replicators/{ReplicatorArn} (ReplicatorArn a required @httpLabel, CurrentVersion an httpQuery), with NotFoundException (errorKind client, httpError 404) among its errors; NotFoundException's members are invalidParameter and message. The message TEXT is recorded behavior only: for a well-formed replicator ARN in the caller's own account and region that holds no replicator (never issued, or already deleted), MSK answers HTTP 404 / NotFoundException with the message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' FIXED text of that template: 'Invalid parameter ' + ': ' + 'The requested resource doesn’t exist.' (typographic apostrophe U+2019, not ASCII). The ONLY variable part is the offending request member name taken from the request — 'replicatorArn' on the replicator-keyed paths. The ARN itself, the replicator name, the account id, the region and the uuid do NOT appear in the message. The cluster/topic/channel/vpc-connection-keyed not-found paths answer the BARE sentence 'The requested resource doesn’t exist.' (which the corpus asserts and the emulator already gets right), so the prefix is specific to the replicatorArn-keyed refusals and must NOT be applied globally.

Emulator: the HTTP status (404) and the error class (NotFoundException) are correct, but the message is the bare 'The requested resource doesn’t exist.' on the DeleteReplicator miss — both on a never-issued ARN and on an already-deleted replicator.

Why: for a refusal the status, the error code and the error message are all requirements, and here the message is the ONLY discriminator — every replicator, cluster, topic and channel miss shares status 404 and class NotFoundException. A client that distinguishes a replicator miss from a cluster/topic miss by message text (delete-if-exists logic, SDK wrappers, runbooks, log-based alerting, wire-assertion tests) cannot make the distinction the prefix carries, and sees a sentence real MSK never produces for a replicator ARN.

Fix: the replicator not-found construction in the kafka crate's replicator handlers / shared error layer — the ReplicatorArn resolution path behind DeleteReplicator — so the replicatorArn-keyed 404 renders 'Invalid parameter replicatorArn: ' + the fixed sentence while the cluster/topic/channel/vpc-connection paths keep the bare sentence.

Adjacent OPEN issues that do NOT cover this step (named, not relied on): 20261218T080144Z-kafka-msk-resource-refusals-regress-on-the-wire-updateconnectivity.md re-files the same prefix for DescribeReplicator and UpdateConnectivity from this same wire corpus, but its replay keys are the DescribeReplicator/UpdateConnectivity steps, which is why the DeleteReplicator cluster comes back unowned here; 20261219T085635Z-kafka-reopens-msk-replicator-keyed-notfoundexception-message-again-omits.md describes the same construction but carries BEHAVIORAL check ids (kafka.delete-nonexistent-resources-should-fail, kafka.replicator-delete-transition, ...), not this fixture step's replay key. The resolved 20261214T101811Z-kafka-msk-deletereplicator-not-found-message-carries-an-invalid.md asserted the OPPOSITE for DeleteReplicator (bare message plus 'replicatorArn' in the modeled invalidParameter member) and, being resolved, covers nothing. A fix satisfying every corpus must populate invalidParameter = 'replicatorArn' AND keep the prefix on the replicator-keyed message — do not resolve it by deleting the prefix again.

Requirement vs per-run values: REQUIRED are HTTP 404, error class NotFoundException, and the message whose fixed text is 'Invalid parameter <member>: The requested resource doesn’t exist.' with <member> interpolated from the request ('replicatorArn'), apostrophe U+2019. NOT requirements: the replicator name, account id, region or uuid inside the ARN under test, the request id, timestamps, or the host and port of any single recorded run.

Traces: kafka-operate-on-nonexistent-replicator#task#3, kafka-replicator-crud-notfound-error-paths#task#4.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 342 steps total, 306 passed, 36 mismatched, 0 errored, 0 blocked, score 89.5%; bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the data listener accepts). 22 divergence clusters, of which this is the only one carrying neither stub_path nor owned_by.

kafka-operate-on-nonexistent-replicator#task#3 (DeleteReplicator), expected_status 404 -> actual_status 404, affected_count 2 (also kafka-replicator-crud-notfound-error-paths#task#4):
  $.message: value_mismatch (expected 'Invalid parameter replicatorArn: The requested resource doesn’t exist.', got 'The requested resource doesn’t exist.')

divergence_key: service=kafka|DeleteReplicator|status=404->404|keys=$.message

Expected: HTTP 404, x-amzn-errortype NotFoundException, message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'
Actual:   HTTP 404, x-amzn-errortype NotFoundException, message 'The requested resource doesn’t exist.'
Fixed text of the expected message: 'Invalid parameter ' + ': ' + 'The requested resource doesn’t exist.'; the sole variable part is the request member name 'replicatorArn'.

Model evidence (smithy_query, services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): DeleteReplicator DELETE /replication/v1/replicators/{ReplicatorArn}, success code 200, input {ReplicatorArn: __string @httpLabel @required, CurrentVersion: __string @httpQuery 'currentVersion'}, errors BadRequestException(400) / ForbiddenException(403) / NotFoundException(404) / TooManyRequestsException(429) / UnauthorizedException(401) / InternalServerErrorException(500) / ServiceUnavailableException(503). The message text itself is not modeled, hence 'recorded behavior only'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with the kafka service mounted, then replay simparity-wire-aws-v1.
2. Build a well-formed replicator ARN in the caller's own account and region for which no replicator exists: arn:aws:kafka:<region>:<account>:replicator/<name>/<uuid>.
3. Send DELETE /replication/v1/replicators/{that ARN}. Assert HTTP 404, header x-amzn-errortype 'NotFoundException', body message exactly 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' (apostrophe U+2019, not ASCII), and the modeled invalidParameter member set to 'replicatorArn'.
4. Repeat on an already-deleted replicator (create, delete, wait until gone, delete again) and assert the identical status, error class and message.
5. Confirm no regression on the neighbours: DeleteCluster / DeleteTopic / DeleteChannel / DeleteVpcConnection on never-issued ARNs must still answer the BARE 'The requested resource doesn’t exist.', and DeleteConfiguration must still answer BadRequestException 'Configuration ARN does not exist.' — the prefix belongs only to the replicatorArn-keyed refusals.
6. Re-replay these wire steps: kafka-operate-on-nonexistent-replicator#task#3 and kafka-replicator-crud-notfound-error-paths#task#4.
7. Also re-replay the DescribeReplicator steps owned by 20261218T080144Z (kafka-create-replicator-nonexistent-clusters#task#5, kafka-operate-on-nonexistent-replicator#task#1, kafka-replicator-create-describe-delete-lifecycle#task#7, kafka-replicator-crud-notfound-error-paths#task#2) so the same shared construction is not flipped in the opposite direction by this edit.
