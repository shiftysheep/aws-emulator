Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.update-connectivity-server-enforced
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.update-connectivity-server-enforced|run#4|AssertionError|assert err == _NOT_FOUND, f"expected {_NOT_FOUND!r}, got {err!r}"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 3d1bc811d433ef12db255db4fac515035bc7b186

# UpdateConnectivity on a nonexistent cluster is refused with AccessDeniedException (an unmodeled error) instead of NotFoundException

> _Note: this issue was identified against the code base at commit `3d1bc811d433ef12db255db4fac515035bc7b186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity

## Description
One root cause.

Cause 1 of 1 — UpdateConnectivity does not resolve its ClusterArn against cluster state; an unresolvable cluster ARN falls through to an authorization refusal instead of a not-found refusal.

AWS: Smithy kafka#UpdateConnectivity (PUT /v1/clusters/{ClusterArn}/connectivity, success 200) takes ClusterArn as a required httpLabel plus currentVersion (required) and connectivityInfo. Its modeled error list is BadRequestException (400), ForbiddenException (403), InternalServerErrorException (500), NotFoundException (404), ServiceUnavailableException (503), UnauthorizedException (401). 'AccessDeniedException' is NOT a modeled error of this operation, nor of the kafka service at all. Recorded behavior: a well-formed cluster ARN in the caller's own account and region that was never issued is refused with HTTP 404, Error.Code 'NotFoundException', Error.Message 'The requested resource doesn’t exist.' — that message is entirely fixed text for this error class (note the U+2019 apostrophe in "doesn’t"); it carries no values from the request or from state.

Emulator: the same call is refused with Error.Code 'AccessDeniedException' and the message 'User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: kafka:UpdateConnectivity on resource: <the requested cluster ARN> because no resource-based policy allows the kafka:UpdateConnectivity action' (the account id, principal and cluster ARN are the per-run values the emulator interpolates; the surrounding sentence is the emulator's own fixed text). So instead of resolving the ARN and reporting that the cluster does not exist, the emulator reports an authorization failure for a principal that is in fact authorized — and it does so with an error code the kafka model never defines. The check never reached its second assertion (DescribeCluster on the same ghost ARN must also answer NotFoundException / 'The requested resource doesn’t exist.'), so that arm is unverified and should be confirmed by the same replay.

Why: a client that targets a cluster which has been deleted (or whose ARN it mis-remembers) must be able to distinguish 'this cluster is gone' from 'you lack permission'. NotFoundException tells it to stop polling, re-resolve, or recreate; AccessDeniedException tells it to go fix IAM policy, which will never help. Worse, 'AccessDeniedException' is outside the operation's modeled error set, so SDK exception-type dispatch (botocore's exceptions.NotFoundException, the typed Rust/Java error enums) cannot match it at all and every not-found branch written against the model is dead code. Retry/backoff logic keyed on a 403-class refusal also diverges from AWS's 404-class refusal. Note the related open issue 20261029T175822Z-kafka-client-vpc-connection-surface-on-a-nonexistent-cluster.md reports the same failure to resolve a ghost ClusterArn on ListClientVpcConnections/RejectClientVpcConnection; it does not name UpdateConnectivity, so it does not cover this.

Fix: in the UpdateConnectivity handler (services/service-com-amazonaws-kafka-kafka/src/ops/update_connectivity.rs) resolve ClusterArn against cluster state before any authorization or mutation step, and refuse an unresolvable ARN with the service's NotFoundException (HTTP 404, Error.Code 'NotFoundException', Error.Message 'The requested resource doesn’t exist.'). The authorization shim must not be the thing that answers an ARN that names no cluster, and it must never emit an error code outside the kafka model's error set. Verify DescribeCluster on the same ARN answers the same NotFoundException.

Traces: kafka.update-connectivity-server-enforced.

## Evidence
Suite: simparity-behavioral-aws-v1 (239/277 passed). Service kafka 232/262.

[mismatch] kafka.update-connectivity-server-enforced
  check_kafka_update_connectivity_server_enforced.py, line 57:
  assert err == _NOT_FOUND, f"expected {_NOT_FOUND!r}, got {err!r}"
  AssertionError: expected ('NotFoundException', 'The requested resource doesn’t exist.'),
  got ('AccessDeniedException', 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: kafka:UpdateConnectivity on resource: arn:aws:kafka:us-west-2:000000000000:cluster/sim2real-behav-nonexistent-aefc32ad4cbd/00000000-0000-0000-0000-000000000000-1 because no resource-based policy allows the kafka:UpdateConnectivity action')

The account id 000000000000, the principal 'user/emulator' and the generated cluster name 'sim2real-behav-nonexistent-aefc32ad4cbd' are per-run values, not part of the requirement. The requirement is: HTTP 404, Error.Code 'NotFoundException', Error.Message exactly 'The requested resource doesn’t exist.'.

Model (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json): UpdateConnectivity errors = BadRequestException/ForbiddenException/InternalServerErrorException/NotFoundException/ServiceUnavailableException/UnauthorizedException. AccessDeniedException is absent.

The check's follow-up assertion — describe_cluster(ClusterArn=<same ghost ARN>) must also answer ('NotFoundException', 'The requested resource doesn’t exist.') — was never reached.

## Steps to Reproduce
1. Boot the emulator.
2. Build a well-formed cluster ARN in the caller's own account/region that was never issued, e.g. arn:aws:kafka:<region>:<account>:cluster/never-issued-<rand>/00000000-0000-0000-0000-000000000000-1
3. Call kafka.update_connectivity(ClusterArn=<that ARN>, CurrentVersion='1', ConnectivityInfo={'PublicAccess': {'Type': 'SERVICE_PROVIDED_EIPS'}}).
   Expect: HTTP 404, Error.Code 'NotFoundException', Error.Message 'The requested resource doesn’t exist.'
   Observe: Error.Code 'AccessDeniedException' with the 'is not authorized to perform: kafka:UpdateConnectivity' message.
4. Call kafka.describe_cluster(ClusterArn=<the same ARN>). Expect the same NotFoundException / 'The requested resource doesn’t exist.'
5. Re-replay kafka.update-connectivity-server-enforced.
