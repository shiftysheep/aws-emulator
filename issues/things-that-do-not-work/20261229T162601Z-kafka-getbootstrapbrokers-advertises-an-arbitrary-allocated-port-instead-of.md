Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.tls-plaintext-cluster-without-in-cluster-flag-encrypts-between-brokers
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.tls-plaintext-cluster-without-in-cluster-flag-encrypts-between-brokers|run#33|AssertionError|assert plain_ports == [_PLAIN_PORT, _PLAIN_PORT], (
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4edaac62163d5265abf82b6c251c7ad551b9fc33

# GetBootstrapBrokers advertises an arbitrary allocated port instead of the access-method port: the PLAINTEXT bootstrap string is not on 9092 (and the TLS string not on 9094)

> _Note: this issue was identified against the code base at commit `4edaac62163d5265abf82b6c251c7ad551b9fc33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBootstrapBrokers

## Description
ONE net-new root cause on the emulated kafka (MSK) broker-addressing surface, from a failing check under the `### kafka` heading that the report marks neither ALREADY FILED nor OWNED by an open issue.

Cause 1 of 1: the port in every entry of BootstrapBrokerString is the emulator's internally allocated listener port, not the access method's fixed port.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json) types GetBootstrapBrokers = GET /v1/clusters/{ClusterArn}/bootstrap-brokers, success 200, output BootstrapBrokerString (jsonName bootstrapBrokerString, __string) alongside BootstrapBrokerStringTls and the SaslScram/SaslIam/Public*/VpcConnectivity*/Ipv6 siblings. The model types the member only as a string, so the string's internal structure is recorded behavior only: real MSK returns a comma-separated host:port list, one entry per broker node, in which the PORT is fixed per access method — 9092 for the PLAINTEXT string and 9094 for the TLS string (MSK port reference, https://docs.aws.amazon.com/msk/latest/developerguide/port-info.html). The port is a per-access-method CONSTANT of the API, not a per-environment value: a client picks the string for its access method and expects every entry on that method's port.
Emulator: for a provisioned 2-broker kafka.t3.small cluster (KafkaVersion 3.9.x, EncryptionInfo.EncryptionInTransit.ClientBroker=TLS_PLAINTEXT, which leaves InCluster at its default true and must publish BOTH strings), the PLAINTEXT BootstrapBrokerString's entries carry an arbitrary high port — both entries read <host>:37315 in this run — instead of 9092. No status or error code diverges: the response is a 200 whose BootstrapBrokerString content is wrong. The specific number is a per-run allocation and is NOT the requirement; the requirement is that the PLAINTEXT string's entries are on 9092 and the TLS string's on 9094.
Why: a client that reads the bootstrap string and then configures anything port-aware is wrong against the emulator — security-group / network-ACL rules written for 9092 and 9094, broker health probes, service-discovery records and documentation generators all key off the access-method port, and a consumer pointed at the TLS string cannot tell plaintext from TLS by port as MSK intends. It also means the plaintext and TLS strings cannot be distinguished other than by which field they came from.
Fix: the broker-endpoint addressing/authority component in the kafka crate (services/service-com-amazonaws-kafka-kafka) that renders each bootstrapBrokerString* member of the GetBootstrapBrokers response — each access method's string must advertise that method's fixed port (9092 plaintext, 9094 TLS) on a host the emulator really answers on, rather than echoing the internally allocated listener port.
Traces: kafka.tls-plaintext-cluster-without-in-cluster-flag-encrypts-between-brokers.

Related open issues that do NOT cover this check (none carries its replay key): 20261228T052728Z-kafka-msk-control-plane-state-machines-never-settle-cluster.md bundles a cause titled "the TLS bootstrap string is not on 9094" — the SAME defect seen through the TLS member, so a fixer should treat that cause and this one together and must not consider either closed while the plaintext member is still off 9092; 20261126T200529Z-kafka-getbootstrapbrokers-advertises-one-distinct-broker-host-for-a.md and 20261217T113817Z-kafka-msk-in-vpc-addressing-and-the-cross-cluster.md cover the neighbouring HOST defects (one distinct host for a 2-broker cluster; IP literals instead of per-broker b-N names) — this check's two entries being byte-identical is that host defect and is owned there, so only the PORT is filed here.

## Evidence
Suite simparity-behavioral-aws-v1: 241/298 passed (80.9%), 54 mismatched, 3 errored, 0 skipped, 0 unloadable. Service heading `### kafka`: 234/277 (84%), 43 failed — 36 of them marked OWNED by an open issue and skipped.

