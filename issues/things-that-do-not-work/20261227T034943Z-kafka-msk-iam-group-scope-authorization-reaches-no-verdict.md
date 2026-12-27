Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.msk-iam-group-scope-denies-a-consumer-group-join-while-an-assigned-read-succeeds
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.msk-iam-group-scope-denies-a-consumer-group-join-while-an-assigned-read-succeeds|_invoke#14|Timeout|return out
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: ccce638e5d537861c73477d4e19992767725928d

# MSK IAM group-scope authorization reaches no verdict: the SASL/IAM data plane never refuses a consumer group id with GROUP_AUTHORIZATION_FAILED, so the check is killed at the per-check ceiling

> _Note: this issue was identified against the code base at commit `ccce638e5d537861c73477d4e19992767725928d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterV2

## Description
Cause 1 of 1: Amazon MSK's IAM access control over the consumer-GROUP resource is not observable on this emulator's native SASL/IAM data plane — the check that exercises it reaches no verdict at all and is killed on the harness's per-check ceiling (`Error: Check timed out after 60.0s`).

NOTE ON WHAT IS ALREADY FILED: the open issue 20261201T090000Z-kafka-msk-consumer-group-offset-handover-and-iam-group-scope-denial.md describes this same contract as its Cause 2, but the replay suite does NOT report this check as owned by it (it reports the sibling check `kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered` as owned and this one as an unowned failure), so this check's replay key is not carried by any open issue and it is re-filed here so it is not recorded as working. It is not described as a new defect: it is the same group-scope contract, still unreached. It is NOT a REOPENS of a fixed issue either — the check does not fail on a refusal, it fails by never producing an answer.

AWS: on an IAM-authenticated MSK cluster the broker decides each request against the `kafka-cluster` GROUP resource PER ACTION (Amazon MSK IAM access-control documentation, https://docs.aws.amazon.com/msk/latest/developerguide/iam-access-control.html): `kafka-cluster:AlterGroup` governs JoinGroup/SyncGroup/Heartbeat and `kafka-cluster:DescribeGroup` governs FindCoordinator/OffsetFetch, each scoped by the resource ARN `group/<cluster name>/<cluster uuid>/<group id>`. Consequently: (a) a group id the signing principal's policy covers for NEITHER action is refused with Apache Kafka protocol error code 30, GROUP_AUTHORIZATION_FAILED — under `subscribe()` (refused at JoinGroup) AND under `assign()` (refused at the unconditional FindCoordinator the first poll issues); (b) a group id covered for `DescribeGroup` only SUCCEEDS under `assign()` and is still refused with error code 30 under `subscribe()`, because DescribeGroup does not substitute for AlterGroup; (c) a refused consumer consumes nothing — the log and the partition end offsets are unchanged, and an independently authorized group still reads the record. The error code 30 is an Apache Kafka protocol constant, not an account-varying value; the Smithy model covers only the kafka control plane and states nothing about the native broker protocol, so the data-plane behavior above is documentation plus recorded behavior only.

Emulator: the check brings the cluster up and gets as far as driving the data plane, and then NO leg of the contract ever resolves: no refusal arrives for the fully-denied group id under subscribe() or under assign(), and the run is terminated by the runner before any of the assertions above is reached. The emulator serves the bring-up and the connections — it is the authorization decision over the group resource that never produces the refusal the client is waiting on. The broker plane's gate exists (services/service-com-amazonaws-kafka-kafka/src/state/broker_plane/iam_access.rs defines ACTION_ALTER_GROUP/ACTION_DESCRIBE_GROUP and group_resource()), but `PolicySource::permissions` falls back to `Permissions::unbounded()` for any access key id it cannot resolve to an identity in the STS session store or IAM's access keys, and `Permissions::allows` returns true unconditionally for an unbounded set — so an assumed-role session whose key does not resolve authorizes every `kafka-cluster` action and nothing is ever denied. Hypothesis: that fallback, or a group-action gate not wired onto FindCoordinator/JoinGroup, is why no refusal is emitted; the replay output itself only establishes that no verdict is reached.

Why: IAM group scoping is how multi-tenant MSK consumers are isolated. A client or a policy developed against this emulator gets no evidence that a denied group id is refused: an emulator that authorizes every group id is indistinguishable here from one that enforces the split, and a consumer that should be refused instead joins and reads another tenant's topic. A client that expects errno 30 and bounded failure instead hangs until its own timeout.

Fix: the broker plane's IAM access control for the group resource — identity resolution in services/service-com-amazonaws-kafka-kafka/src/state/broker_plane/iam_access.rs (the access key id a SASL/IAM exchange signs with must resolve to the STS session or IAM user it was minted for, so the permission set is BOUNDED and absence of a grant is IAM's default deny instead of `Permissions::unbounded()`), and the group-action gate on the group-coordinator APIs in the same module's wire path and state/broker_plane/groups.rs, so FindCoordinator/OffsetFetch require `kafka-cluster:DescribeGroup` and JoinGroup/SyncGroup/Heartbeat require `kafka-cluster:AlterGroup` on `group/<cluster>/<uuid>/<group id>`, answering GROUP_AUTHORIZATION_FAILED (error code 30) and consuming nothing when the decision is deny.

Traces: kafka.msk-iam-group-scope-denies-a-consumer-group-join-while-an-assigned-read-succeeds.

## Evidence
Failing check (suite `simparity-behavioral-aws-v1`, service heading `### kafka`):
  [mismatch] kafka.msk-iam-group-scope-denies-a-consumer-group-join-while-an-assigned-read-succeeds
  Error: Check timed out after 60.0s

