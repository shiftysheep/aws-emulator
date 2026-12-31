Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.update-connectivity-server-enforced
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.update-connectivity-server-enforced|run#4|AssertionError|assert err == _NOT_FOUND, f"expected {_NOT_FOUND!r}, got {err!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 6ad3be46a44a0c6bd2694636639ff6bdb541d676

# UpdateConnectivity on a nonexistent cluster is refused 403 AccessDeniedException (an unmodeled error) instead of 404 NotFoundException

> _Note: this issue was identified against the code base at commit `6ad3be46a44a0c6bd2694636639ff6bdb541d676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity

## Description
Cause 1 of 1: UpdateConnectivity against a well-formed MSK cluster ARN in the caller's OWN account that names no existing cluster is answered with a 403 AccessDeniedException blaming a missing resource-based policy, instead of AWS's 404 NotFoundException. Failing check: kafka.update-connectivity-server-enforced.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models UpdateConnectivity (PUT /v1/clusters/{ClusterArn}/connectivity) with exactly these errors: BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), ServiceUnavailableException(503), UnauthorizedException(401). There is no AccessDeniedException in the closure at all. For a cluster ARN that resolves to nothing, AWS answers 404 NotFoundException with the message 'The requested resource doesn’t exist.' (fixed text, no variable parts; note the typographic apostrophe U+2019). The recorded behavior shows the same contract for the follow-up DescribeCluster on the same ghost ARN.

Emulator: the call is refused before the cluster lookup with error code 'AccessDeniedException' and the message 'User: arn:aws:iam::<account>:user/<caller> is not authorized to perform: kafka:UpdateConnectivity on resource: <cluster ARN> because no resource-based policy allows the kafka:UpdateConnectivity action'. In that message only the fixed sentence frame is the emulator's; the principal ARN, the cluster ARN and the account are per-request values. The emulator credential is the account's own administrative caller, and MSK clusters carry no resource-based policy requirement for same-account callers, so no denial is warranted here — and even a genuine denial would have to be worded as one of the modeled errors (ForbiddenException/UnauthorizedException), never as an unmodeled AccessDeniedException.

Why: a client probing an MSK cluster ARN cannot distinguish 'this cluster does not exist' from 'I lack permission'. SDK/CLI retry and error-handling paths keyed on NotFoundException (and CloudFormation/CDK drift and cleanup logic, which treat 404 as 'already gone') never fire; worse, the unmodeled AccessDeniedException code is not in the operation's error union, so strongly typed SDKs fall through to a generic service error and the authorization story is reported as a permissions problem to operators who have full permissions.

Why (ordering): even where a denial is real, AWS decides existence for a same-account, fully authorized caller and answers 404; the emulator inverts that by running an authorization gate that requires a resource-based policy for resources it cannot find.

Fix: the kafka UpdateConnectivity handler's pre-dispatch authorization gate — it must not synthesize a resource-based-policy denial for a same-account caller, and the cluster lookup must run and raise the service's NotFoundException ('The requested resource doesn’t exist.', HTTP 404) for an ARN that resolves to no cluster. The error type used must come from the operation's modeled error set.

Related but NOT covering this: 20261029T175822Z-kafka-client-vpc-connection-surface-on-a-nonexistent-cluster.md reports the same not-found family for the client-VPC-connection operations, but with BadRequestException and for different operations; it does not carry this operation or this AccessDeniedException refusal.

Traces: kafka.update-connectivity-server-enforced (the check fails on the FIRST assertion, on UpdateConnectivity, so the DescribeCluster leg of the same contract is not yet exercised and must be confirmed in the same replay).

## Evidence
Check kafka.update-connectivity-server-enforced, replayed against the emulator:

  msk.update_connectivity(ClusterArn=<arn:aws:kafka:<region>:<account>:cluster/<name>/<uuid>-1 that does not exist>,
                          CurrentVersion="1",
                          ConnectivityInfo={"PublicAccess": {"Type": "SERVICE_PROVIDED_EIPS"}})

Expected (AWS, and the check's assertion):
  HTTP 404, Error.Code = 'NotFoundException'
  Error.Message = 'The requested resource doesn’t exist.'

Actual (emulator):
  Error.Code = 'AccessDeniedException'
  Error.Message = 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kafka:UpdateConnectivity on resource: arn:aws:kafka:us-west-2:000000000000:cluster/sim2real-behav-nonexistent-ca6aa2ea042e/00000000-0000-0000-0000-000000000000-1 because no resource-based policy allows the kafka:UpdateConnectivity action'

Runner output:
  AssertionError: expected ('NotFoundException', 'The requested resource doesn’t exist.'), got ('AccessDeniedException', 'User: ... is not authorized to perform: kafka:UpdateConnectivity ... because no resource-based policy allows the kafka:UpdateConnectivity action')

(The account id, region, cluster name and uuid above are per-run values from this recording, not part of the requirement; the requirement is the status, the code and the fixed message text.)

Model check: smithy_query(operation="UpdateConnectivity") lists errors BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), ServiceUnavailableException(503), UnauthorizedException(401) — 'AccessDeniedException' is not among them.

## Steps to Reproduce
1. Against the emulator, build a well-formed MSK cluster ARN in the caller's own account that names no existing cluster, e.g. arn:aws:kafka:<region>:<account>:cluster/<unused-name>/00000000-0000-0000-0000-000000000000-1
2. Call kafka UpdateConnectivity with ClusterArn=<that ARN>, CurrentVersion="1", ConnectivityInfo={"PublicAccess": {"Type": "SERVICE_PROVIDED_EIPS"}}.
3. Observe Error.Code == 'AccessDeniedException' with the 'no resource-based policy allows the kafka:UpdateConnectivity action' message; AWS answers HTTP 404 NotFoundException 'The requested resource doesn’t exist.'
4. Then call kafka DescribeCluster with the same ARN and confirm it too answers 404 NotFoundException 'The requested resource doesn’t exist.' (the second leg of the same check).