[mismatch] kafka.tls-plaintext-cluster-without-in-cluster-flag-encrypts-between-brokers
  Detail, verbatim (tail): File "check_kafka_tls_plaintext_cluster_without_in_cluster_flag_encrypts_between_brokers.py", line 163, in run / assert plain_ports == [_PLAIN_PORT, _PLAIN_PORT], ( / AssertionError: plaintext bootstrap ports [37315, 37315] from 2 entries; expected two on 9092

  Sequence driven by the check: ListKafkaVersions reports 3.9.x ACTIVE (passed) -> CreateSecurityGroup in the network's VPC (passed, sg-<hex>) -> CreateCluster(ClusterName=<unique>, KafkaVersion='3.9.x', NumberOfBrokerNodes=2, BrokerNodeGroupInfo={InstanceType 'kafka.t3.small', ClientSubnets=[2 subnets], SecurityGroups=[sg], StorageInfo.EbsStorageInfo.VolumeSize 1}, EncryptionInfo={'EncryptionInTransit': {'ClientBroker': 'TLS_PLAINTEXT'}}) -> poll DescribeClusterV2 to ACTIVE (passed) -> EncryptionInTransit reads back {'ClientBroker': 'TLS_PLAINTEXT', 'InCluster': True}, i.e. InCluster defaulted true (passed) -> NumberOfBrokerNodes 2 and the cluster is listed by ListClustersV2 (passed) -> GetBootstrapBrokers and parse the ports of BootstrapBrokerString (FAILED).

  Expected (AWS): BootstrapBrokerString's entries are all on port 9092 (two entries for a 2-broker cluster), BootstrapBrokerStringTls's entries all on port 9094, and both strings name the same broker hosts.
  Actual (emulator): the plaintext entries are on an arbitrary allocated port (37315 in this run), both entries carrying the same host:port. HTTP 200, no error code, no error message — the divergence is entirely inside the 200 response's BootstrapBrokerString content, so there is no diverging status/code/message to quote.
  Not reached, therefore unverified: the following assertions that BootstrapBrokerStringTls is two entries on 9094 and that the plaintext and TLS strings name the same hosts.

  Per-run values that are NOT requirements: the host literal, the allocated port number 37315, the generated cluster name, the cluster ARN, the VPC/subnet/security-group ids, timestamps and request ids. The requirement is the fixed per-access-method port: 9092 for the PLAINTEXT string, 9094 for the TLS string.

Model evidence: services/service-com-amazonaws-kafka-kafka/smithy-model/com-amazonaws-kafka-kafka.json — GetBootstrapBrokers GET /v1/clusters/{ClusterArn}/bootstrap-brokers code 200; input ClusterArn (@httpLabel, required); output BootstrapBrokerString jsonName bootstrapBrokerString target __string plus BootstrapBrokerStringTls and the SaslScram/SaslIam/Public*/VpcConnectivity*/Ipv6 siblings; errors BadRequestException 400, ConflictException 409, ForbiddenException 403, UnauthorizedException 401, InternalServerErrorException 500.

## Steps to Reproduce
1. Boot the emulator from this checkout with kafka and ec2 mounted; confirm the kafka service answers.
2. CreateSecurityGroup in the test VPC, then CreateCluster(ClusterName=<unique>, KafkaVersion='3.9.x', NumberOfBrokerNodes=2, BrokerNodeGroupInfo={'InstanceType': 'kafka.t3.small', 'ClientSubnets': [two subnets in distinct AZs], 'SecurityGroups': [that group], 'StorageInfo': {'EbsStorageInfo': {'VolumeSize': 1}}}, EncryptionInfo={'EncryptionInTransit': {'ClientBroker': 'TLS_PLAINTEXT'}}).
3. Poll DescribeClusterV2 until State=ACTIVE and confirm EncryptionInTransit reads {'ClientBroker': 'TLS_PLAINTEXT', 'InCluster': True}.
4. Call GetBootstrapBrokers on the ClusterArn. Split BootstrapBrokerString on ',' and assert every entry's port is 9092; observe an arbitrary allocated port instead.
5. Split BootstrapBrokerStringTls on ',' and assert every entry's port is 9094, and that the host sets of the two strings are equal.
6. Re-replay kafka.tls-plaintext-cluster-without-in-cluster-flag-encrypts-between-brokers and confirm it passes (its host-count expectations are owned by 20261126T200529Z / 20261217T113817Z and may need those fixes too).