Expected (AWS): on an MSK Serverless cluster with ClientAuthentication.Sasl.Iam.Enabled=true, every data-plane call signed by a role whose kafka-cluster statements cover one group-name prefix for DescribeGroup+AlterGroup, one for DescribeGroup only and one for neither —
  - subscribe() with the fully-denied group id fails with Kafka errno 30 (GROUP_AUTHORIZATION_FAILED) and returns no records;
  - assign() with the SAME fully-denied group id ALSO fails with errno 30 (its first poll() issues FindCoordinator for the group id);
  - assign() with the DescribeGroup-only group id SUCCEEDS and reads the produced record byte-identically at the produced offset;
  - subscribe() with that DescribeGroup-only id fails with errno 30;
  - an independent authorized group still reads the one produced record and the broker reports end offsets {"0": 1}.
The fixed text here is the protocol error class GROUP_AUTHORIZATION_FAILED / numeric code 30 and the end-offset arithmetic; the group ids, topic name, cluster ARN, broker host:port, record payload and offsets are values from the request and the emulator's state, not literals of any one run.

Actual (emulator): none of the above is ever asserted — the check produces NO verdict and is terminated by the runner, reported verbatim and completely as `Error: Check timed out after 60.0s`. No refusal with errno 30 is observed on any leg. The 60.0 s figure is the runner's per-check ceiling and is not itself a requirement.

Supporting code in the checkout (why no refusal can be emitted for an unresolved signer): services/service-com-amazonaws-kafka-kafka/src/state/broker_plane/iam_access.rs lines 133-155 (`PolicySource::permissions` returns `Permissions::unbounded()` when `identity_arn` resolves nothing) and lines 219-232 (`Permissions::allows` returns `true` for every action when `bounded` is false).

## Steps to Reproduce
1. Boot the emulator with kafka, ec2, iam, sts, kms and secretsmanager mounted.
2. Create an IAM role whose kafka-cluster statements grant, on `group/<cluster>/<uuid>/<prefix>*`: DescribeGroup+AlterGroup for one group-name prefix, DescribeGroup only for a second, and nothing for a third; assume it and sign every data-plane call with the resulting session credentials.
3. CreateClusterV2 (Serverless) with ClientAuthentication.Sasl.Iam.Enabled=true in the run's private network; poll DescribeClusterV2 to ACTIVE; read GetBootstrapBrokers.BootstrapBrokerStringSaslIam.
4. Over SASL_SSL / AWS_MSK_IAM from inside the VPC: create a 1-partition topic and produce one record.
5. Assert: subscribe() with the fully-denied group id fails with Kafka errno 30 GROUP_AUTHORIZATION_FAILED and reads nothing; assign() with that same id also fails with errno 30; assign() with the DescribeGroup-only id succeeds and returns the produced record at its produced offset; subscribe() with that id fails with errno 30; a fresh authorized group still reads the one record and end offsets are {"0": 1}; and a restored authorized group id joins and reads the record back byte-identically.
6. Re-replay kafka.msk-iam-group-scope-denies-a-consumer-group-join-while-an-assigned-read-succeeds and confirm it reaches a verdict and passes.
