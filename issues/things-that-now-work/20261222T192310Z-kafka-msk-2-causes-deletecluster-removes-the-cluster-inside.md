Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.topic-reassignment-refused-on-single-broker-type-cluster kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DescribeClusterV2|NotFoundException
Issue-Key: kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster|run#37|AssertionError|assert host.endswith(f":{_TLS_PORT}"), f"TLS bootstrap host {host!r} is not on 9094"
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: d353f30706f37090a47c760f2e3a5df6e7e6730e

# MSK: 2 causes — DeleteCluster removes the cluster inside the call (no DELETING window; DescribeClusterV2 answers 404), and the TLS bootstrap brokers are advertised on an ephemeral port instead of 9094

## Resolution

Cause 1 (the missing `DELETING` window) is FIXED: an accepted `DeleteCluster` now moves the
cluster to `DELETING` and keeps it resolvable — `DescribeCluster`, `DescribeClusterV2`,
`ListClusters` and `ListClustersV2` all report that state — until the clock owes its removal,
and only then do the readers answer `NotFoundException`. Its key
(`kafka|DescribeClusterV2|NotFoundException`) replays as fixed, and the whole check
`kafka.topic-reassignment-refused-on-single-broker-type-cluster` passes end to end.

Cause 2 (the TLS bootstrap port) is NOT fixed and its key
(`kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster|run#37|AssertionError|...`)
still fails. It is blocked on the core, not on this service: the control plane must report the
host and port the core's listener was bound at (`vendor/engine/src/lib.rs`, "the service never
binds a socket, chooses a port, or configures TLS itself — the core owns the socket, TLS and bind
interface and returns the host and port to report in the control plane's endpoint fields"), and
`vendor/server/src/listeners.rs` has no bind that takes an address or a port, so no listener of
this emulator can accept a connection on 9094 and a bootstrap string carrying it would announce an
address nothing answers at. The documented access-method ports ARE served where they can be: every
broker node answers its own `b-<id>.<cluster>` name on 9092/9094/9096/9098, asserted by
`services/service-com-amazonaws-kafka-kafka/tests/all/broker_answers_the_access_method_port.rs`.
What the core would need: a bind taking a caller-named loopback address and port (e.g.
`Listeners::tcp_plaintext_on(addr, handler)`), so each cluster's access method can be opened on
that method's documented port at an address of its own and published there.

> _Note: this issue was identified against the code base at commit `d353f30706f37090a47c760f2e3a5df6e7e6730e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCluster

## Description
TWO net-new root causes on the emulated kafka (MSK) surface, bundled into one issue because both belong to the kafka service. These are the only two failing checks under the `### kafka` heading in this replay that the report marks neither ALREADY FILED nor OWNED by an open issue; every other kafka / cloudformation__kafka / kafka__lambda / kafka__logs__s3 failure in this sweep carried an owner and was skipped.

