Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.scram-associate-invalid-arn-rejected
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.scram-associate-invalid-arn-rejected|run#5|AssertionError|assert malformed == ("BadRequestException", "The provided secret ARN is invalid."), (
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 07231bc57ed966c38374c47dc990558ef6cb80ef

# BatchAssociateScramSecret validates cluster existence before the secret ARN format, so a malformed SecretArn returns NotFoundException instead of BadRequestException

> _Note: this issue was identified against the code base at commit `07231bc57ed966c38374c47dc990558ef6cb80ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateScramSecret

## Description
Cause 1 of 1: BatchAssociateScramSecret performs its input validation in the wrong order. The emulator resolves ClusterArn against state first and short-circuits with a not-found refusal, so a SecretArnList entry that is not a Secrets Manager ARN at all is never examined and the caller is told the cluster is missing rather than that its secret ARN is malformed.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) binds BatchAssociateScramSecret to POST /v1/clusters/{ClusterArn}/scram-secrets with required members ClusterArn (@httpLabel) and SecretArnList (jsonName secretArnList), and models both BadRequestException (httpError 400) and NotFoundException (httpError 404). The model does not state the precedence between them, so the ordering is recorded behavior only: real AWS rejects a SecretArnList entry that is not a Secrets Manager ARN with HTTP 400, Error.Code "BadRequestException" and Error.Message "The provided secret ARN is invalid.", and it does so even when ClusterArn names a cluster that does not exist — i.e. the secret-ARN syntax check runs ahead of cluster resolution. Only when every SecretArnList entry is well formed does the missing cluster surface, as HTTP 404 with Error.Code "NotFoundException" and Error.Message "The requested resource doesn’t exist." (the ’ is U+2019, a right single quotation mark, not an ASCII apostrophe). Both messages are entirely fixed text with no variable parts: neither interpolates the cluster ARN, the secret ARN, the account or the region.

Emulator: for a request carrying a well-formed but nonexistent cluster ARN and SecretArnList=["not-a-secrets-manager-arn"], the emulator answers with Error.Code "NotFoundException" and Error.Message "The requested resource doesn’t exist." — the missing-cluster refusal — where AWS answers BadRequestException / "The provided secret ARN is invalid.". The second leg of the same check (well-formed secret ARN against the same nonexistent cluster) is the one that legitimately expects NotFoundException, so the emulator is collapsing two distinct refusal classes onto the not-found one.

Why: a client cannot distinguish a typo or wrong-service ARN in its secret list from a cluster that is gone. Code that retries or re-resolves on NotFoundException (recreate/look up the cluster, then retry) will loop or fail confusingly against an input defect that no amount of cluster provisioning fixes, and the 404 vs 400 difference also misleads generic retry classifiers, which treat a not-found as a resource-state problem rather than a caller-input problem.

Fix: the validation ordering in the BatchAssociateScramSecret handler — its request validation must syntactically validate every SecretArnList element as a Secrets Manager ARN (and emit BadRequestException / "The provided secret ARN is invalid." with HTTP 400 on the first malformed one) before it looks ClusterArn up in state and emits the NotFoundException / "The requested resource doesn’t exist." refusal with HTTP 404.

Traces: kafka.scram-associate-invalid-arn-rejected.

## Evidence
Check kafka.scram-associate-invalid-arn-rejected (verdict: mismatch).

Request: batch_associate_scram_secret(ClusterArn="arn:aws:kafka:<region>:<account>:cluster/<nonexistent-name>/00000000-0000-0000-0000-000000000000-1", SecretArnList=["not-a-secrets-manager-arn"]). (A preceding list_kafka_versions() positive control succeeds, so the client, credentials and service are healthy.)

Expected (AWS): HTTP 400, Error.Code="BadRequestException", Error.Message="The provided secret ARN is invalid." — fixed text, no interpolated values.

Actual (emulator): Error.Code="NotFoundException", Error.Message="The requested resource doesn’t exist."

Assertion from the replay:
  File "check_kafka_scram_associate_invalid_arn_rejected.py", line 55, in run
    assert malformed == ("BadRequestException", "The provided secret ARN is invalid.")
  AssertionError: malformed secret ARN must be BadRequestException, got ('NotFoundException', 'The requested resource doesn’t exist.')

The check's second leg — the same nonexistent ClusterArn with a well-formed "arn:aws:secretsmanager:<region>:<account>:secret:AmazonMSK_<name>-AbCdEf" — does expect ('NotFoundException', 'The requested resource doesn’t exist.'), confirming the 404 refusal itself is correct and only its precedence over the secret-ARN syntax check is wrong.

No open kafka issue covers this: the six open MSK issues (20261114T065925Z-..., 20261125T225220Z-..., 20261206T000000Z-..., 20261210T220840Z-..., 20261213T231739Z-..., 20261219T085635Z-...) all concern asynchronous lifecycles/bring-up never settling inside a budget, not control-plane refusal classification.

## Steps to Reproduce
1. Boot the emulator and point a kafka client at it.
2. Sanity-check the client: kafka.list_kafka_versions() — succeeds.
3. Build a well-formed MSK cluster ARN for a cluster that was never created, e.g. arn:aws:kafka:<region>:<account>:cluster/<unique-nonexistent-name>/00000000-0000-0000-0000-000000000000-1
4. Call kafka.batch_associate_scram_secret(ClusterArn=<that ARN>, SecretArnList=["not-a-secrets-manager-arn"]).
5. Observe the raised ClientError: the emulator reports Error.Code "NotFoundException" with message "The requested resource doesn’t exist." (HTTP 404). AWS reports Error.Code "BadRequestException" with message "The provided secret ARN is invalid." (HTTP 400), because the secret-ARN syntax check precedes cluster resolution.
6. Control: repeat step 4 with a well-formed secret ARN, e.g. SecretArnList=["arn:aws:secretsmanager:<region>:<account>:secret:AmazonMSK_<name>-AbCdEf"]. Both AWS and the emulator return NotFoundException / "The requested resource doesn’t exist." here, isolating the divergence to the malformed-secret case.
