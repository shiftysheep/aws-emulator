Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-batch-associate-malformed-secret-arn
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-batch-associate-malformed-secret-arn kafka-list-assessment-findings-max-results-range kafka-replicator-not-found-and-validation-errors kafka-replicator-notfound-errors kafka-replicator-notfound-paths kafka-update-connectivity-server-enforced
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|BatchAssociateScramSecret|4xx->4xx|$.invalidParameter
Issue-Key: kafka|BatchAssociateScramSecret|4xx->4xx|$.message
Issue-Key: kafka|BatchAssociateScramSecret|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|BatchAssociateScramSecret|4xx->4xx|status
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|ListAssessmentFindings|4xx->4xx|status
Issue-Key: kafka|DescribeReplicator|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.invalidParameter
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|status
Issue-Related: 20261217T075519Z-kafka-msk-list-pagination-maxresults-refusals-omit-invalidparameter-and.md
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 3c0d920999ce36e6cd21780e9562ac4097bd871c

# MSK refusal selection diverges: wrong error class, invalidParameter and message on not-found and range checks (4 causes)

> _Note: this issue was identified against the code base at commit `3c0d920999ce36e6cd21780e9562ac4097bd871c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateScramSecret

## Description
Four root causes, all in how the MSK (kafka) surface CHOOSES and WORDS its refusal when a request names a resource that does not exist or carries an out-of-range page size. In every case the emulator answers a different error class, a different `invalidParameter` or a different `message` than AWS does; three of the four also answer a different HTTP status class, so SDK typed-error dispatch and any not-found branch written against the model never match. All four kafka error shapes involved (NotFoundException 404, BadRequestException 400, ForbiddenException 403) are modelled with exactly two members, `invalidParameter` ('The parameter that caused the error.') and `message` ('The description of the error.'), so BOTH are part of the wire contract, not decoration.

Cause 1 of 4 — BatchAssociateScramSecret resolves the secret ARN syntax before it resolves the cluster, so a ghost cluster is refused as a bad parameter.
AWS: Smithy kafka#BatchAssociateScramSecret (POST /v1/clusters/{ClusterArn}/scram-secrets, success 200; ClusterArn required @httpLabel, SecretArnList required). Modeled errors: BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), ServiceUnavailableException(503), TooManyRequestsException(429), UnauthorizedException(401). Recorded behavior: a request whose ClusterArn names no cluster is refused HTTP 404, x-amzn-errortype 'NotFoundException', invalidParameter 'clusterArn', message 'The requested resource doesn’t exist.' — that message is entirely fixed text for this error class (note the U+2019 apostrophe in "doesn’t") and carries no request or state values; `invalidParameter` is the member name of the offending input, here the fixed token 'clusterArn'. The malformed entries in SecretArnList are NOT reported, because resource resolution precedes member-level validation for this operation.
Emulator: answers HTTP 400, x-amzn-errortype 'BadRequestException', invalidParameter 'secretArnList', message 'The provided secret ARN is invalid.' (the emulator's own prose).
Why: a client cannot tell 'the cluster is gone' (stop polling / re-resolve / recreate) from 'my secret ARNs are malformed' (fix the argument). The 400/BadRequestException branch is retried with corrected secrets forever against a cluster that will never exist.
Fix: the BatchAssociateScramSecret handler must resolve ClusterArn against cluster state BEFORE validating SecretArnList, and refuse an unresolvable ARN with NotFoundException as above.
Traces: kafka-batch-associate-malformed-secret-arn#task#1.

Cause 2 of 4 — ListAssessmentFindings applies the opposite precedence: it resolves the assessment before range-checking maxResults, so an out-of-range page size is reported as a missing resource.
AWS: Smithy kafka#ListAssessmentFindings (GET /v1/clusters/{ClusterArn}/assessments/{AssessmentArn}/findings); MaxResults targets __integerMin1Max500 with @range min 1 max 500. Recorded behavior: a maxResults outside [1,500] is refused HTTP 400 with invalidParameter 'maxResults' and message 'maxResults must be between 1 and 500.' — fixed text whose variable parts are the member name and the model's own range bounds (1 and 500 for this member), not values from one run. Query-parameter range validation happens before the AssessmentArn/ClusterArn are resolved.
Emulator: answers HTTP 404, x-amzn-errortype 'NotFoundException', invalidParameter 'assessmentArn', message 'The requested resource doesn’t exist.' — i.e. it resolves the resource first and never reports the real defect in the request.
Why: the caller's bug is a page size its own SDK will keep sending; being told the assessment does not exist sends it to re-resolve a resource that is fine, and a paginator that lowers maxResults on a 400 never gets the signal.
Fix: in the ListAssessmentFindings handler, range-check MaxResults against the model's @range (1..500) and emit BadRequestException with invalidParameter 'maxResults' before any assessment/cluster lookup.
Traces: kafka-list-assessment-findings-max-results-range#task#3.

Cause 3 of 4 — DescribeReplicator's not-found message is prefixed with the emulator's own 'Invalid parameter <member>: ' preamble.
AWS: Smithy kafka#DescribeReplicator (GET /replication/v1/replicators/{ReplicatorArn}); NotFoundException(404) is modeled. Recorded behavior: an unresolvable ReplicatorArn is refused HTTP 404 / 'NotFoundException' with message exactly 'The requested resource doesn’t exist.' — 100% fixed text for this error class, no interpolated member name, ARN or id. The offending member is reported in `invalidParameter`, which is precisely why the message does not repeat it.
Emulator: returns the correct 404 and error code but the message 'Invalid parameter replicatorArn: The requested resource doesn’t exist.' — AWS's fixed text with a non-AWS prefix glued on ('Invalid parameter ' + the member name + ': ').
Why: message text is a wire requirement; clients and test suites that match the documented not-found message (exact compare or prefix match) fail, and log/alarm rules keyed on it miss. It also mislabels a missing resource as an invalid parameter.
Fix: in the shared kafka error serializer / not-found helper, emit the not-found message verbatim and carry the member name in `invalidParameter` only — never splice the member name into `message`. Same defect will show on every operation routed through that helper.
Traces: kafka-replicator-not-found-and-validation-errors#task#1 (cluster members: kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1).

Cause 4 of 4 — UpdateConnectivity never resolves ClusterArn, so a ghost cluster falls through to an authorization refusal carrying an error code the kafka model does not define.
AWS: Smithy kafka#UpdateConnectivity (PUT /v1/clusters/{ClusterArn}/connectivity, success 200). Modeled errors: BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), ServiceUnavailableException(503), UnauthorizedException(401) — 'AccessDeniedException' is NOT among them, nor anywhere in the kafka model. Recorded behavior: a well-formed but never-issued cluster ARN in the caller's own account/region is refused HTTP 404, 'NotFoundException', invalidParameter 'clusterArn', message 'The requested resource doesn’t exist.' (fixed text).
Emulator: answers HTTP 403, x-amzn-errortype 'AccessDeniedException', no `invalidParameter` at all, and the message 'User: <caller principal ARN> is not authorized to perform: kafka:UpdateConnectivity on resource: <requested cluster ARN> because no resource-based policy allows the kafka:UpdateConnectivity action' — the principal and cluster ARN are per-run interpolations; the surrounding sentence is the emulator's own text, not AWS's for this situation.
Why: the caller is in fact authorized; it is told to go fix IAM, which can never help, instead of being told the cluster is gone. Because AccessDeniedException is outside the operation's modeled error set, typed SDK dispatch (botocore exceptions.NotFoundException, the typed Rust/Java error enums) cannot match it, so every not-found branch written against the model is dead code, and 403-class retry/backoff diverges from AWS's 404-class refusal.
Fix: the UpdateConnectivity handler must resolve ClusterArn against cluster state before the authorization shim or any mutation, and refuse an unresolvable ARN with NotFoundException (404, invalidParameter 'clusterArn'). The authorization shim must never answer an ARN that names no cluster, and must never emit a code outside the kafka model's error set.
Related open issue 20261224T173105Z-kafka-updateconnectivity-on-a-nonexistent-cluster-is-refused-with.md reports the same behavior from the BEHAVIORAL suite, but it carries no wire replay key for this fixture step, so this wire cause is filed here and must be re-replayed against kafka-update-connectivity-server-enforced#task#1. Open issue 20261029T175822Z-kafka-client-vpc-connection-surface-on-a-nonexistent-cluster.md reports the same ghost-ClusterArn failure on ListClientVpcConnections/RejectClientVpcConnection and does not name these operations, so it does not cover them.
Traces: kafka-update-connectivity-server-enforced#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 342 steps, 319 passed, 23 mismatched, score 93.3%; 14 divergence clusters, all service 'kafka'. The four clusters below are the ones with no stub_path and no owning issue.

1) kafka-batch-associate-malformed-secret-arn#task#1 — BatchAssociateScramSecret
   status: expected 404, got 400
   $headers.x-amzn-errortype: expected 'NotFoundException', got 'BadRequestException'
   $.invalidParameter: expected 'clusterArn', got 'secretArnList'
   $.message: expected 'The requested resource doesn’t exist.', got 'The provided secret ARN is invalid.'

2) kafka-list-assessment-findings-max-results-range#task#3 — ListAssessmentFindings
   status: expected 400, got 404
   $headers.x-amzn-errortype: got 'NotFoundException' (expected a 400-class error shape)
   $.invalidParameter: expected 'maxResults', got 'assessmentArn'
   $.message: expected 'maxResults must be between 1 and 500.', got 'The requested resource doesn’t exist.'

3) kafka-replicator-not-found-and-validation-errors#task#1 — DescribeReplicator (status 404 correct)
   $.message: expected 'The requested resource doesn’t exist.', got 'Invalid parameter replicatorArn: The requested resource doesn’t exist.'
   Same cluster: kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1.

4) kafka-update-connectivity-server-enforced#task#1 — UpdateConnectivity
   status: expected 404, got 403
   $headers.x-amzn-errortype: got 'AccessDeniedException' (not a modeled kafka error)
   $.invalidParameter: expected 'clusterArn', got None (member absent)
   $.message: expected 'The requested resource doesn’t exist.', got 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kafka:UpdateConnectivity on resource: arn:aws:kafka:us-west-2:000000000000:cluster/<generated-name>/<uuid>-1 because no resource-based policy allows the kafka:UpdateConnectivity action'

Per-run values in the above (account id 000000000000, principal 'user/emulator', generated cluster/assessment/replicator names and uuids, hosts and request ids) are NOT part of any requirement. The requirements are the HTTP status, the error code, the `invalidParameter` member name, and the message text: 'The requested resource doesn’t exist.' is wholly fixed text; 'maxResults must be between 1 and 500.' is fixed text whose variable parts are the member name and the model's @range bounds (__integerMin1Max500 => 1 and 500).

Model (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): NotFoundException/BadRequestException/ForbiddenException each declare members invalidParameter + message; AccessDeniedException is not defined anywhere in the kafka model; ListAssessmentFindings.MaxResults -> __integerMin1Max500 @range{min:1,max:500}.

## Steps to Reproduce
Boot the emulator and replay the kafka wire fixtures, or reproduce by hand:

Cause 1: POST /v1/clusters/<a well-formed cluster ARN in the caller's account/region that was never issued>/scram-secrets with a secretArnList containing a malformed secret ARN. Expect 404 / NotFoundException / invalidParameter 'clusterArn' / 'The requested resource doesn’t exist.'; observe 400 / BadRequestException / invalidParameter 'secretArnList' / 'The provided secret ARN is invalid.'. Re-replay kafka-batch-associate-malformed-secret-arn#task#1.

Cause 2: GET /v1/clusters/<clusterArn>/assessments/<assessmentArn>/findings?maxResults=<a value outside 1..500> with an assessmentArn that does not exist. Expect 400 with invalidParameter 'maxResults' and 'maxResults must be between 1 and 500.'; observe 404 / NotFoundException / invalidParameter 'assessmentArn'. Re-replay kafka-list-assessment-findings-max-results-range#task#3.

Cause 3: GET /replication/v1/replicators/<a replicator ARN that was never issued>. Expect 404 with message exactly 'The requested resource doesn’t exist.'; observe the same status with 'Invalid parameter replicatorArn: ' prefixed. Re-replay kafka-replicator-not-found-and-validation-errors#task#1 (and kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1).

Cause 4: PUT /v1/clusters/<a never-issued cluster ARN>/connectivity with currentVersion '1' and a connectivityInfo body. Expect 404 / NotFoundException / invalidParameter 'clusterArn' / 'The requested resource doesn’t exist.'; observe 403 / AccessDeniedException with the 'is not authorized to perform: kafka:UpdateConnectivity' message and no invalidParameter. Re-replay kafka-update-connectivity-server-enforced#task#1.