=== Cause 1 of 2: DeleteCluster unregisters the cluster inside the call, so there is no DELETING window — the very next DescribeClusterV2 answers 404 NotFoundException instead of 200 with State=DELETING ===
Failing check: kafka.topic-reassignment-refused-on-single-broker-type-cluster.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) models DeleteCluster as DELETE /v1/clusters/{ClusterArn}, success 200, output {clusterArn, state: ClusterState}; ClusterState enumerates ACTIVE | CREATING | DELETING | FAILED | HEALING | MAINTENANCE | REBOOTING_BROKER | UPDATING, and DELETING exists precisely because the deletion is asynchronous. DescribeClusterV2 is GET /api/v2/clusters/{ClusterArn}, success 200 with clusterInfo, errors BadRequestException 400 / ForbiddenException 403 / NotFoundException 404 / UnauthorizedException 401 / InternalServerErrorException 500. The post-delete window itself is recorded behavior only: on AWS DeleteCluster returns State=DELETING and the cluster REMAINS readable — DescribeCluster/DescribeClusterV2 keep answering 200 with ClusterInfo.State = DELETING — until the deletion actually completes, after which, and only then, the reads answer 404 NotFoundException. The requirement is that a read taken immediately after an accepted DeleteCluster resolves the cluster and reports DELETING; the wall-clock length of the window, the cluster name, ARN and uuid are per-run values and are not requirements.
Emulator: the handler removes the record inside the request. services/service-com-amazonaws-kafka-kafka/src/ops/delete_cluster.rs states it outright in its own module doc — "The cluster then leaves the registry, so the next reader no longer sees it: that is what the bootstrap plan for this service specifies (describe after delete answers 404), rather than the real service's longer-lived DELETING window" — and the handler body calls state.unregister_cluster(&input.cluster_arn) before returning State="DELETING". So the 200 from DeleteCluster does say DELETING, but the immediately following DescribeClusterV2 on the same ARN is refused 404 NotFoundException with Error.Code "NotFoundException" and Error.Message "The requested resource doesn’t exist." (fixed text, no variable part), where AWS answers 200 with ClusterInfo.State=DELETING. In this check that is the ONLY divergence: the absent-cluster refusals for StartTopicReassignment/StopTopicReassignment, the CreateClusterV2 ARN shape, the bring-up to ACTIVE, the empty ListTopicReassignments, the BadRequestException "Topic reassignment is only supported on a cluster that is migrating to Express brokers and has both Standard and Express brokers. ..." refusals and the stop-never-started NotFoundException all passed; the check dies on the read after DeleteCluster.
Why: a client cannot observe a deletion at all. Every waiter written against AWS (poll DescribeCluster(V2) until the state leaves DELETING, or until the call starts answering NotFoundException) sees the terminal 404 on its FIRST poll, so a deletion in progress is indistinguishable from a cluster that never existed; code that reads State after calling DeleteCluster, CloudFormation-style resource deleters that treat 404-before-DELETING as "the delete never happened", and anything asserting the DELETING state (as this check does) break. It also makes DeleteCluster's own ClusterState=DELETING output a value no read can ever corroborate.
Fix: the DeleteCluster handler and the cluster record's lifecycle in the kafka crate's state layer — accept the delete by moving the cluster to State=DELETING and keeping it resolvable by DescribeCluster / DescribeClusterV2 / ListClusters(V2) through a settling window, then reap it so the reads answer 404 NotFoundException, instead of unregistering it inside the call.
Traces: kafka.topic-reassignment-refused-on-single-broker-type-cluster (botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the DescribeClusterV2 operation: The requested resource doesn’t exist. — raised on the read taken immediately after DeleteCluster, which must read DELETING).

=== Cause 2 of 2: GetBootstrapBrokers publishes BootstrapBrokerStringTls on an ephemeral per-run port instead of the TLS access method's fixed port 9094 ===
Failing check: kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster.
AWS: Smithy models GetBootstrapBrokers as GET /v1/clusters/{ClusterArn}/bootstrap-brokers, success 200, with bootstrapBrokerString / bootstrapBrokerStringTls / bootstrapBrokerStringSaslScram / bootstrapBrokerStringSaslIam (plus the Public*, VpcConnectivity* and *Ipv6 siblings) all typed __string, so the string's content is recorded behavior only. AWS documents it (https://docs.aws.amazon.com/msk/latest/developerguide/port-info.html, https://docs.aws.amazon.com/msk/latest/developerguide/msk-encryption.html): each bootstrap string is a comma-separated host:port list in which the PORT is fixed by the ACCESS METHOD, not chosen per cluster — 9092 for plaintext, 9094 for TLS client-broker, 9096 for SASL/SCRAM and 9098 for SASL/IAM (9194/9196/9198 for public access). The requirement is that every entry of bootstrapBrokerStringTls carries port 9094; the hostnames, the cluster name/ARN and the region are per-run values and are not requirements.
Emulator: for a provisioned cluster created with EncryptionInTransit omitted (kafka.t3.small, KafkaVersion 3.9.x, NumberOfBrokerNodes=2 over 2 client subnets), GetBootstrapBrokers correctly omits BootstrapBrokerString and serves two TLS entries, but each entry is on an ephemeral port the emulator allocated at bring-up — e.g. a host ending in ":33139" — so no entry is on 9094. HTTP 200, no error code and no error message: the divergence is entirely in the 200 response's bootstrapBrokerStringTls content. Everything the check asserts before this passed: the ARN shape, State CREATING/ACTIVE, the bring-up to ACTIVE, DescribeCluster's EncryptionInTransit defaulting to {ClientBroker: TLS, InCluster: true}, DescribeClusterV2 agreeing with it, the broker count and instance type, the ABSENCE of a plaintext bootstrap string, and the TLS entry count of 2.
Why: a client cannot connect over the access method it asked for by any route other than parsing this one string. Anything that validates or constructs an MSK endpoint from the documented port scheme — security-group / NACL rules opened on 9094, client configs and Terraform/CDK outputs that pin 9094, tooling that infers the security protocol from the port, and any assertion that a TLS-only cluster is reachable only on the TLS port — is wrong against the emulator; and because the port is also how a caller tells TLS from plaintext/SCRAM/IAM endpoints apart, a misconfigured client cannot be caught here.
Fix: the GetBootstrapBrokers handler in the kafka crate and the broker-endpoint/listener allocation it renders from in that crate's state layer — bind or map each access method's listener so the advertised authority carries that method's documented fixed port (9094 for bootstrapBrokerStringTls, and correspondingly 9092/9096/9098 for the plaintext, SASL/SCRAM and SASL/IAM members) rather than publishing the ephemeral port the listener happened to get.
Related open issues, named for the fixer but NOT covering this check: 20261126T200529Z-kafka-getbootstrapbrokers-advertises-one-distinct-broker-host-for-a.md (distinct-host count; it explicitly declared the port a per-run value) and 20261217T113817Z-kafka-msk-in-vpc-addressing-and-the-cross-cluster.md (host SHAPE: IP literals instead of b-<n> names). This check is listed with neither owner, and the divergence here is the PORT, which the access-method scheme fixes.
Traces: kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster (AssertionError: TLS bootstrap host '127.0.0.1:33139' is not on 9094).

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 239/277 passed (86.3%), 34 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false. Service heading `### kafka`: 232/262 (89%), 30 failed — 28 of those marked OWNED by an open issue and skipped. kafka is in get_bootstrap_status().bootstrapped (pending is empty).

Cause 1 — [error] kafka.topic-reassignment-refused-on-single-broker-type-cluster
  Detail, verbatim (tail):
    File "context.py", line 123, in wrapper / return func(*args, **kwargs)
    File "client.py", line 1100, in _make_api_call / raise error_class(parsed_response, operation_name)
    botocore.errorfactory.NotFoundException: An error occurred (NotFoundException) when calling the DescribeClusterV2 operation: The requested resource doesn’t exist.
  Sequence driven by the check: StartTopicReassignment/StopTopicReassignment on a cluster ARN that does not exist -> both NotFoundException "The cluster <arn> doesn't exist." (PASSED) -> CreateClusterV2 provisioned {kafka.t3.small, 2 client subnets in distinct AZs, EbsStorageInfo.VolumeSize 1, KafkaVersion 3.9.x, NumberOfBrokerNodes 2} -> ARN shape (PASSED) -> poll DescribeClusterV2 to ACTIVE (PASSED) -> InstanceType echo (PASSED) -> ListTopicReassignments == [] (PASSED) -> StartTopicReassignment with TargetInstanceType express.m7g.large and with the cluster's own type both refused BadRequestException with the not-mixed-mode sentence, StopTopicReassignment on a never-started operation ARN refused NotFoundException "The requested resource doesn’t exist." (PASSED) -> ListTopicReassignments still [] and State still ACTIVE (PASSED) -> DeleteCluster -> DescribeClusterV2 (FAILED: 404 NotFoundException instead of 200 State=DELETING).
  Expected (AWS): the read immediately after an accepted DeleteCluster resolves the cluster, HTTP 200, ClusterInfo.State == "DELETING".
  Actual (emulator): HTTP 404, Error.Code "NotFoundException", Error.Message "The requested resource doesn’t exist." — that message is entirely fixed text with no variable part; it is the right message for a cluster that is GONE, and the defect is that it is served while the deletion is in flight.
  Source corroboration: services/service-com-amazonaws-kafka-kafka/src/ops/delete_cluster.rs lines 10-14 (module doc: "The cluster then leaves the registry ... (describe after delete answers 404), rather than the real service's longer-lived DELETING window") and lines 274-277 (state.unregister_cluster(&input.cluster_arn) inside handle, before returning State="DELETING").
  Per-run values that are NOT requirements: the cluster name/uuid/ARN, the subnet and security-group ids, the region, the account, the ClientTokens and the operation ARNs.

Cause 2 — [mismatch] kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster
  Detail, verbatim (tail):
    File "check_kafka_create_cluster_omitted_transit_encryption_defaults_tls_in_cluster.py", line 201, in run
    assert host.endswith(f":{_TLS_PORT}"), f"TLS bootstrap host {host!r} is not on 9094"
    AssertionError: TLS bootstrap host '127.0.0.1:33139' is not on 9094
  Sequence driven by the check: CreateVpc 10.62.0.0/16 + two subnets in distinct AZs + a security group -> CreateCluster {ClusterName, KafkaVersion 3.9.x, NumberOfBrokerNodes 2, BrokerNodeGroupInfo{kafka.t3.small, the 2 client subnets, the SG, EbsStorageInfo.VolumeSize 1}} with NO EncryptionInfo -> ARN/ClusterName/State checks (PASSED) -> poll to ACTIVE (PASSED) -> DescribeCluster EncryptionInTransit == {ClientBroker: TLS, InCluster: true} (PASSED) -> NumberOfBrokerNodes/InstanceType (PASSED) -> DescribeClusterV2 Provisioned.EncryptionInfo.EncryptionInTransit agrees (PASSED) -> GetBootstrapBrokers: no BootstrapBrokerString member (PASSED), BootstrapBrokerStringTls lists 2 entries (PASSED), every entry on port 9094 (FAILED).
  Expected (AWS): HTTP 200 whose bootstrapBrokerStringTls lists one host:port entry per broker node with the TLS access method's fixed port 9094 on every entry.
  Actual (emulator): HTTP 200 whose bootstrapBrokerStringTls entries carry an ephemeral port allocated for the run (observed ':33139'). No diverging status, error code or error message — the divergence is in the 200 body.
  Per-run values that are NOT requirements: the host literal 127.0.0.1, the specific ephemeral port 33139, the cluster name/ARN, the VPC/subnet/security-group ids and the region. The REQUIRED value is the access method's documented port (9094 for TLS).
  Model evidence: GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers code 200; output members bootstrapBrokerString, bootstrapBrokerStringTls, bootstrapBrokerStringSaslScram, bootstrapBrokerStringSaslIam (+ Public*/VpcConnectivity*/*Ipv6), all __string; errors BadRequestException 400, ConflictException 409, ForbiddenException 403, UnauthorizedException 401, InternalServerErrorException 500.

## Steps to Reproduce
Cause 1 (DeleteCluster has no DELETING window):
1. Build and boot the emulator from this checkout with kafka, ec2 and sts mounted; confirm kafka answers.
2. CreateClusterV2 a provisioned cluster: Provisioned{BrokerNodeGroupInfo{InstanceType kafka.t3.small, two client subnets in distinct AZs, one security group, EbsStorageInfo.VolumeSize 1}, KafkaVersion 3.9.x, NumberOfBrokerNodes 2}; poll DescribeClusterV2 until State == ACTIVE.
3. Call DeleteCluster(ClusterArn=<arn>) and observe the 200 with state=DELETING.
4. Immediately call DescribeClusterV2(ClusterArn=<arn>). Observe today: HTTP 404 NotFoundException "The requested resource doesn’t exist.". Expected: HTTP 200 with ClusterInfo.State == "DELETING", and the same for DescribeCluster and for the cluster's entry in ListClusters/ListClustersV2, until the deletion completes — only after that should the reads answer 404 NotFoundException.
5. Re-replay kafka.topic-reassignment-refused-on-single-broker-type-cluster and confirm it passes end to end (its earlier refusal assertions already pass).

Cause 2 (TLS bootstrap port):
1. With kafka and ec2 mounted, create a VPC with two subnets in distinct AZs and a security group.
2. CreateCluster with ClusterName, KafkaVersion 3.9.x, NumberOfBrokerNodes 2, BrokerNodeGroupInfo{InstanceType kafka.t3.small, the two client subnets, the security group, EbsStorageInfo.VolumeSize 1} and NO EncryptionInfo at all; poll DescribeCluster until State == ACTIVE.
3. Confirm the default is applied: DescribeCluster EncryptionInfo.EncryptionInTransit == {ClientBroker: "TLS", InCluster: true}, and DescribeClusterV2 agrees.
4. Call GetBootstrapBrokers(ClusterArn=<arn>). Confirm BootstrapBrokerString is absent, then split BootstrapBrokerStringTls on ',' and assert EVERY entry ends in ':9094'. Observe today an ephemeral port (e.g. ':33139').
5. Check the sibling members the same way on an appropriately configured cluster: plaintext on 9092, SASL/SCRAM on 9096, SASL/IAM on 9098 (public variants 9194/9196/9198).
6. Re-replay kafka.create-cluster-omitted-transit-encryption-defaults-tls-in-cluster and confirm it passes.
